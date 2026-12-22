#![cfg(windows)]
use anova_core::*;
use anova_fs::{
    Message, Operations, TaskEvent,
    archive::{Format, ProbeError, Snapshot},
};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};
use tempfile::tempdir;

fn run(job: ArchiveJob, resolution: ConflictResolution) -> TaskResult {
    let (mut lane, rx) = Operations::spawn().unwrap();
    let (id, _) = lane.submit(FileOperation::Archive(Box::new(job))).unwrap();
    loop {
        let TaskEvent(n, e) = rx.recv_blocking().unwrap();
        assert_eq!(id, n);
        match e {
            Message::Progress(_) => {}
            Message::Finished(result) => return result,
            Message::Conflict(c) => c
                .reply
                .send_blocking(ConflictPolicy {
                    resolution,
                    all: true,
                })
                .unwrap(),
        }
    }
}
fn ok(job: ArchiveJob) -> TaskResult {
    let r = run(job, ConflictResolution::Cancel);
    assert_eq!(r.state, TaskState::Completed, "{:?}", r.errors);
    r
}
fn pack(
    path: &Path,
    out: &Path,
    level: u8,
    solid: bool,
    volume_bytes: Option<u64>,
    password: Option<&str>,
    headers: bool,
) -> ArchiveJob {
    let mut selection = SelectionState::default();
    selection.select(
        Arc::new(FileEntry {
            id: EntryId(path.to_owned()),
            name: path.file_name().unwrap().to_owned(),
            kind: if path.is_dir() {
                EntryKind::Directory
            } else {
                EntryKind::File
            },
            hidden: false,
            identity: None,
            size: None,
            modified: None,
        }),
        true,
    );
    ArchiveJob::Create {
        sources: selection.snapshot(),
        destination: out.into(),
        options: Compression {
            level,
            solid,
            encrypt_headers: headers,
            volume_bytes,
            rar_backend: None,
        },
        password: password.map(str::to_owned),
    }
}
fn guard(s: &Arc<Snapshot>) -> ArchiveGuard {
    let snapshot = s.clone();
    Arc::new(move || {
        snapshot
            .validate()
            .map_err(|e| std::io::Error::other(format!("{e:?}")))
    })
}
fn extract(
    s: &Arc<Snapshot>,
    path: &Path,
    out: &Path,
    ids: Option<Vec<usize>>,
    pw: Option<&str>,
) -> ArchiveJob {
    ArchiveJob::Extract {
        source: path.into(),
        guard: guard(s),
        destination: out.into(),
        selected: ids.map(|v| Arc::new(HashSet::from_iter(v))),
        password: pw.map(str::to_owned),
    }
}
fn check(s: &Arc<Snapshot>, path: &Path, pw: Option<&str>) {
    let result = ok(ArchiveJob::Test {
        source: path.into(),
        guard: guard(s),
        password: pw.map(str::to_owned),
    });
    assert_eq!(result.progress.succeeded(), s.details.len());
}

#[test]
fn seven_solid_unicode_empty_directories_selection_and_preview() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let tree = root.join("目录");
    fs::create_dir_all(tree.join("sub/empty")).unwrap();
    fs::write(tree.join("zero"), []).unwrap();
    fs::write(tree.join("sub/雪.txt"), b"hello").unwrap();
    fs::write(tree.join("unselected.txt"), b"omit").unwrap();
    let path = root.join("out.7z");
    ok(pack(&tree, &path, 1, true, None, None, false));
    let other = root.join("out.bin");
    fs::rename(&path, &other).unwrap();
    let s = Arc::new(Snapshot::open(&other, || false).unwrap());
    assert_eq!(s.format, Format::SevenZip);
    assert_eq!(s.details.len(), 6);
    check(&s, &other, None);
    let i = s.nodes.iter().position(|n| n.name == "sub").unwrap();
    let ord = s
        .details
        .iter()
        .position(|d| d.name.ends_with("雪.txt"))
        .unwrap();
    assert_eq!(s.preview(ord, None, || false).unwrap(), b"hello");
    let dir = root.join("extracted");
    let selected = ok(extract(&s, &other, &dir, Some(vec![i]), None));
    assert_eq!(
        (selected.progress.bytes, selected.progress.size),
        (5, Some(5))
    );
    assert!(dir.join("目录/sub/empty").is_dir());
    assert_eq!(fs::read(dir.join("目录/sub/雪.txt")).unwrap(), b"hello");
    assert!(!dir.join("目录/unselected.txt").exists());
    assert!(!dir.join("目录/zero").exists());
    assert!(matches!(
        s.preview(ord, None, || true),
        Err(ProbeError::Cancelled)
    ));
    let replacement = extract(&s, &other, &root.join("invalidated"), None, None);
    fs::rename(&other, &path).unwrap();
    fs::copy(&path, &other).unwrap();
    assert_eq!(
        run(replacement, ConflictResolution::Replace).state,
        TaskState::Failed
    );
    assert!(!root.join("invalidated").exists());
}

