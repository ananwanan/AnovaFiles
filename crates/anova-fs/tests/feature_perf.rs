//! Timed, opt-in Windows worker exercises. See docs/validation/m10/features.py.
#![cfg(windows)]

use anova_core::{
    preview::{Content, Request},
    tools::ResultState,
    *,
};
use anova_fs::{
    LocalFilesystem, Message, Operations, TaskEvent,
    archive::{Format, Snapshot},
    preview::Lane,
    tools::Job,
};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, atomic::Ordering::Relaxed},
    thread,
    time::{Duration, Instant},
};
use tempfile::tempdir;

fn sample<T>(key: &str, run: impl FnOnce() -> T) -> T {
    let started = Instant::now();
    let value = run();
    let elapsed = started.elapsed();
    println!("measure {key} {}", elapsed.as_nanos());
    value
}

fn submit(
    queue: &mut Operations,
    events: &async_channel::Receiver<TaskEvent>,
    op: FileOperation,
) -> TaskResult {
    let (id, _) = queue.submit(op).unwrap();
    loop {
        let TaskEvent(actual, event) = events.recv_blocking().unwrap();
        assert_eq!(id, actual);
        match event {
            Message::Progress(_) => {}
            Message::Conflict(_) => panic!("Unexpected archive conflict"),
            Message::Finished(r) => {
                assert_eq!(r.state, TaskState::Completed, "{:?}", r.errors);
                return r;
            }
        }
    }
}

type Files = Vec<(String, Vec<u8>)>;

fn payload(i: usize, size: usize) -> (String, Vec<u8>) {
    let line = format!("AnovaFiles release workload for pair {:08}\r\n", i / 2);
    let mut data = line.as_bytes().repeat(size.div_ceil(line.len()));
    data.truncate(size);
    (format!("entry-{i:05}.txt"), data)
}

fn archives(format: Format, files: &Files, runs: usize) {
    let key = format!("{format:?}_{}", files.len());
    let (mut queue, events) = Operations::spawn().unwrap();
    let mut execute = |op| submit(&mut queue, &events, op);
    let root = tempdir().unwrap();
    for (name, data) in files {
        fs::write(root.path().join(name), data).unwrap();
    }
    let entries = LocalFilesystem
        .open(&Location(root.path().to_owned()))
        .unwrap()
        .map(|v| Arc::new(v.unwrap()))
        .collect::<Vec<_>>();
    let mut selection = SelectionState::default();
    selection.select_all(&entries);
    for _ in 0..=runs {
        let trial = tempdir().unwrap();
        let source = match format {
            Format::Zip => {
                let op = FileOperation::PackZip(selection.snapshot());
                let result = sample(&format!("{key}_create"), || execute(op));
                let source = trial.path().join("test.zip");
                fs::rename(result.select.unwrap(), &source).unwrap();
                source
            }
            Format::SevenZip => {
                let source = trial.path().join("test.7z");
                let job = ArchiveJob::Create {
                    sources: selection.snapshot(),
                    destination: source.clone(),
                    options: Compression {
                        level: 1,
                        solid: true,
                        encrypt_headers: false,
                        volume_bytes: None,
                        rar_backend: None,
                    },
                    password: None,
                };
                sample(&format!("{key}_create"), || {
                    execute(FileOperation::Archive(Box::new(job)))
                });
                source
            }
            Format::Rar5 => PathBuf::from(std::env::var_os("ANOVA_FEATURE_RAR").unwrap()),
            Format::Rar4 => unreachable!(),
        };
        let snapshot = sample(&format!("{key}_list"), || {
            Snapshot::open(&source, || false).unwrap()
        });
        assert_eq!(snapshot.format, format);
        assert_eq!(snapshot.details.len(), files.len());
        assert_eq!(
            snapshot.details.iter().map(|d| d.expanded).sum::<u64>(),
            files.iter().map(|(_, data)| data.len() as u64).sum::<u64>()
        );
        let destination = trial.path().join("extracted");
        let job = ArchiveJob::Extract {
            source,
            destination: destination.clone(),
            guard: Arc::new(move || {
                snapshot
                    .validate()
                    .map_err(|e| std::io::Error::other(format!("{e:?}")))
            }),
            password: None,
            selected: None,
        };
        sample(&format!("{key}_extract"), || {
            execute(FileOperation::Archive(Box::new(job)))
        });
        assert_eq!(destination.read_dir().unwrap().count(), files.len());
        for (name, data) in files {
            assert_eq!(&fs::read(destination.join(name)).unwrap(), data);
        }
        trial.close().unwrap();
    }
    root.close().unwrap();
}

fn sha256() -> Job {
    Job {
        algorithms: [true, false, false, false, false, false],
        ..Default::default()
    }
}

