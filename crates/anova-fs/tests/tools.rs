#![cfg(windows)]
use anova_fs::tools::*;
use std::fs;
#[test]
fn round_trip() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("数据 1");
    fs::write(&p, b"abc").unwrap();
    let mut j = Job {
        algorithms: [true; 6],
        ..Default::default()
    };
    let rows = j.checksums(vec![p.clone()], false).unwrap();
    assert_eq!(
        rows.iter().map(|r| r.digest.as_str()).collect::<Vec<_>>(),
        [
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            "352441c2",
            "900150983cd24fb0d6963f7d28e17f72",
            "a9993e364706816aba3e25717850c26c9cd0d89d",
            "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f",
            "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"
        ]
    );
    j.argument = tmp.path().join("manifest").to_str().unwrap().into();
    j.export(&rows).unwrap();
    assert!(j.export(&rows).is_err());
    j.algorithms[1..].fill(false);
    assert_eq!(j.checksums(vec![], true).unwrap().len(), 6);
    assert_eq!(
        j.checksums(vec![], true).unwrap()[0].detail,
        "SHA256 Matched"
    );
    fs::write(p, []).unwrap();
    assert_eq!(
        j.checksums(vec![], true).unwrap()[0].detail,
        "SHA256 Mismatched"
    );
}
#[test]
fn named_streams_exclude_duplicates_and_block_live_approval() -> std::io::Result<()> {
    use anova_core::tools::ResultState;
    let root = tempfile::tempdir()?;
    let p = root.path();
    for name in ["first", "second", "third"] {
        fs::write(p.join(name), b"same")?;
    }
    fs::write(p.join("third:notes"), b"different")?;
    let job = Job::default();
    let rows = job.duplicates(vec![p.into()])?;
    assert_eq!(rows.len(), 3);
    let skipped = rows.iter().find(|r| r.path == p.join("third")).unwrap();
    assert_eq!(skipped.state, ResultState::Skipped);
    assert!(skipped.detail.contains("named data streams"));
    assert_eq!(skipped.group, 0);
    let mut pair = rows
        .into_iter()
        .filter(|r| r.group != 0)
        .collect::<Vec<_>>();
    assert_eq!(pair.len(), 2);
    job.review_one(&pair, 0)?;
    // Capture the new stamp too. Even matching main bytes, IDs and
    // metadata cannot authorize recycling a file with extra streams.
    let path = pair[0].path.clone();
    let mut stream = path.as_os_str().to_owned();
    stream.push(":late");
    fs::write(&stream, b"unique")?;
    let updated = job.scan(vec![path])?;
    pair[0].info = updated[0].info;
    for i in [0, 1] {
        let e = job.review_one(&pair, i).unwrap_err();
        assert!(e.to_string().contains("named data streams"), "{e}");
    }
    pair[0].marked = true;
    assert!(job.recycle_marked(&pair, false).is_err());
    assert_eq!(fs::read(&stream)?, b"unique");
    assert_eq!(fs::read(p.join("third:notes"))?, b"different");
    root.close()
}