#[test]
fn seven_multipart_unknown_volume_and_conflict_policies() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let source = root.join("input.bin");
    let data = vec![71u8; 160_000];
    fs::write(&source, &data).unwrap();
    let out = root.join("test.7z");
    ok(pack(&source, &out, 0, false, Some(65536), None, false));
    let path = root.join("test.7z.001");
    let s = Arc::new(Snapshot::open(&path, || false).unwrap());
    assert_eq!(s.volumes, 3);
    check(&s, &path, None);
    let test = || extract(&s, &path, root, None, None);
    fs::write(&source, b"competitor").unwrap();
    let skipped = run(test(), ConflictResolution::Skip);
    assert_eq!(skipped.progress.skipped, 1);
    assert_eq!(
        run(test(), ConflictResolution::Cancel).state,
        TaskState::Cancelled
    );
    assert_eq!(
        run(test(), ConflictResolution::KeepBoth).state,
        TaskState::Completed
    );
    assert_eq!(fs::read(root.join("input (2).bin")).unwrap(), data);
    assert_eq!(fs::read(&source).unwrap(), b"competitor");
    let r = run(test(), ConflictResolution::Replace);
    assert_eq!(r.state, TaskState::Completed, "{:?}", r.errors);
    assert_eq!(fs::read(&source).unwrap(), data);
    let missing = root.join("test.7z.002");
    fs::remove_file(&missing).unwrap();
    assert!(s.validate().is_err());
    assert!(
        matches!(Snapshot::open(&path,||false), Err(ProbeError::MissingVolume(p)) if p==missing)
    );
    assert!(
        fs::read_dir(root)
            .unwrap()
            .flatten()
            .all(|p| !p.file_name().to_string_lossy().starts_with(".anova-"))
    );
}

#[test]
fn seven_encrypted_data_and_headers() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let secret = format!("雪{}", tempdir().unwrap().path().display());
    let source = root.join("message.txt");
    fs::write(&source, b"first message").unwrap();
    for headers in [true, false] {
        let path = root.join(format!("secure-{headers}.7z"));
        ok(pack(
            &source,
            &path,
            2,
            headers,
            None,
            Some(&secret),
            headers,
        ));
        assert!(matches!(
            Snapshot::open(&path, || false),
            Err(ProbeError::PasswordRequired)
        ));
        let attempt = Snapshot::open_secure(&path, Some(&secret[3..]), || false, |_, _| {});
        assert!(
            matches!(attempt, Err(ProbeError::WrongPassword)),
            "{:?}",
            attempt.err()
        );
        let s = Arc::new(Snapshot::open_secure(&path, Some(&secret), || false, |_, _| {}).unwrap());
        assert!(s.details[0].encrypted);
        check(&s, &path, Some(&secret));
        let dir = root.join(format!("dest-{headers}"));
        ok(extract(&s, &path, &dir, None, Some(&secret)));
        assert_eq!(fs::read(dir.join("message.txt")).unwrap(), b"first message");
    }
}

