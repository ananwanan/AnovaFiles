//! Native publication tests. Both sides of every junction are disposable.
use super::*;
use crate::archive::{Format, Snapshot};
use std::{
    process::Command,
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc::sync_channel,
    },
    thread,
    time::{Duration, Instant},
};
use tempfile::{TempDir, tempdir};

struct Fixture {
    source: PathBuf,
    target: PathBuf,
    classic: bool,
    member: PathBuf,
    data: &'static [u8],
    _root: TempDir,
}

impl Fixture {
    fn new(format: Format, classic: bool) -> Self {
        let root = tempdir().unwrap();
        let parent = root.path().join("container");
        fs::create_dir(&parent).unwrap();
        let source = if classic {
            parent.join("source.zip")
        } else {
            root.path().join("source.bin")
        };
        let (name, data): (&str, &[u8]) = match format {
            Format::Zip => {
                fs::write(
                    &source,
                    include_bytes!("../../../../../docs/validation/m8/tree.zip"),
                )
                .unwrap();
                ("dir/sub/hello.txt", b"hello")
            }
            Format::SevenZip => {
                let mut writer = sevenz_rust2::ArchiveWriter::create(&source).unwrap();
                let name = "dir/sub/hello.txt";
                writer
                    .push_archive_entry(
                        sevenz_rust2::ArchiveEntry::new_file(name),
                        Some(&b"hello"[..]),
                    )
                    .unwrap();
                drop(writer.finish().unwrap());
                (name, b"hello")
            }
            Format::Rar4 | Format::Rar5 => {
                let rar = PathBuf::from(std::env::var_os("ANOVA_RACE_RAR").unwrap());
                if format == Format::Rar4 {
                    fs::copy(rar.join("rar_windows.rar"), &source).unwrap();
                    ("testdir/test.txt", b"test text file\r\n")
                } else {
                    fs::copy(rar.join("rar5_stored.rar"), &source).unwrap();
                    ("helloworld.txt", b"hello libarchive test suite!\n")
                }
            }
        };
        assert_eq!(Snapshot::open(&source, || false).unwrap().format, format);
        let target = parent.join("source.zip.extracted");
        Self {
            source,
            member: target.join(name),
            target,
            classic,
            data,
            _root: root,
        }
    }

    // Classic ZIP flushes both stages. The advanced worker calls the guard
    // after opening its sources and again after flushing every stage.
    fn run(&self, at_publication: ArchiveGuard) -> TaskResult {
        let calls = AtomicUsize::new(0);
        let observe = move || {
            if calls.fetch_add(1, Ordering::Relaxed) == 1 {
                at_publication()?;
            }
            Ok(())
        };
        if self.classic {
            let (tx, _rx) = async_channel::bounded(1);
            let mut task = Task::isolated(&tx);
            let mut selection = SelectionState::default();
            selection.select(
                Arc::new(FileEntry {
                    id: EntryId(self.source.clone()),
                    name: "source.zip".into(),
                    kind: EntryKind::File,
                    size: None,
                    modified: None,
                    identity: None,
                    hidden: false,
                }),
                true,
            );
            task.zip_with_sync(selection.snapshot(), true, |stage| {
                stage.sync_all()?;
                observe()
            })
            .unwrap();
            task.result
        } else {
            let snapshot = Snapshot::open(&self.source, || false).unwrap();
            extract(ArchiveJob::Extract {
                source: self.source.clone(),
                destination: self.target.clone(),
                selected: None,
                password: None,
                guard: Arc::new(move || {
                    snapshot.validate().map_err(|_| invalid("Source changed"))?;
                    observe()
                }),
            })
        }
    }
}

fn extract(job: ArchiveJob) -> TaskResult {
    use crate::{Message, Operations};
    let (mut lane, events) = Operations::spawn().unwrap();
    lane.submit(FileOperation::Archive(Box::new(job))).unwrap();
    loop {
        match events.recv_blocking().unwrap().1 {
            Message::Progress(_) => {}
            Message::Conflict(_) => panic!("A changed target was offered for replacement"),
            Message::Finished(r) => return r,
        }
    }
}

fn check_outside(outside: &Path) {
    assert_eq!(fs::read(outside.join("sentinel")).unwrap(), b"unrelated");
    assert_eq!(fs::read_dir(outside).unwrap().count(), 1);
}