#[test]
fn independent_copies() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path();
    let a = p.join("a");
    let b = p.join("b");
    fs::write(&a, vec![1; 300000]).unwrap();
    fs::hard_link(&a, p.join("alias")).unwrap();
    fs::copy(&a, &b).unwrap();
    fs::write(p.join("c"), vec![2; 300000]).unwrap();
    let j = Job::default();
    let rows = j.duplicates(vec![p.into(), a.clone()]).unwrap();
    assert_eq!(rows.iter().filter(|r| r.group == 1).count(), 2);
    assert_eq!(rows.len(), 3);
    let i = rows.iter().position(|r| r.path == b).unwrap();
    fs::write(a, b"changed").unwrap();
    assert!(j.recycle_one(&rows, i).is_err());
    assert!(b.exists());
}
#[test]
fn totals() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let sub = root.join("sub");
    fs::create_dir(&sub).unwrap();
    let p = sub.join("data");
    fs::write(&p, vec![7; 65536]).unwrap();
    fs::hard_link(&p, root.join("link")).unwrap();
    let j = Job::default();
    let rows = j.usage(vec![root.into(), sub.clone()]).unwrap();
    assert_eq!((rows[0].size, rows[0].files, rows[0].dirs), (131072, 2, 1));
    assert_eq!(rows[0].allocated, rows[1].allocated);
    assert_eq!(j.view(&rows, Some(&sub), false, "data").unwrap().len(), 1);
    j.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(j.scan(vec![root.into()]).is_err());
}
#[test]
#[ignore = "release workload"]
fn advanced_scale() {
    use std::time::Instant;
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("data");
    let mut j = Job {
        algorithms: [true, false, false, false, false, false],
        ..Default::default()
    };
    for size in [0, 4096, 1048576, 104857600, 1073741824] {
        let file = fs::File::create(&p).unwrap();
        file.set_len(size).unwrap();
        drop(file);
        for multi in [false, true] {
            j.algorithms[1..].fill(multi);
            let now = Instant::now();
            let rows = j.checksums(vec![p.clone()], false).unwrap();
            assert!(!rows[0].digest.is_empty());
            println!("{size} multi={multi} {:?}", now.elapsed())
        }
    }
    fs::remove_file(&p).unwrap();
    for i in 0..1000 {
        fs::write(tmp.path().join(i.to_string()), (i % 100u32).to_le_bytes()).unwrap()
    }
    for mode in 0..3 {
        let now = Instant::now();
        let roots = vec![tmp.path().into()];
        let rows = match mode {
            0 => j.usage(roots),
            1 => j.duplicates(roots),
            _ => j.checksums(roots, false),
        }
        .unwrap();
        println!("1000 mode={mode} rows={} {:?}", rows.len(), now.elapsed());
        if mode == 0 {
            for n in [100, 1000, 10000, 100000] {
                let mut data = vec![rows[1].clone(); n];
                for (i, r) in data.iter_mut().enumerate() {
                    r.size = (i * 7919 % n) as u64
                }
                let now = Instant::now();
                let sorted = j.view(&data, None, false, "").unwrap();
                assert_eq!(sorted.len(), n);
                println!("sort {n} {:?}", now.elapsed());
            }
        }
    }
}

#[test]
fn manifest_boundaries() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("root");
    fs::create_dir(&root).unwrap();
    let sentinel = temp.path().join("sentinel");
    fs::write(&sentinel, b"abc").unwrap();
    let manifest = root.join("list");
    let j = Job {
        argument: manifest.to_str().unwrap().into(),
        algorithms: [false, true, false, false, false, false],
        ..Default::default()
    };
    fs::write(
        &manifest,
        "\u{feff}352441C2 *../sentinel\r\n352441c2  missing\ninvalid",
    )
    .unwrap();
    let rows = j.checksums(vec![], true).unwrap();
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().all(|r| r.info.is_none()));
    fs::write(&manifest, "352441C2 *x\n352441c2  x").unwrap();
    assert!(j.checksums(vec![], true).is_err());
    assert_eq!(fs::read(sentinel).unwrap(), b"abc");
}

#[test]
fn marked_cleanup_preflight() {
    let tmp = tempfile::tempdir().unwrap();
    for name in ["a", "b", "c"] {
        fs::write(tmp.path().join(name), b"same").unwrap()
    }
    let j = Job::default();
    let rows = j.duplicates(vec![tmp.path().into()]).unwrap();
    for mode in ["Keep first", "Keep oldest", "Keep newest", "Invert"] {
        let marked = j.mark(&rows, mode, 0).unwrap();
        assert_eq!(j.recycle_marked(&marked, false).unwrap(), 2);
        assert_eq!(marked.iter().filter(|r| !r.marked).count(), 1);
    }
    let mut unsafe_plan = rows;
    for r in &mut unsafe_plan {
        r.marked = true
    }
    assert!(j.recycle_marked(&unsafe_plan, false).is_err());
    assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 3);
}