#[test]
fn seven_corrupt_stream_and_invalid_layout_never_publish() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let output = root.join("fresh");
    let sentinel = root.join("outside");
    fs::write(&sentinel, b"safe").unwrap();
    for names in [
        vec!["../outside"],
        vec!["bad:stream"],
        vec!["test."],
        vec!["NUL"],
        vec!["C:/outside"],
        vec!["a/b", "A/b"],
        vec!["duplicate", "duplicate"],
        vec!["abc", "abc/child"],
        vec!["normal"],
    ] {
        let path = root.join("unsafe.7z");
        let mut writer = sevenz_rust2::ArchiveWriter::create(&path).unwrap();
        for name in &names {
            writer
                .push_archive_entry(
                    sevenz_rust2::ArchiveEntry::new_file(name),
                    Some(&b"payload"[..]),
                )
                .unwrap();
        }
        drop(writer.finish().unwrap());
        if names == ["normal"] {
            let mut bytes = fs::read(&path).unwrap();
            bytes[33] ^= 23;
            fs::write(&path, bytes).unwrap();
        }
        if let Ok(s) = Snapshot::open(&path, || false) {
            let r = run(
                extract(&Arc::new(s), &path, &output, None, None),
                ConflictResolution::Replace,
            );
            assert_eq!(r.state, TaskState::Failed, "{names:?} {:?}", r.errors);
            assert!(r.effects.is_empty());
        }
        assert!(!output.exists());
        assert_eq!(fs::read(&sentinel).unwrap(), b"safe");
    }
}

#[test]
fn zip_test_selected_preview_and_extraction() {
    let tmp = tempdir().unwrap();
    let path = tmp.path().join("data.zip");
    fs::write(
        &path,
        include_bytes!("../../../docs/validation/m8/tree.zip"),
    )
    .unwrap();
    let s = Arc::new(Snapshot::open(&path, || false).unwrap());
    check(&s, &path, None);
    let (i, n) = s
        .nodes
        .iter()
        .enumerate()
        .find(|(_, n)| !n.directory)
        .unwrap();
    let ordinal = n.ordinal.unwrap();
    let preview = s.preview(ordinal, None, || false).unwrap();
    let dest = tmp.path().join("dest");
    let result = ok(extract(&s, &path, &dest, Some(vec![i]), None));
    assert_eq!(result.progress.items, 1);
    assert_eq!(
        fs::read(dest.join(&s.details[ordinal].name)).unwrap(),
        preview
    );
}

#[test]
#[ignore = "Run using docs/validation/m9.8/fixtures.py with a local libarchive reference tree"]
fn reference_formats() {
    let root = PathBuf::from(std::env::var_os("ANOVA_ARCHIVE_MATRIX").unwrap());
    let manifest = fs::read_to_string(root.join("matrix.tsv")).unwrap();
    let secret = std::env::var("ANOVA_ARCHIVE_SECRET").unwrap();
    use sha2::{Digest, Sha256};
    for row in manifest.lines() {
        let fields: Vec<_> = row.split('\t').collect();
        let path = root.join(fields[0]);
        let pw = (fields[1] == "encrypted").then_some(secret.as_str());
        println!("checking {}", fields[0]);
        if pw.is_some() {
            assert!(matches!(
                Snapshot::open(&path, || false),
                Err(ProbeError::PasswordRequired)
            ));
            let wrong = Snapshot::open_secure(&path, Some(&secret[1..]), || false, |_, _| {});
            assert!(
                matches!(wrong, Err(ProbeError::WrongPassword)),
                "Unexpected password response {:?}",
                wrong.err()
            );
        }
        let start = std::time::Instant::now();
        let s = Arc::new(Snapshot::open_secure(&path, pw, || false, |_, _| {}).unwrap());
        let open = start.elapsed();
        check(&s, &path, pw);
        let out = tempdir().unwrap();
        let result = ok(extract(&s, &path, out.path(), None, pw));
        let (node, member) = s
            .nodes
            .iter()
            .enumerate()
            .find(|(_, n)| !n.directory)
            .unwrap();
        let selected = tempdir().unwrap();
        let partial = ok(extract(&s, &path, selected.path(), Some(vec![node]), pw));
        let file = &s.details[member.ordinal.unwrap()];
        assert_eq!(partial.progress.bytes, file.expanded);
        assert_eq!(partial.progress.size, Some(file.expanded));
        assert_eq!(partial.progress.items, 1);
        assert_eq!(
            fs::read(selected.path().join(&file.name)).unwrap(),
            fs::read(out.path().join(&file.name)).unwrap()
        );
        let mut hash = Sha256::new();
        for (i, m) in s
            .details
            .iter()
            .enumerate()
            .filter(|(_, d)| !d.name.ends_with('/'))
        {
            let bytes = fs::read(out.path().join(&m.name)).unwrap();
            assert_eq!(bytes, s.preview(i, pw, || false).unwrap());
            hash.update(bytes);
        }
        assert_eq!(format!("{:x}", hash.finalize()), fields[2]);
        if s.volumes > 1 {
            let other_vol = match fields[0] {
                "legacy.rar" => root.join("legacy.r00"),
                _ => root.join(fields[0].replace("1.rar", "2.rar")),
            };
            let moved = other_vol.with_extension("hidden");
            fs::rename(&other_vol, &moved).unwrap();
            assert!(
                matches!(Snapshot::open(&path,||false),Err(ProbeError::MissingVolume(p)) if p==other_vol)
            );
            fs::rename(moved, other_vol).unwrap();
        }
        println!(
            "{} {:?} parts={} entries={} bytes={} open_us={} extract_us={}",
            fields[0],
            s.format,
            s.volumes,
            s.details.len(),
            result.progress.bytes,
            open.as_micros(),
            result.progress.elapsed.as_micros()
        );
    }
    let temp = tempdir().unwrap();
    let source = temp.path().join("files");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("雪.txt"), b"Unicode").unwrap();
    fs::write(source.join("binary"), vec![78; 4000]).unwrap();
    for solid in [true, false] {
        ok(pack(
            &source,
            &root.join(format!("roundtrip-{solid}.7z")),
            2,
            solid,
            None,
            None,
            false,
        ));
    }
}