fn tools(count: usize, runs: usize) {
    let root = tempdir().unwrap();
    let mut expected = HashMap::new();
    for i in 0..count {
        let (name, data) = payload(i, 4096);
        let path = root.path().join(name);
        fs::write(&path, &data).unwrap();
        expected.insert(path, format!("{:x}", Sha256::digest(data)));
    }
    let roots = || vec![root.path().to_owned()];
    let bytes = count as u64 * 4096;
    for _ in 0..=runs {
        let job = sha256();
        let rows = sample(&format!("sha256_{count}"), || {
            job.checksums(roots(), false).unwrap()
        });
        assert_eq!(rows.len(), count);
        assert_eq!(job.metrics.hashed_bytes.load(Relaxed), bytes);
        let mut seen = HashSet::new();
        for row in rows {
            assert_eq!(row.state, ResultState::Completed);
            assert_eq!(row.digest, expected[&row.path]);
            assert!(seen.insert(row.path));
        }
        let job = Job::default();
        let rows = sample(&format!("duplicates_{count}"), || {
            job.duplicates(roots()).unwrap()
        });
        assert_eq!(rows.len(), count);
        assert_eq!(job.metrics.compared_bytes.load(Relaxed), bytes);
        let mut groups = HashMap::new();
        for row in rows {
            assert!(seen.remove(&row.path));
            assert_eq!(row.members, 2);
            assert_eq!(row.digest, expected[&row.path]);
            assert_eq!(
                groups.entry(row.group).or_insert(row.digest),
                &expected[&row.path]
            );
        }
        assert_eq!(groups.len(), count / 2);
        let rows = sample(&format!("usage_{count}"), || {
            Job::default().usage(roots()).unwrap()
        });
        assert_eq!(rows.len(), count + 1);
        assert_eq!(
            (
                rows[0].size,
                rows[0].files,
                rows[0].dirs,
                rows[0].incomplete
            ),
            (bytes, count as u64, 0, 0)
        );
    }
    root.close().unwrap();
}

fn previews(path: &Path, burst: u64, runs: usize) {
    let (mut lane, replies) = Lane::spawn(Default::default()).unwrap();
    let mut serial = 0;
    for _ in 0..=runs {
        let start = Instant::now();
        for _ in 0..burst {
            serial += 1;
            lane.submit(Request {
                pane: PaneId(1),
                generation: Default::default(),
                serial,
                page: 0,
                path: path.into(),
            })
            .unwrap();
        }
        let submitted = start.elapsed();
        let (request, result) = replies.recv_blocking().unwrap();
        let ready = start.elapsed();
        assert_eq!(request.serial, serial);
        assert!(matches!(
            result.unwrap().content,
            Content::Text {
                truncated: true,
                ..
            }
        ));
        println!("measure preview_submit_{burst} {}", submitted.as_nanos());
        println!("measure preview_ready_{burst} {}", ready.as_nanos());
    }
}

fn cancellation(path: &Path, runs: usize) {
    for _ in 0..=runs {
        let job = sha256();
        thread::scope(|scope| {
            let worker = scope.spawn(|| job.checksum_rows(vec![path.into()], false));
            let started = Instant::now();
            while job.metrics.hashed_bytes.load(Relaxed) < 1 << 20 {
                assert!(!worker.is_finished() && started.elapsed() < Duration::from_secs(10));
                thread::yield_now();
            }
            let rows = sample("cancel_sha256", || {
                job.cancel.store(true, Relaxed);
                worker.join().unwrap().unwrap()
            });
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].state, ResultState::Cancelled);
            assert!(rows[0].digest.is_empty());
        });
    }
}

#[test]
#[ignore = "Run docs/validation/m10/features.py on a local Windows volume"]
fn feature_workers() {
    let runs: usize = std::env::var("ANOVA_FEATURE_RUNS")
        .unwrap()
        .parse()
        .unwrap();
    assert!((1..=500).contains(&runs));
    println!();
    for (count, size) in [(10, 4096), (100, 65536)] {
        let files = (0..count).map(|i| payload(i, size)).collect();
        archives(Format::Zip, &files, runs);
        archives(Format::SevenZip, &files, runs);
    }
    archives(
        Format::Rar5,
        &vec![(
            "helloworld.txt".into(),
            b"hello libarchive test suite!\n".to_vec(),
        )],
        runs,
    );
    for count in [100, 1000] {
        tools(count, runs);
    }
    let root = tempdir().unwrap();
    let path = root.path().join("sample.txt");
    fs::write(&path, vec![b'x'; 3 << 20]).unwrap();
    for burst in [1, 500] {
        previews(&path, burst, runs);
    }
    fs::write(&path, vec![b'x'; 64 << 20]).unwrap();
    cancellation(&path, runs);
    root.close().unwrap();
}