#[test]
fn stale_inputs_locked_files_and_atomic_cancellation() -> std::io::Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("busy");
    fs::write(&path, b"abc")?;
    let output = tmp.path().join("data.json");
    let lock = fs::File::options().read(true).share_mode(0).open(&path)?;
    let mut job = Job {
        algorithms: [true, false, false, false, false, false],
        ..Default::default()
    };
    assert!(
        job.checksums(vec![path.clone()], false)?[0]
            .digest
            .is_empty()
    );
    drop(lock);
    let rows = job.checksums(vec![path.clone()], false)?;
    job.argument = output.to_str().unwrap().into();
    fs::write(&output, b"safe")?;
    let approved = job.existing_output()?;
    job.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(job.export_checked(&rows, approved).is_err());
    assert_eq!(fs::read(output)?, b"safe");
    Ok(())
}
#[test]
fn multi_run_sort_and_filter_are_stable() -> std::io::Result<()> {
    let tmp = tempfile::tempdir()?;
    let job = Job::default();
    let seed = job.scan(vec![tmp.path().into()])?.remove(0);
    let mut rows = vec![seed; 8193];
    for (i, r) in rows.iter_mut().enumerate() {
        r.size = (i % 3) as u64;
        r.group = i;
    }
    let ordered = job.sorted(&rows, "By size")?;
    assert_eq!(ordered.len(), rows.len());
    assert!(
        ordered
            .windows(2)
            .all(|w| w[0].size > w[1].size || (w[0].size == w[1].size && w[0].group < w[1].group))
    );
    Ok(())
}
#[test]
#[ignore = "release advanced stage metrics"]
fn stage_metrics() -> std::io::Result<()> {
    use std::sync::atomic::Ordering;
    use std::time::Instant;
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    for distribution in ["unique", "mostly", "identical", "same-size"] {
        let dir = root.join(distribution);
        fs::create_dir(&dir)?;
        for i in 0..256usize {
            let data = match distribution {
                "unique" => vec![0; i],
                "mostly" => vec![0; i.min(240)],
                "identical" => vec![7; 8192],
                _ => i.to_le_bytes().to_vec(),
            };
            fs::write(dir.join(i.to_string()), data)?;
        }
        fs::hard_link(dir.join("0"), dir.join("alias"))?;
        let job = Job::default();
        let start = Instant::now();
        let rows = job.duplicates(vec![dir.clone(), dir.join("1")])?;
        println!(
            "{distribution} {:?} rows={} {:?}",
            start.elapsed(),
            rows.len(),
            job.metrics
        );
        if distribution == "unique" {
            assert_eq!(job.metrics.hashed.load(Ordering::Relaxed), 0)
        }
    }
    let mut deep = root.join("deep");
    fs::create_dir(&deep)?;
    for _ in 0..64 {
        deep = deep.join("segment");
        fs::create_dir(&deep)?;
        fs::write(deep.join("empty"), [])?
    }
    let job = Job::default();
    let (tx, rx) = async_channel::bounded(1);
    let mut scan = job.clone();
    scan.progress = Some(tx);
    let started = Instant::now();
    let rows = std::thread::scope(|scope| {
        let worker = scope.spawn(|| scan.usage(vec![root.into()]));
        rx.recv_blocking().unwrap();
        println!("first progress {:?}", started.elapsed());
        worker.join().unwrap()
    })?;
    println!(
        "mixed tree {:?}, {} rows {:?}",
        started.elapsed(),
        rows.len(),
        job.metrics
    );
    for n in [100, 1000, 10000, 100000] {
        let mut data = vec![rows[0].clone(); n];
        for (i, r) in data.iter_mut().enumerate() {
            r.size = (i * 173 % n) as u64
        }
        let start = Instant::now();
        let sorted = job.sorted(&data, "By size")?;
        let sort = start.elapsed();
        let start = Instant::now();
        let filtered = job.visible(&sorted, None)?;
        let filter = start.elapsed();
        let total = sorted.iter().map(|r| r.size as u128).sum();
        let start = Instant::now();
        for _ in 0..1000 {
            std::hint::black_box(anova_core::tools::strip(
                sorted.iter().map(|r| r.size as u128),
                total,
            ));
        }
        println!(
            "{n} sort {sort:?}, filter {filter:?} ({} rows), strip {:?}/layout",
            filtered.len(),
            start.elapsed() / 1000
        );
    }
    // Exercise the full geometry budget as well as a wide view where
    // every individual file falls below the one-percent cutoff.
    {
        let mut sample = rows.iter().find(|r| !r.directory()).unwrap().clone();
        sample.size = 1;
        let mut data = vec![sample; 100_000];
        for (i, item) in data.iter_mut().step_by(2048).take(48).enumerate() {
            item.size = 100_000 + 1000 * i as u64;
        }
        let start = Instant::now();
        let map = job.map_data(&data, false)?;
        let prep = start.elapsed();
        let layout = || anova_core::tools::treemap(&map.top, map.total, 8.);
        let tiles = layout();
        assert_eq!(tiles.len(), 49);
        assert_eq!(tiles.iter().filter(|t| t.row.is_none()).count(), 1);
        let start = Instant::now();
        for _ in 0..10_000 {
            std::hint::black_box(layout());
        }
        println!(
            "100000 rows, 48 heavy tiles plus Other, prep {prep:?}, geometry {:?}/layout",
            start.elapsed() / 10_000
        );
    }
    let big = root.join("large");
    fs::File::create(&big)?.set_len(1024 * 1024 * 1024)?;
    let hash = Job {
        algorithms: [true; 6],
        ..Default::default()
    };
    std::thread::scope(|scope| {
        let worker = scope.spawn(|| hash.checksums(vec![big], false));
        while hash.metrics.hashed_bytes.load(Ordering::Relaxed) < 1048576 && !worker.is_finished() {
            std::thread::sleep(std::time::Duration::from_millis(1))
        }
        let now = Instant::now();
        hash.cancel.store(true, Ordering::Relaxed);
        assert!(worker.join().unwrap().is_err());
        println!(
            "cancel to worker exit {:?} {:?}",
            now.elapsed(),
            hash.metrics
        );
    });
    Ok(())
}