#[test]
#[ignore = "Needs 13 GiB free on the temporary volume and ANOVA_7Z_REFERENCE"]
fn seven_four_gib_plus_one() {
    use std::io::{Read, Seek, SeekFrom, Write};
    let dir = tempdir().unwrap();
    let input = dir.path().join("large.bin");
    let output = dir.path().join("large.7z");
    let size = (4u64 << 30) + 1;
    let mut file = fs::File::create_new(&input).unwrap();
    file.seek(SeekFrom::Start(size - 1)).unwrap();
    file.write_all(b"!").unwrap();
    drop(file);
    let created = ok(pack(&input, &output, 0, false, None, None, false));
    assert_eq!(created.progress.bytes, size);
    assert!(
        std::process::Command::new(std::env::var_os("ANOVA_7Z_REFERENCE").unwrap())
            .arg("t")
            .arg(&output)
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap()
            .success()
    );
    let snapshot = Arc::new(Snapshot::open(&output, || false).unwrap());
    assert_eq!(snapshot.details[0].expanded, size);
    let dest = dir.path().join("back");
    let extracted = ok(extract(&snapshot, &output, &dest, None, None));
    assert_eq!(extracted.progress.bytes, size);
    let mut read = fs::File::open(dest.join("large.bin")).unwrap();
    assert_eq!(read.metadata().unwrap().len(), size);
    let mut buf = vec![0; 1 << 20];
    for _ in 0..4096 {
        read.read_exact(&mut buf).unwrap();
        assert!(buf.iter().all(|&x| x == 0));
    }
    read.read_exact(&mut buf[..1]).unwrap();
    assert_eq!(buf[0], b'!');
    println!(
        "Store bytes={size} independent_test=PASS create_ms={} extract_ms={}",
        created.progress.elapsed.as_millis(),
        extracted.progress.elapsed.as_millis()
    );
}

