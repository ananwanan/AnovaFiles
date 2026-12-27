//! A single long-lived process runs the production workers repeatedly.
//! The PowerShell driver measures resources and provides a watchdog.
use super::*;
use anova_fs::tools::Job;
use std::io::Write;

fn search_pair(index: &Index, root: &Path, expected: &Path) {
    thread::scope(|scope| {
        let recursive = scope.spawn(|| {
            let q = SearchQuery {
                scope: SearchScope::Tree(root.into()),
                pattern: "anchor".into(),
                options: Default::default(),
            };
            let mut hits = Results::default();
            anova_fs::recursive::Recursive.run(&q, &mut hits).unwrap();
            hits.0
        });
        let indexed = index.find(root, "anchor").unwrap();
        let direct = recursive.join().unwrap();
        for hits in [&indexed, &direct] {
            assert_eq!(hits.len(), 1);
            assert_eq!(hits[0].id.0, expected);
        }
    });
}

fn rebuild_under_churn(index: &Index, root: &Path, anchor: &Path) -> TestResult {
    let scan = Arc::new(anova_fs::index::Scan::default());
    scan.pause(true);
    index.service.submit(Action::Refresh(1, scan.clone()))?;
    index.wait(|e| matches!(e, Event::Started(_, token) if Arc::ptr_eq(&token, &scan)));
    // The production watch is armed before Started. Force more than its
    // 64 KiB record budget while the worker is prevented from draining it.
    let a = root.join("a".repeat(140));
    let b = root.join("b".repeat(140));
    // The first completion may cover only the very first change. Start
    // with a rename, which always requires full reconciliation, then
    // saturate any OS-side buffer while that completion is pending.
    let original = root.join("index-0");
    fs::rename(&original, &a)?;
    for _ in 0..96 {
        fs::rename(&a, &b)?;
        fs::rename(&b, &a)?;
    }
    fs::rename(&a, &original)?;
    scan.pause(false);
    index.wait(|e| {
        matches!(e, Event::State(state) if state.roots[0].state == "pending"
        && state.roots[0].diagnostic == "Changed during scan")
    });
    index.ready(1);
    search_pair(index, root, anchor);
    Ok(())
}

fn archive_cycle(root: &Path, sample: &Path) -> TestResult {
    let tmp = tempfile::tempdir_in(root)?;
    let path = tmp.path();
    let zip = path.join("tree.zip");
    fs::write(
        &zip,
        include_bytes!("../../../../docs/validation/m8/tree.zip"),
    )?;
    let rar = path.join("example.rar");
    fs::copy(sample, &rar)?;
    let bytes = b"repeated archive integrity check";
    let input = path.join("report.txt");
    fs::write(&input, bytes)?;
    let seven = path.join("example.7z");
    let mut selected = SelectionState::default();
    selected.select(
        Arc::new(FileEntry {
            id: EntryId(input),
            name: "report.txt".into(),
            kind: EntryKind::File,
            size: Some(bytes.len() as u64),
            modified: None,
            hidden: false,
            identity: None,
        }),
        true,
    );
    let result = archive(
        ArchiveJob::Create {
            sources: selected.snapshot(),
            destination: seven.clone(),
            options: Compression {
                level: 1,
                solid: false,
                encrypt_headers: false,
                volume_bytes: None,
                rar_backend: None,
            },
            password: None,
        },
        false,
    );
    assert_eq!(result.state, TaskState::Completed, "{:?}", result.errors);
    for (src, format, member, expected) in [
        (&zip, Format::Zip, "dir/sub/hello.txt", &b"hello"[..]),
        (&seven, Format::SevenZip, "report.txt", &bytes[..]),
        (
            &rar,
            Format::Rar5,
            "helloworld.txt",
            &b"hello libarchive test suite!\n"[..],
        ),
    ] {
        let catalog = Arc::new(Snapshot::open(src, || false).unwrap());
        assert_eq!(catalog.format, format);
        let dest = path.join(format!("{format:?}"));
        let r = archive(extract(&catalog, src, dest.clone()), false);
        assert_eq!(r.state, TaskState::Completed, "{:?}", r.errors);
        assert_eq!(fs::read(dest.join(member))?, expected);
    }
    tmp.close()?;
    Ok(())
}

fn tools(root: &Path) -> TestResult {
    let job = Job {
        algorithms: [true, false, false, false, false, false],
        ..Default::default()
    };
    let hashes = job.checksums(vec![root.join("large.bin")], false)?;
    assert_eq!(hashes.len(), 1);
    assert_eq!(
        hashes[0].digest,
        "254bcc3fc4f27172636df4bf32de9f107f620d559b20d760197e452b97453917"
    );
    let duplicates = job.duplicates(vec![root.into()])?;
    assert_eq!(duplicates.iter().filter(|r| r.group == 1).count(), 2);
    let totals = job.usage(vec![root.into()])?;
    assert_eq!((totals[0].files, totals[0].size), (3, (128 + 2) << 20));
    Ok(())
}