#[test]
fn interactive_cancellation_keeps_discovered_rows() -> std::io::Result<()> {
    use anova_core::tools::ResultState;
    use std::sync::atomic::Ordering;
    let tmp = tempfile::tempdir()?;
    let first = tmp.path().join("a");
    fs::write(&first, [])?;
    fs::File::create(tmp.path().join("b"))?.set_len(128 << 20)?;
    fs::write(tmp.path().join("c"), b"tail")?;
    let job = Job {
        algorithms: [true; 6],
        ..Default::default()
    };
    let rows = std::thread::scope(|s| {
        let worker = s.spawn(|| job.checksum_rows(vec![tmp.path().into()], false));
        while job.metrics.hashed_bytes.load(Ordering::Relaxed) < 262144 && !worker.is_finished() {
            std::thread::yield_now()
        }
        job.cancel.store(true, Ordering::Relaxed);
        worker.join().unwrap()
    })?;
    assert_eq!(rows.len(), 8);
    assert_eq!(
        rows[0].digest,
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert!(
        rows[6..]
            .iter()
            .all(|r| r.state == ResultState::Cancelled && r.digest.is_empty())
    );
    Ok(())
}

#[test]
fn reports_quote_fields_and_reject_unstable_manifests() -> std::io::Result<()> {
    let tmp = tempfile::tempdir()?;
    let file = tmp.path().join("a ,文");
    fs::write(&file, b"abc")?;
    let mut job = Job {
        algorithms: [true, false, false, false, false, false],
        argument: "0".repeat(64),
        ..Default::default()
    };
    let mut rows = job.checksums(vec![file], false)?;
    job.argument = tmp.path().join("unsafe.sha256").display().to_string();
    assert!(job.export(&rows).is_err());
    assert!(!std::path::Path::new(&job.argument).exists());
    job.argument = tmp.path().join("report.CSV").display().to_string();
    rows[0].path = "=SUM(1,2)".into();
    rows[0].detail = "\t@abc,\"quote\"".into();
    job.export(&rows)?;
    let report = fs::read_to_string(&job.argument)?;
    assert!(report.contains("\"'=SUM(1,2)\""));
    assert!(report.contains("\"'\t@abc,\"\"quote\"\"\""));
    Ok(())
}

#[test]
fn explicit_gnu_algorithm_and_line_diagnostics() -> std::io::Result<()> {
    use anova_core::tools::ResultState::*;
    let tmp = tempfile::tempdir()?;
    let list = tmp.path().join("list");
    fs::write(tmp.path().join("abc x"), b"abc")?;
    fs::write(
        &list,
        "\u{feff}352441C2 *abc x\r\nFOO (a) = abc\n1234  x\n352441c2  missing\n352441c2  C:\\a\n352441c2  NUL\n",
    )?;
    let job = Job {
        algorithms: [false, true, false, false, false, false],
        argument: list.display().to_string(),
        ..Default::default()
    };
    let rows = job.checksums(vec![], true)?;
    assert_eq!(rows.len(), 6);
    assert!(rows[0].detail.contains("Line 2: Unsupported"));
    assert!(rows[1].detail.contains("Invalid hex"));
    assert_eq!(rows.iter().filter(|r| r.state == Matched).count(), 1);
    assert_eq!(rows.iter().filter(|r| r.state == Missing).count(), 1);
    assert_eq!(rows.iter().filter(|r| r.state == Failed).count(), 4);
    Ok(())
}

#[test]
fn same_edges_and_names_are_insufficient_and_keeper_must_survive() -> std::io::Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("scope");
    let other = root.join("nested");
    fs::create_dir_all(&other)?;
    let sentinel = temp.path().join("outside");
    fs::write(&sentinel, b"unchanged")?;
    let mut bytes = vec![7; 524288];
    let keep = root.join("a.txt");
    fs::write(&keep, &bytes)?;
    fs::write(root.join("b.TXT"), &bytes)?;
    fs::write(root.join("no.bin"), &bytes)?;
    bytes[262144] = 8;
    fs::write(other.join("a.txt"), bytes)?;
    let job = Job {
        argument: "ext=txt;min=1;max=524288;exclude=temp*".into(),
        ..Default::default()
    };
    let rows = job.duplicates(vec![root.clone(), other, keep.clone(), root.clone()])?;
    assert_eq!(rows.len(), 2);
    assert_eq!(
        job.metrics
            .hashed
            .load(std::sync::atomic::Ordering::Relaxed),
        3
    );
    job.review_one(&rows, 1)?;
    fs::remove_file(&keep)?;
    assert!(job.review_one(&rows, 1).is_err());
    assert!(job.recycle_one(&rows, 1).is_err());
    assert!(root.join("b.TXT").exists());
    assert_eq!(fs::read(sentinel)?, b"unchanged");
    Ok(())
}