#[test]
fn publication_stops_if_guard_or_conflict_target_changes() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let input = root.join("same.txt");
    fs::write(&input, "original").unwrap();
    let path = root.join("sample.7z");
    ok(pack(&input, &path, 1, false, None, None, false));
    let snapshot = Arc::new(Snapshot::open(&path, || false).unwrap());
    let dest = root.join("new");
    let mut job = extract(&snapshot, &path, &dest, None, None);
    let calls = Arc::new(AtomicUsize::new(0));
    let n = calls.clone();
    if let ArchiveJob::Extract { guard, .. } = &mut job {
        *guard = Arc::new(move || {
            if n.fetch_add(1, Ordering::Relaxed) == 0 {
                Ok(())
            } else {
                Err(std::io::Error::other("Interrupted publication"))
            }
        });
    }
    let result = run(job, ConflictResolution::Replace);
    assert_eq!(result.state, TaskState::Failed);
    assert_eq!(calls.load(Ordering::Relaxed), 2);
    assert!(!dest.exists());
    let (mut lane, rx) = Operations::spawn().unwrap();
    let job = extract(&snapshot, &path, root, None, None);
    lane.submit(FileOperation::Archive(Box::new(job))).unwrap();
    let old = root.join("prior.txt");
    loop {
        match rx.recv_blocking().unwrap().1 {
            Message::Progress(_) => {}
            Message::Conflict(c) => {
                fs::rename(&input, &old).unwrap();
                fs::write(&input, "competitor").unwrap();
                c.reply
                    .send_blocking(ConflictPolicy {
                        resolution: ConflictResolution::Replace,
                        all: false,
                    })
                    .unwrap();
            }
            Message::Finished(r) => {
                assert_eq!(r.state, TaskState::Failed);
                break;
            }
        }
    }
    assert_eq!(fs::read(input).unwrap(), b"competitor");
    assert_eq!(fs::read(old).unwrap(), b"original");
    assert!(
        fs::read_dir(root)
            .unwrap()
            .flatten()
            .all(|p| !p.file_name().to_string_lossy().starts_with(".anova-"))
    );
}

#[test]
fn cancelled_creation_and_refusal_to_write_inside_source() {
    let dir = tempdir().unwrap();
    let folder = dir.path().join("source");
    fs::create_dir(&folder).unwrap();
    let input = folder.join("item");
    fs::write(&input, b"old").unwrap();
    let nested = folder.join("self.7z");
    let invalid = pack(&folder, &nested, 1, false, None, None, false);
    assert_eq!(
        run(invalid, ConflictResolution::Replace).state,
        TaskState::Failed
    );
    assert!(!nested.exists());

    // Force an active task into a conflict after verification. Cancellation
    // must remove its stage without replacing the prior destination.
    let output = dir.path().join("exists.7z");
    fs::write(&output, b"keep me").unwrap();
    let (mut lane, rx) = Operations::spawn().unwrap();
    let job = pack(&folder, &output, 1, true, None, None, false);
    let (_, cancel) = lane.submit(FileOperation::Archive(Box::new(job))).unwrap();
    let mut prompted = false;
    loop {
        match rx.recv_blocking().unwrap().1 {
            Message::Progress(_) => {}
            Message::Conflict(c) => {
                prompted = true;
                cancel.request();
                drop(c);
            }
            Message::Finished(r) => {
                assert_eq!(r.state, TaskState::Cancelled);
                break;
            }
        }
    }
    assert!(prompted);
    assert_eq!(fs::read(&output).unwrap(), b"keep me");
    assert_eq!(fs::read(&input).unwrap(), b"old");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
}

#[test]
fn huge_catalog_is_refused_before_destination_creation() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("catalog.7z");
    let mut writer = sevenz_rust2::ArchiveWriter::create(&path).unwrap();
    for i in 0..4097 {
        writer
            .push_archive_entry::<&fs::File>(
                sevenz_rust2::ArchiveEntry::new_file(&format!("entry-{i}")),
                None,
            )
            .unwrap();
    }
    drop(writer.finish().unwrap());
    let snapshot = Arc::new(Snapshot::open(&path, || false).unwrap());
    assert_eq!(snapshot.details.len(), 4097);
    let out = dir.path().join("out");
    let r = run(
        extract(&snapshot, &path, &out, None, None),
        ConflictResolution::Replace,
    );
    assert_eq!(r.state, TaskState::Failed);
    assert!(!out.exists());
    assert!(r.effects.is_empty());
}