#[test]
#[ignore = "Run via docs/validation/m10/mixed_io.ps1"]
fn mixed_io() -> TestResult {
    let duration = Duration::from_secs(std::env::var("ANOVA_MIXED_SECONDS")?.parse()?);
    let mut state: u32 = std::env::var("ANOVA_MIXED_SEED")?.parse()?;
    assert!(state != 0 && (1..=28800).contains(&duration.as_secs()));
    let scratch = PathBuf::from(std::env::var_os("ANOVA_MIXED_ROOT").unwrap());
    let tmp = tempfile::tempdir_in(&scratch)?;
    let root = tmp.path().join("online");
    let offline = tmp.path().join("detached");
    let db = tmp.path().join("private/index.db");
    let data = tmp.path().join("tools");
    fs::create_dir(&root)?;
    fs::create_dir(&data)?;
    let anchor = root.join("anchor.txt");
    fs::write(&anchor, b"never modify")?;
    for i in 0..96 {
        fs::File::create_new(root.join(format!("index-{i}")))?;
    }
    fs::File::create_new(data.join("large.bin"))?.set_len(128 << 20)?;
    for leaf in ["one", "two"] {
        fs::write(data.join(leaf), vec![77; 1 << 20])?;
    }
    let mut index = Index::new(&db);
    index.service.submit(Action::Add(root.clone()))?;
    index.ready(1);
    let now = Instant::now();
    let mut cycles = 0u64;
    let mut next_log = 30;
    loop {
        let mut order = [0, 1, 2, 3, 4];
        for i in (1..order.len()).rev() {
            // xorshift32 gives the same action sequence on every host.
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            order.swap(i, state as usize % (i + 1));
        }
        for action in order {
            if cycles == 0 {
                println!("first cycle action={action}");
            }
            match action {
                0 => rebuild_under_churn(&index, &root, &anchor)?,
                1 => {
                    // Simulate a volume going offline by withdrawing only
                    // the test root. Restore the very same NTFS object.
                    fs::rename(&root, &offline)?;
                    index.service.submit(Action::Refresh(1, Arc::default()))?;
                    index.wait(
                        |e| matches!(e, Event::State(s) if s.roots[0].state == "unavailable"),
                    );
                    assert!(index.find(&root, "anchor").is_err());
                    fs::rename(&offline, &root)?;
                    index.service.submit(Action::Refresh(1, Arc::default()))?;
                    index.ready(1);
                    search_pair(&index, &root, &anchor);
                }
                2 => {
                    let scan = Arc::new(anova_fs::index::Scan::default());
                    scan.pause(true);
                    index.service.submit(Action::Refresh(1, scan.clone()))?;
                    index.wait(
                        |e| matches!(e, Event::Started(_, token) if Arc::ptr_eq(&token, &scan)),
                    );
                    archive_cycle(tmp.path(), &scratch.join("sample.rar"))?;
                    scan.cancel();
                    index.wait(|e| {
                        matches!(
                            e,
                            Event::Finished {
                                cancelled: true,
                                ..
                            }
                        )
                    });
                    index.service.submit(Action::Refresh(1, Arc::default()))?;
                    index.ready(1);
                }
                3 => {
                    thread::scope(|scope| {
                        let hashes = scope.spawn(|| tools(&data).unwrap());
                        search_pair(&index, &root, &anchor);
                        hashes.join().unwrap();
                    });
                }
                _ => {
                    index.close();
                    let change = root.join(format!("offline-{cycles}"));
                    fs::write(&change, b"detached write")?;
                    index = Index::new(&db);
                    index.ready(1);
                    index.expect(&root, "offline-", &[&change]);
                    fs::remove_file(change)?;
                    index.expect(&root, "offline-", &[]);
                }
            }
            thread::sleep(Duration::from_millis(90));
        }
        cycles += 1;
        assert_eq!(fs::read(&anchor)?, b"never modify");
        assert_eq!(fs::read_dir(&root)?.count(), 97);
        let elapsed = now.elapsed();
        if elapsed.as_secs() >= next_log || elapsed >= duration {
            println!(
                "elapsed={:.2}s cycles={cycles} rng_state={state}",
                elapsed.as_secs_f64()
            );
            std::io::stdout().flush()?;
            next_log += 30;
        }
        if elapsed >= duration {
            break;
        }
    }
    index.close();
    let conn = rusqlite::Connection::open(&db)?;
    assert_eq!(
        conn.query_row("PRAGMA integrity_check", [], |row| row.get::<_, String>(0))?,
        "ok"
    );
    drop(conn);
    tmp.close()?;
    println!("PASS {cycles} mixed cycles, database integrity and cleanup");
    Ok(())
}