#[test]
fn all_selection_helpers_preserve_a_keeper_per_group() -> std::io::Result<()> {
    let temp = tempfile::tempdir()?;
    for i in 0..9 {
        fs::write(temp.path().join(i.to_string()), vec![3; i % 3])?
    }
    let job = Job::default();
    let mut rows = job.duplicates(vec![temp.path().into()])?;
    assert_eq!(rows.len(), 9);
    for mode in [
        "Keep newest",
        "Keep oldest",
        "Keep first",
        "Toggle",
        "Invert",
        "Clear",
    ] {
        rows = job.mark(&rows, mode, 0)?;
        for group in 1..=3 {
            assert!(rows.iter().any(|r| r.group == group && !r.marked));
        }
    }
    assert!(rows.iter().all(|r| !r.marked));
    Ok(())
}

#[test]
fn partial_folder_and_bounded_progress() -> std::io::Result<()> {
    use anova_core::tools::ResultState;
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    for i in 0..300 {
        fs::write(root.join(i.to_string()), [1; 17])?
    }
    let (tx, rx) = async_channel::bounded(4);
    let job = Job {
        progress: Some(tx),
        ..Default::default()
    };
    let rows = job.usage(vec![root.into()])?;
    assert_eq!(rows[0].direct, 5100);
    let snapshots: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
    assert!(snapshots.iter().all(|(_, batch)| batch.len() <= 64));
    assert!(snapshots.iter().any(|(_, batch)| {
        batch
            .iter()
            .any(|r| r.state == ResultState::Calculating && r.path == root && r.size == 127 * 17)
    }));
    Ok(())
}

#[test]
fn ordered_sibling_batches_keep_errors_subtrees_and_hard_links_aligned() -> std::io::Result<()> {
    use anova_core::tools::ResultState;
    use std::{collections::BTreeMap, sync::atomic::Ordering};

    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let mut expected = BTreeMap::new();
    // Distinct lengths catch a reply applied to a different path, even
    // when the aggregate number of files and bytes would still be correct.
    for i in 0..1200u64 {
        let prefix = if i < 700 { "Item" } else { "item" };
        let path = root.join(format!("{prefix}-{i:04}"));
        fs::File::create_new(&path)?.set_len(i + 1)?;
        expected.insert(path, Some(i + 1));
    }
    let first = root.join("Item-0002");
    let sub = root.join("item-0750-sub");
    fs::create_dir(&sub)?;
    let alias = sub.join("alias-雪");
    fs::hard_link(&first, &alias)?;
    expected.insert(sub.clone(), Some(3));
    expected.insert(alias.clone(), Some(3));
    // A protected component is rejected by the same leaf policy inside a
    // read-ahead batch. A missing explicit root also interrupts a file run.
    let protected = root.join("System Volume Information");
    fs::write(&protected, b"untouched")?;
    expected.insert(protected.clone(), None);
    let missing = root.join("item-1024-missing");
    expected.insert(missing.clone(), None);
    let job = Job::default();
    let rows = job.usage(vec![
        sub.clone(),
        missing.clone(),
        root.into(),
        first.clone(),
    ])?;
    assert_eq!(rows.len(), expected.len() + 1);
    assert_eq!(
        (rows[0].files, rows[0].dirs, rows[0].incomplete),
        (1201, 1, 2)
    );
    assert_eq!(rows[0].size, 1200 * 1201 / 2 + 3);
    assert_eq!(job.metrics.failed.load(Ordering::Relaxed), 2);
    assert_eq!(job.metrics.skipped.load(Ordering::Relaxed), 0);
    let mut owner = None;
    for (row, (path, size)) in rows[1..].iter().zip(expected) {
        assert_eq!(row.path, path);
        if path == protected {
            assert_eq!(row.state, ResultState::Failed);
        } else if path == missing {
            assert_eq!(row.state, ResultState::Missing);
        } else {
            assert_eq!(row.state, ResultState::Completed);
            assert_eq!(Some(row.size), size);
        }
        if path == first {
            assert_eq!(row.links, 2);
            owner = row.info;
        } else if path == alias {
            assert_eq!(row.depth, 2);
            assert!(owner.is_some());
            assert_eq!(row.info, owner);
            assert_eq!(row.allocated, Some(0));
            assert!(row.detail.contains("Hard link"));
        }
    }
    assert_eq!(fs::read(protected)?, b"untouched");
    Ok(())
}