// Use one real junction per campaign. Move it into the path under test
// only while the target slot is vacant. No links point at user directories.
fn campaign(format: Format, classic: bool) {
    let rounds: usize = std::env::var("ANOVA_RACE_ROUNDS").map_or(1, |s| s.parse().unwrap());
    assert!((1..=256).contains(&rounds));
    let outside = tempdir().unwrap();
    fs::write(outside.path().join("sentinel"), b"unrelated").unwrap();
    let spare = tempdir().unwrap();
    let link = spare.path().join("junction");
    assert!(
        Command::new("cmd")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(&link)
            .arg(outside.path())
            .output()
            .unwrap()
            .status
            .success()
    );
    let parked = spare.path().join("parked");
    let sample = Fixture::new(format, classic);
    let levels = sample
        .member
        .strip_prefix(sample.target.parent().unwrap())
        .unwrap()
        .components()
        .count();
    if !classic {
        verify_changed_objects(format);
    }
    let mut rejected = 0;
    let mut blocked = 0;
    let mut completed = 0;
    // Exercise the destination's parent, root and every intermediate
    // directory on the way to the payload. The leaf itself is tested too.
    for depth in 0..=levels {
        let f = Fixture::new(format, classic);
        let slot = f.member.ancestors().nth(depth).unwrap();
        // Classic ZIP creates an exclusive new root. Interior links can
        // only be introduced after that root is created.
        if !classic || slot == f.target {
            fs::create_dir_all(slot.parent().unwrap()).unwrap();
            if slot.exists() {
                fs::remove_dir(slot).unwrap();
            }
            fs::rename(&link, slot).unwrap();
            let result = f.run(Arc::new(|| Ok(())));
            assert!(
                !result.errors.is_empty(),
                "expected junction rejection at {slot:?}"
            );
            assert!(result.effects.is_empty(), "{:?}", result.effects);
            fs::rename(slot, &link).unwrap();
            check_outside(outside.path());
            rejected += 1;
        }
        if depth == 0 {
            // Install the junction as the final leaf after the last flush.
            let f = Fixture::new(format, classic);
            let install = link.clone();
            let leaf = f.member.clone();
            let r = f.run(Arc::new(move || fs::rename(&install, &leaf)));
            assert!(!r.errors.is_empty());
            assert!(!r.effects.contains(&f.member));
            fs::rename(&f.member, &link).unwrap();
            check_outside(outside.path());
            rejected += 1;
            continue;
        }
        for _ in 0..rounds {
            let f = Fixture::new(format, classic);
            let slot = f.member.ancestors().nth(depth).unwrap();
            let (notify, ready) = sync_channel(1);
            let (go, start) = sync_channel(1);
            let bytes = fs::read(&f.source).unwrap();
            thread::scope(|scope| {
                // Do not let the worker leave the pre-publication callback
                // until a concurrent swap was refused. Then race every
                // publication until releasing the handles permits a swap.
                let race = scope.spawn({
                    let parked = &parked;
                    let link = &link;
                    move || {
                        start.recv_timeout(Duration::from_secs(10)).unwrap();
                        let first = fs::rename(slot, parked);
                        notify.send(()).unwrap();
                        let error = first.unwrap_err();
                        assert!(matches!(error.raw_os_error(), Some(5 | 32)), "{error}");
                        let deadline = Instant::now() + Duration::from_secs(10);
                        let mut attempts = 1;
                        while let Err(error) = fs::rename(slot, parked) {
                            assert!(matches!(error.raw_os_error(), Some(5 | 32)), "{error}");
                            assert!(Instant::now() < deadline, "pinned after task completion");
                            attempts += 1;
                            thread::yield_now();
                        }
                        fs::rename(link, slot).unwrap();
                        attempts
                    }
                });
                let ready = Mutex::new(ready);
                let r = f.run(Arc::new(move || {
                    go.send(()).unwrap();
                    ready
                        .lock()
                        .unwrap()
                        .recv_timeout(Duration::from_secs(10))
                        .unwrap();
                    Ok(())
                }));
                assert!(r.errors.is_empty(), "{:?}", r.errors);
                assert!(r.effects.contains(&f.member));
                blocked += race.join().unwrap();
            });
            fs::rename(slot, &link).unwrap();
            fs::rename(&parked, slot).unwrap();
            assert_eq!(fs::read(&f.member).unwrap(), f.data);
            assert_eq!(fs::read(&f.source).unwrap(), bytes);
            assert!(fs::read_dir(&f.target).unwrap().all(|e| {
                !e.unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".anova-")
            }));
            check_outside(outside.path());
            completed += 1;
        }
    }
    fs::remove_dir(&link).unwrap();
    outside.close().unwrap();
    spare.close().unwrap();
    println!(
        "{format:?} classic={classic} rejected={rejected} published={completed} blocked_swaps={blocked}"
    );
}

fn verify_changed_objects(format: Format) {
    // Change the payload between catalog capture and the job's fresh open.
    // A byte-for-byte copy is still a distinct file identity.
    let f = Fixture::new(format, false);
    let snapshot = Snapshot::open(&f.source, || false).unwrap();
    let saved = f.source.with_extension("old");
    fs::rename(&f.source, &saved).unwrap();
    fs::copy(&saved, &f.source).unwrap();
    let job = ArchiveJob::Extract {
        source: f.source.clone(),
        destination: f.target.clone(),
        guard: Arc::new(move || snapshot.validate().map_err(|_| invalid("Source changed"))),
        password: None,
        selected: None,
    };
    let r = extract(job);
    assert_eq!(r.state, TaskState::Failed);
    assert_eq!(r.errors[0].source.to_string(), "Source changed");
    assert!(r.effects.is_empty());
    assert!(!f.target.try_exists().unwrap());

    for prior in [false, true] {
        // A late file must not inherit an earlier Replace-all approval,
        // even when the new file has exactly the same size as the old one.
        let f = Fixture::new(format, false);
        let member = f.member.clone();
        fs::create_dir_all(member.parent().unwrap()).unwrap();
        if prior {
            fs::write(&member, "original").unwrap();
        }
        let parked = member.with_extension("original");
        let old = parked.clone();
        let r = f.run(Arc::new(move || {
            if prior {
                fs::rename(&member, &old)?;
            }
            File::create_new(&member)?.write_all(b"replaced")
        }));
        assert_eq!(r.errors.len(), 1);
        assert_eq!(
            r.errors[0].source.to_string(),
            "Destination changed during archive preparation"
        );
        assert!(r.effects.is_empty());
        assert_eq!(fs::read(&f.member).unwrap(), b"replaced");
        if prior {
            assert_eq!(fs::read(&parked).unwrap(), b"original");
        }
    }
}

#[test]
fn zip_and_seven_directory_swaps() {
    campaign(Format::Zip, true);
    campaign(Format::Zip, false);
    campaign(Format::SevenZip, false);
}

#[test]
#[ignore = "Run docs/validation/m10/archive_races.py with the pinned libarchive sources"]
fn rar_directory_swaps() {
    campaign(Format::Rar4, false);
    campaign(Format::Rar5, false);
}