#[test]
fn empty_archive_and_invalid_external_encoder() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("empty.7z");
    drop(
        sevenz_rust2::ArchiveWriter::create(&path)
            .unwrap()
            .finish()
            .unwrap(),
    );
    let snapshot = Arc::new(Snapshot::open(&path, || false).unwrap());
    assert!(snapshot.details.is_empty());
    check(&snapshot, &path, None);
    let out = dir.path().join("external.rar");
    let mut job = pack(&path, &out, 1, false, None, None, false);
    if let ArchiveJob::Create { options, .. } = &mut job {
        options.rar_backend = Some("rar.exe".into());
    }
    assert_eq!(
        run(job, ConflictResolution::Cancel).state,
        TaskState::Failed
    );
    assert!(!out.exists());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn read_only_conflict_preserves_existing_payload() {
    let temp = tempdir().unwrap();
    let input = temp.path().join("keep.txt");
    let path = temp.path().join("data.7z");
    fs::write(&input, b"candidate").unwrap();
    ok(pack(&input, &path, 0, false, None, None, false));
    let source = Arc::new(Snapshot::open(&path, || false).unwrap());
    fs::write(&input, b"original").unwrap();
    let original = fs::metadata(&input).unwrap().permissions();
    let mut protected = original.clone();
    protected.set_readonly(true);
    fs::set_permissions(&input, protected).unwrap();
    let r = run(
        extract(&source, &path, temp.path(), None, None),
        ConflictResolution::Replace,
    );
    fs::set_permissions(&input, original).unwrap();
    assert_eq!(r.state, TaskState::Failed, "{:?}", r.errors);
    assert_eq!(
        r.errors[0].source.kind(),
        std::io::ErrorKind::PermissionDenied
    );
    assert!(r.effects.is_empty());
    assert_eq!(fs::read(&input).unwrap(), b"original");
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 2);
}

#[test]
#[ignore = "Set ANOVA_DISPOSABLE_VOLUME to an isolated NTFS test volume with 20-90 MiB free"]
fn seven_disk_full_preserves_source_and_sentinel() -> std::io::Result<()> {
    use std::io::Write;
    let volume = PathBuf::from(std::env::var_os("ANOVA_DISPOSABLE_VOLUME").unwrap());
    assert!(volume.is_absolute());
    let external = tempdir()?;
    assert_ne!(
        volume.components().next(),
        external.path().components().next()
    );
    let sentinel = external.path().join("sentinel.txt");
    fs::write(&sentinel, b"unchanged")?;
    let source = external.path().join("large.bin");
    let mut f = fs::File::create_new(&source)?;
    let data = vec![0x58; 1 << 20];
    for _ in 0..96 {
        f.write_all(&data)?;
    }
    drop(f);
    let path = external.path().join("test.7z");
    ok(pack(&source, &path, 0, false, None, None, false));
    let catalog = Arc::new(Snapshot::open(&path, || false).unwrap());
    for unpack in [false, true] {
        let work = tempfile::tempdir_in(&volume)?;
        let job = if unpack {
            extract(&catalog, &path, &work.path().join("output"), None, None)
        } else {
            pack(
                &source,
                &work.path().join("data.7z"),
                0,
                false,
                None,
                None,
                false,
            )
        };
        let r = run(job, ConflictResolution::Cancel);
        assert_eq!(r.state, TaskState::Failed, "{:?}", r.errors);
        assert_eq!(r.errors.len(), 1, "{:?}", r.errors);
        assert_eq!(
            r.errors[0].source.raw_os_error(),
            Some(112),
            "{:?}",
            r.errors
        );
        assert!(r.effects.is_empty());
        assert_eq!(fs::read_dir(work.path())?.count(), 0);
        assert_eq!(fs::read(&sentinel)?, b"unchanged");
        catalog.validate().unwrap();
        check(&catalog, &path, None);
        let mut input = fs::File::open(&source)?;
        let mut block = vec![0; data.len()];
        for _ in 0..96 {
            std::io::Read::read_exact(&mut input, &mut block)?;
            assert_eq!(block, data);
        }
        work.close()?;
        println!("extract={unpack} ERROR_DISK_FULL, source, sentinel and cleanup PASS");
    }
    Ok(())
}