#[test]
#[allow(unsafe_code)]
#[ignore = "requires NTFS, fsutil sparse, compact and icacls"]
fn ntfs_storage_matrix() -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use std::process::Command;
    use windows_sys::Win32::Storage::FileSystem::GetCompressedFileSizeW;
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("tree");
    let outside = tmp.path().join("other");
    let blocked = root.join("denied");
    fs::create_dir_all(&blocked)?;
    fs::create_dir(&outside)?;
    let sentinel = outside.join("sentinel");
    fs::write(&sentinel, b"external")?;
    fs::write(blocked.join("denied"), b"secret")?;
    let sparse = root.join("sparse");
    fs::File::create(&sparse)?;
    assert!(
        Command::new("fsutil")
            .args(["sparse", "setflag"])
            .arg(&sparse)
            .status()?
            .success()
    );
    fs::File::options()
        .write(true)
        .open(&sparse)?
        .set_len(4_294_967_297)?;
    let packed = root.join("packed");
    fs::write(&packed, vec![42; 1024 * 1024])?;
    assert!(
        Command::new("compact")
            .args(["/c", "/f", "/q"])
            .arg(&packed)
            .status()?
            .success()
    );
    let junction = root.join("junction");
    assert!(
        Command::new("cmd")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(&junction)
            .arg(&outside)
            .status()?
            .success()
    );
    let other = tmp.path().join("independent");
    fs::create_dir(&other)?;
    let link = other.join("link");
    fs::hard_link(&packed, &link)?;
    let acl = |a: &[&str]| Command::new("icacls").arg(&blocked).args(a).status();
    assert!(acl(&["/deny", "*S-1-1-0:(RD)"])?.success());
    let result = Job::default().usage(vec![
        root.clone(),
        sparse.clone(),
        other.clone(),
        packed.clone(),
    ]);
    assert!(acl(&["/remove:d", "*S-1-1-0"])?.success());
    let rows = result?;
    let find = |path: &std::path::Path| {
        rows.iter()
            .find(|r| r.path == path && r.info.is_some())
            .unwrap()
    };
    assert_eq!(find(&root).size, 4_294_967_297 + 1_048_576);
    assert_eq!(find(&root).incomplete, 2);
    assert_eq!(find(&root).allocated, None);
    assert_eq!(find(&packed).allocated, Some(0));
    for p in [&sparse, &link] {
        let mut high = 0;
        let wide: Vec<_> = p.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: A terminated local test path and valid output pointer are live for the query.
        let low = unsafe { GetCompressedFileSizeW(wide.as_ptr(), &mut high) };
        assert_ne!(low, u32::MAX);
        let expected = (u64::from(high) << 32) | u64::from(low);
        println!(
            "{} logical={} allocated={} independent={expected}",
            p.file_name().unwrap().to_string_lossy(),
            find(p).size,
            find(p).allocated.unwrap()
        );
        assert_eq!(find(p).allocated, Some(expected));
        assert!(expected < find(p).size);
    }
    let manifest = root.join("manifest");
    fs::write(&manifest, "352441c2 *junction/sentinel")?;
    let job = Job {
        argument: manifest.display().to_string(),
        algorithms: [false, true, false, false, false, false],
        ..Default::default()
    };
    let entry = job.checksums(vec![], true)?.remove(0);
    assert!(entry.digest.is_empty() && entry.detail.to_lowercase().contains("reparse"));
    assert_eq!(fs::read(sentinel)?, b"external");
    Ok(())
}

#[test]
#[ignore = "creates 100,000 disposable NTFS files for release measurements"]
fn wide_storage_and_cancel() -> std::io::Result<()> {
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("wide");
    fs::create_dir(&root)?;
    let sentinel = tmp.path().join("sentinel");
    fs::write(&sentinel, b"untouched")?;
    let mut expected = 0;
    for dir in 0..100 {
        let folder = root.join(format!("{dir:03}"));
        fs::create_dir(&folder)?;
        for i in 0..1000 {
            let path = folder.join(format!("{i:04}.dat"));
            let size = if i % 3 == 0 {
                0
            } else {
                (dir * 1000 + i) % 4096
            };
            fs::File::create(path)?.set_len(size)?;
            expected += size;
        }
    }
    for pass in 1..=2 {
        let (tx, rx) = async_channel::bounded(1);
        let job = Job {
            progress: Some(tx),
            ..Default::default()
        };
        let start = Instant::now();
        let rows = std::thread::scope(|s| {
            let worker = s.spawn(|| job.usage(vec![root.clone()]));
            loop {
                if let Ok((_, batch)) = rx.try_recv() {
                    if !batch.is_empty() {
                        println!("pass={pass} first nonempty batch {:?}", start.elapsed());
                        break;
                    }
                } else if worker.is_finished() {
                    panic!("no partial results")
                } else {
                    std::thread::sleep(Duration::from_millis(1))
                }
            }
            worker.join().unwrap()
        })?;
        println!("pass={pass} total={:?} {:?}", start.elapsed(), job.metrics);
        assert_eq!(
            (rows[0].files, rows[0].dirs, rows[0].size),
            (100000, 100, expected)
        );
        let start = Instant::now();
        let sorted = job.summary(&rows, "Files", false)?;
        let sort = start.elapsed();
        let start = Instant::now();
        let filtered = job.view(&rows, None, false, "001.dat")?;
        let filter = start.elapsed();
        assert_eq!(filtered.len(), 100);
        let start = Instant::now();
        let map = job.map_data(&sorted, false)?;
        let prep = start.elapsed();
        let start = Instant::now();
        for _ in 0..10000 {
            std::hint::black_box(anova_core::tools::treemap(&map.top, map.total, 5.));
        }
        println!(
            "pass={pass} sort {sort:?} filter {filter:?} map prep {prep:?} layout {:?}",
            start.elapsed() / 10000
        );
    }
    for mode in ["duplicates", "usage"] {
        let (tx, rx) = async_channel::bounded(1);
        let job = Job {
            progress: Some(tx),
            ..Default::default()
        };
        std::thread::scope(|s| {
            let worker = s.spawn(|| {
                if mode == "usage" {
                    job.usage(vec![root.clone()])
                } else {
                    job.duplicates(vec![root.clone()])
                }
            });
            while !worker.is_finished() {
                if rx.try_recv().is_ok_and(|(_, batch)| !batch.is_empty()) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(1))
            }
            let start = Instant::now();
            job.cancel.store(true, Ordering::Relaxed);
            assert!(worker.join().unwrap().is_err());
            println!("{mode} cancellation to exit {:?}", start.elapsed());
        });
    }
    assert_eq!(fs::read(&sentinel)?, b"untouched");
    Ok(())
}

#[test]
fn independently_ranked_roots_and_treemap_ids() -> std::io::Result<()> {
    let tmp = tempfile::tempdir()?;
    let a = tmp.path().join("A");
    let b = tmp.path().join("B");
    fs::create_dir(&a)?;
    fs::create_dir(&b)?;
    fs::write(a.join("first"), [0; 128])?;
    fs::write(b.join("other"), [0; 1024])?;
    let job = Job::default();
    let rows = job.usage(vec![a.clone(), b.clone(), a.join("FIRST")])?;
    let roots = job.summary(&rows, "Roots", false)?;
    assert_eq!(rows.len(), 4);
    assert_eq!(roots.len(), 2);
    assert_eq!(roots[0].path, b);
    let reversed = job.sorted(&roots, "Reverse")?;
    let map = job.map_data(&reversed, false)?;
    assert_eq!(map.total, 1152);
    assert_eq!(map.top, [(1, 1024), (0, 128)]);
    let sub = job.view(&rows, Some(&a), false, "")?;
    assert_eq!(sub.len(), 1);
    assert_eq!(sub[0].size, 128);
    Ok(())
}

#[test]
fn numeric_duplicate_filters_and_cancelled_publication() -> std::io::Result<()> {
    let tmp = tempfile::tempdir()?;
    for name in ["first", "second", "third"] {
        fs::write(tmp.path().join(name), b"duplicate")?;
    }
    let mut job = Job::default();
    let rows = job.duplicates(vec![tmp.path().into()])?;
    for query in [
        "members=3".into(),
        "duplicate=18".into(),
        "size=9".into(),
        "group=1".into(),
        format!("reclaimable={}", rows[0].savings.unwrap()),
    ] {
        job.argument = query;
        assert_eq!(job.visible(&rows, None)?.len(), 3);
    }
    job.argument = format!("modified={}", rows[0].info.unwrap().modified);
    assert!(job.visible(&rows, None)?.contains(&0));
    assert_eq!(job.visible(&rows, Some(1))?, [0]);
    job.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(job.visible(&rows, None).is_err());
    assert!(job.duplicates(vec![tmp.path().into()]).is_err());
    Ok(())
}

#[test]
fn pasted_case_and_directory_policies() -> std::io::Result<()> {
    use anova_core::tools::ResultState::*;
    let tmp = tempfile::tempdir()?;
    let sub = tmp.path().join("sub");
    let name = tmp.path().join("item");
    fs::create_dir(&sub)?;
    fs::write(sub.join("another"), b"abc")?;
    fs::write(&name, b"abc")?;
    let mut job = Job {
        shallow: true,
        algorithms: [false, true, false, false, false, false],
        argument: "352441C2".into(),
        ..Default::default()
    };
    let rows = job.checksums(vec![tmp.path().into(), name.clone()], false)?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].state, Matched);
    job.argument = "12345678".into();
    assert_eq!(
        job.checksums(vec![name.clone()], false)?[0].state,
        Mismatched
    );
    job.algorithms[0] = true;
    assert!(job.checksums(vec![name], false).is_err());
    Ok(())
}

#[test]
#[ignore = "requires symlink permission and room for four disposable 128 MiB files"]
fn links_and_live_replacement() -> std::io::Result<()> {
    use anova_core::tools::ResultState;
    use std::{
        os::windows::fs::{symlink_dir, symlink_file},
        sync::atomic::Ordering,
    };
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("scan");
    let outside = tmp.path().join("outside");
    fs::create_dir(&root)?;
    fs::create_dir(&outside)?;
    let sentinel = outside.join("untouched");
    fs::write(&sentinel, b"abc")?;
    symlink_dir(&outside, root.join("escape"))?;
    symlink_dir(&root, root.join("loop"))?;
    symlink_file(&sentinel, root.join("alias"))?;
    symlink_file(outside.join("absent"), root.join("dangling"))?;
    let rows = Job::default().usage(vec![root.clone()])?;
    assert_eq!(
        (rows.len(), rows[0].files, rows[0].size, rows[0].incomplete),
        (5, 0, 0, 4)
    );
    let manifest = root.join("list");
    fs::write(
        &manifest,
        "352441c2 *alias\n352441c2 *escape/untouched\n352441c2 *loop/alias",
    )?;
    let verify = Job {
        argument: manifest.display().to_string(),
        algorithms: [false, true, false, false, false, false],
        ..Default::default()
    };
    let checks = verify.checksums(vec![], true)?;
    assert_eq!(checks.len(), 3);
    assert!(
        checks
            .iter()
            .all(|r| r.state == ResultState::Skipped && r.digest.is_empty())
    );
    assert_eq!(verify.metrics.hashed_bytes.load(Ordering::Relaxed), 0);

    let swap = root.join("b");
    let vanish = root.join("c");
    let replacement = tmp.path().join("replacement");
    for path in [
        root.join("a"),
        swap.clone(),
        vanish.clone(),
        replacement.clone(),
    ] {
        fs::File::create(path)?.set_len(128 << 20)?;
    }
    let job = Job::default();
    let rows = std::thread::scope(|scope| -> std::io::Result<_> {
        let worker = scope.spawn(|| job.duplicates(vec![root.clone()]));
        // Wait for enumeration to finish, then change two pending candidates
        // while the first member of their size bucket is being streamed.
        while job.metrics.hashed_bytes.load(Ordering::Relaxed) == 0 && !worker.is_finished() {
            std::thread::yield_now();
        }
        fs::rename(&swap, tmp.path().join("old"))?;
        fs::rename(&replacement, &swap)?;
        fs::remove_file(&vanish)?;
        worker.join().unwrap()
    })?;
    assert!(
        rows.iter()
            .any(|r| r.path == swap && r.state == ResultState::Changed)
    );
    assert!(
        rows.iter()
            .any(|r| r.path == vanish && r.state == ResultState::Missing)
    );
    assert!(rows.iter().all(|r| r.group == 0 && r.digest.is_empty()));
    assert_eq!(job.metrics.hashed.load(Ordering::Relaxed), 1);
    assert_eq!(fs::read(&sentinel)?, b"abc");
    Ok(())
}
