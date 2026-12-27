#![cfg(windows)]
use anova_core::{ConflictResolution::*, FileOperation::*, *};
use anova_fs::{Message, Operations, TaskEvent};
use std::{
    fs,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    time::{Duration, Instant},
};
use tempfile::tempdir;
fn selected(paths: &[&Path]) -> SelectionSnapshot {
    let mut state = SelectionState::default();
    for p in paths {
        state.select(
            Arc::new(FileEntry {
                identity: None,
                id: EntryId(p.to_path_buf()),
                name: p.file_name().unwrap_or_default().into(),
                kind: EntryKind::File,
                size: None,
                modified: None,
                hidden: false,
            }),
            true,
        )
    }
    let snapshot = state.snapshot();
    state.clear();
    snapshot
}
fn paste(paths: &[&Path], dest: &Path, cut: bool) -> FileOperation {
    Paste(
        ClipboardState {
            paths: Arc::new(selected(paths).paths()),
            mode: if cut {
                ClipboardMode::Cut
            } else {
                ClipboardMode::Copy
            },
        },
        dest.into(),
    )
}
fn run(op: FileOperation, choice: ConflictResolution) -> TaskResult {
    let (mut w, out) = Operations::spawn().unwrap();
    let (id, _) = w.submit(op).unwrap();
    let mut conflicts = 0;
    loop {
        let TaskEvent(actual, event) = out.recv_blocking().unwrap();
        assert_eq!(id, actual);
        match event {
            Message::Progress(_) => {}
            Message::Conflict(c) => {
                conflicts += 1;
                assert_eq!(conflicts, 1);
                c.reply
                    .send_blocking(ConflictPolicy {
                        resolution: choice,
                        all: true,
                    })
                    .unwrap()
            }
            Message::Finished(r) => return r,
        }
    }
}
fn ok(op: FileOperation) {
    let r = run(op, Cancel);
    assert_eq!(r.state, TaskState::Completed, "{:?}", r.errors)
}
fn fail(op: FileOperation) {
    let r = run(op, Cancel);
    assert_eq!(r.state, TaskState::Failed, "{:?}", r.errors)
}
#[test]
fn create_and_rename() {
    let root = tempdir().unwrap();
    let p = root.path();
    let create = |name: &str, directory| Create {
        parent: p.into(),
        name: name.into(),
        directory,
    };
    for bad in [
        "",
        "..",
        "CON.txt",
        "com¹",
        "nul ",
        "aux.",
        "bad?",
        "x:y",
        "child/file",
        r"..\escape",
        "foo.",
    ] {
        fail(create(bad, false))
    }
    ok(create("空", true));
    ok(create("ä.txt", false));
    fail(create("ä.txt", false));
    ok(Rename(p.join("ä.txt"), "test".into()));
    ok(Rename(p.join("test"), "TEST".into()));
    assert!(
        fs::read_dir(p)
            .unwrap()
            .flatten()
            .any(|e| e.file_name() == "TEST")
    );
    fail(Rename(p.join("TEST"), "空".into()));
    let long = p.join("a".repeat(170)).join("b".repeat(130));
    fs::create_dir_all(&long).unwrap();
    ok(Create {
        parent: long.clone(),
        name: "😀".into(),
        directory: false,
    });
    ok(paste(&[&long.join("😀")], p, false));
}
#[test]
fn named_streams_block_copy_and_merge_but_follow_native_rename() -> std::io::Result<()> {
    let root = tempdir()?;
    let p = root.path();
    let dst = p.join("destination");
    fs::create_dir(&dst)?;
    let src = p.join("file");
    fs::write(&src, b"regular")?;
    fs::write(p.join("file:notes"), b"keep me")?;
    fs::write(p.join("file:empty"), b"")?;
    let refusal = |path: &Path, cut| {
        let r = run(paste(&[path], &dst, cut), Replace);
        assert_eq!(r.state, TaskState::Failed, "{:?}", r.errors);
        assert!(r.effects.is_empty());
        assert!(
            r.errors[0]
                .source
                .to_string()
                .contains("named data streams")
        );
        assert!(path.exists());
    };
    refusal(&src, false);
    assert!(!dst.join("file").exists());
    fs::write(dst.join("file"), "existing")?;
    refusal(&src, true);
    assert_eq!(fs::read(dst.join("file"))?, b"existing");
    assert_eq!(fs::read(p.join("file:notes"))?, b"keep me");
    let tree = p.join("tree");
    fs::create_dir(&tree)?;
    fs::write(tree.join("plain"), "plain")?;
    fs::create_dir(tree.join("sub"))?;
    fs::write(tree.join("sub:notes"), "directory stream")?;
    refusal(&tree, false);
    assert!(!dst.join("tree").exists());
    fs::create_dir(dst.join("tree"))?;
    refusal(&tree, true);
    assert_eq!(fs::read_dir(dst.join("tree"))?.count(), 0);
    assert_eq!(fs::read(tree.join("sub:notes"))?, b"directory stream");
    // Native same-volume moves keep both regular and directory streams.
    let free = p.join("free");
    fs::create_dir(&free)?;
    ok(paste(&[&src, &tree], &free, true));
    assert_eq!(fs::read(free.join("file:notes"))?, b"keep me");
    assert!(fs::read(free.join("file:empty"))?.is_empty());
    assert_eq!(fs::read(free.join("tree/sub:notes"))?, b"directory stream");
    root.close()
}

#[test]
#[ignore = "requires ANOVA_SECOND_VOLUME on another drive"]
fn named_streams_cross_volume() -> std::io::Result<()> {
    let root = tempdir()?;
    let dest = tempfile::tempdir_in(std::env::var_os("ANOVA_SECOND_VOLUME").unwrap())?;
    assert_ne!(
        root.path().components().next(),
        dest.path().components().next()
    );
    for directory in [false, true] {
        let name = if directory { "folder" } else { "file" };
        let src = root.path().join(name);
        if directory {
            fs::create_dir(&src)?;
        } else {
            fs::write(&src, "main")?;
        }
        let stream = root.path().join(format!("{name}:notes"));
        fs::write(&stream, "preserve")?;
        let r = run(paste(&[&src], dest.path(), true), Cancel);
        assert_eq!(r.state, TaskState::Failed, "{:?}", r.errors);
        assert!(
            r.errors[0]
                .source
                .to_string()
                .contains("named data streams")
        );
        assert!(r.effects.is_empty());
        assert_eq!(fs::read(&stream)?, b"preserve");
        assert_eq!(fs::read_dir(dest.path())?.count(), 0);
    }
    dest.close()?;
    root.close()
}

#[test]
fn tree_and_move() {
    let root = tempdir().unwrap();
    let p = root.path();
    let a = p.join("目录");
    let b = p.join("dest");
    fs::create_dir_all(a.join("empty")).unwrap();
    fs::create_dir(&b).unwrap();
    let data = vec![99; 3_000_001];
    fs::write(a.join("abc"), &data).unwrap();
    fs::write(p.join("zero"), []).unwrap();
    fail(paste(&[&a], &a.join("empty"), false));
    fail(paste(&[&a], &a, true));
    ok(paste(&[&a, &p.join("zero")], &b, false));
    assert_eq!(fs::read(b.join("目录/abc")).unwrap(), data);
    assert!(b.join("目录/empty").is_dir());
    let dest = p.join("move");
    fs::create_dir(&dest).unwrap();
    ok(paste(&[&a], &dest, true));
    assert!(!a.exists());
    assert!(dest.join("目录/abc").exists());
    ok(Delete(selected(&[&dest]), DeleteMode::PermanentConfirmed));
    assert!(!dest.exists());
    assert!(b.exists())
}
#[test]
fn clipboard_partial_and_collisions() {
    let root = tempdir().unwrap();
    let p = root.path();
    let dest = p.join("dest");
    fs::create_dir(&dest).unwrap();
    let a = p.join("a.txt");
    let b = p.join("b");
    fs::write(&a, b"new").unwrap();
    fs::write(&b, []).unwrap();
    let copy = || paste(&[&a, &b], &dest, false);
    ok(copy());
    fs::write(dest.join("a.txt"), b"old").unwrap();
    assert_eq!(run(copy(), Skip).progress.skipped, 2);
    assert_eq!(run(copy(), Cancel).state, TaskState::Cancelled);
    assert_eq!(fs::read(dest.join("a.txt")).unwrap(), b"old");
    assert_eq!(run(copy(), Replace).state, TaskState::Completed);
    assert_eq!(fs::read(dest.join("a.txt")).unwrap(), b"new");
    assert_eq!(
        run(paste(&[&a], p, false), KeepBoth).state,
        TaskState::Completed
    );
    assert!(p.join("a (2).txt").exists());
    let board = run(Clipboard(selected(&[&b, &a]), ClipboardMode::Cut), Cancel)
        .clipboard
        .unwrap();
    fs::remove_file(&b).unwrap();
    let r = run(Paste(board, dest), Replace);
    assert_eq!(r.state, TaskState::Partial);
    assert_eq!(r.clipboard.unwrap().paths.iter().collect::<Vec<_>>(), [&b]);
    assert!(!a.exists())
}
#[test]
fn external_change_and_close() {
    let root = tempdir().unwrap();
    let p = root.path();
    let a = p.join("item");
    fs::write(&a, []).unwrap();
    let dest = p.join("dest");
    fs::create_dir(&dest).unwrap();
    let other = dest.join("item");
    fs::write(&other, []).unwrap();
    for close in [false, true] {
        let (mut w, out) = Operations::spawn().unwrap();
        let op = || paste(&[&a], &dest, false);
        w.submit(op()).unwrap();
        let c = loop {
            if let Message::Conflict(c) = out.recv_blocking().unwrap().1 {
                break c;
            }
        };
        if close {
            for _ in 0..8 {
                w.submit(op()).unwrap();
            }
            assert_eq!(
                w.submit(op()).err().unwrap().kind(),
                std::io::ErrorKind::WouldBlock
            );
            drop(w);
            let mut done = 0;
            while let Ok(TaskEvent(_, message)) = out.recv_blocking() {
                if let Message::Finished(r) = message {
                    assert_eq!(r.state, TaskState::Cancelled);
                    done += 1
                }
            }
            assert_eq!(done, 9)
        } else {
            fs::write(&other, b"external").unwrap();
            c.reply
                .send_blocking(ConflictPolicy {
                    resolution: Replace,
                    all: false,
                })
                .unwrap();
            loop {
                if let Message::Finished(r) = out.recv_blocking().unwrap().1 {
                    assert_eq!(r.state, TaskState::Failed);
                    break;
                }
            }
            assert_eq!(fs::read(&other).unwrap(), b"external")
        }
    }
}
#[test]
fn replacing_the_container_during_conflict_does_not_retarget_later_copies() -> std::io::Result<()> {
    let root = tempdir()?;
    let original = root.path().join("destination");
    let old = root.path().join("old");
    let a = root.path().join("a");
    let b = root.path().join("b");
    fs::write(&a, "first")?;
    fs::write(&b, "second")?;
    fs::create_dir(&original)?;
    fs::write(original.join("a"), "existing")?;
    let (mut lane, events) = Operations::spawn()?;
    lane.submit(paste(&[&a, &b], &original, false))?;
    let result = loop {
        match events.recv_blocking().unwrap().1 {
            Message::Progress(_) => {}
            Message::Conflict(c) => {
                fs::rename(&original, &old)?;
                fs::create_dir(&original)?;
                fs::write(original.join("sentinel"), "untouched")?;
                c.reply
                    .send_blocking(ConflictPolicy {
                        resolution: Replace,
                        all: true,
                    })
                    .unwrap();
            }
            Message::Finished(r) => break r,
        }
    };
    assert_eq!(result.state, TaskState::Failed);
    assert_eq!(result.progress.failed, 2);
    assert!(result.effects.is_empty());
    assert_eq!(fs::read(old.join("a"))?, b"existing");
    assert_eq!(fs::read(original.join("sentinel"))?, b"untouched");
    assert_eq!(fs::read_dir(original)?.count(), 1);
    Ok(())
}

#[test]
fn restoring_old_length_and_write_time_cannot_mask_an_external_edit() -> std::io::Result<()> {
    let root = tempdir()?;
    let file = root.path().join("item");
    let folder = root.path().join("out");
    let target = folder.join("item");
    fs::write(&file, "source")?;
    fs::create_dir(&folder)?;
    fs::write(&target, "before")?;
    let original = fs::metadata(&target)?.modified()?;
    let (mut lane, events) = Operations::spawn()?;
    lane.submit(paste(&[&file], &folder, false))?;
    let result = loop {
        match events.recv_blocking().unwrap().1 {
            Message::Progress(_) => {}
            Message::Conflict(c) => {
                std::thread::sleep(Duration::from_millis(20));
                fs::write(&target, "edited")?;
                fs::File::options()
                    .write(true)
                    .open(&target)?
                    .set_modified(original)?;
                assert_eq!(fs::metadata(&target)?.modified()?, original);
                c.reply
                    .send_blocking(ConflictPolicy {
                        resolution: Replace,
                        all: false,
                    })
                    .unwrap();
            }
            Message::Finished(r) => break r,
        }
    };
    assert_eq!(result.state, TaskState::Failed);
    assert!(result.effects.is_empty());
    assert_eq!(fs::read(target)?, b"edited");
    assert_eq!(fs::read(file)?, b"source");
    Ok(())
}

#[test]
fn locked_and_readonly() {
    let root = tempdir().unwrap();
    let a = root.path().join("file");
    fs::write(&a, []).unwrap();
    let lock = fs::File::options()
        .read(true)
        .share_mode(0)
        .open(&a)
        .unwrap();
    fail(Rename(a.clone(), "renamed".into()));
    drop(lock);
    let original = fs::metadata(&a).unwrap().permissions();
    let mut perms = original.clone();
    perms.set_readonly(true);
    fs::set_permissions(&a, perms).unwrap();
    fail(Delete(selected(&[&a]), DeleteMode::PermanentConfirmed));
    fs::set_permissions(&a, original).unwrap()
}
#[test]
fn deny_create() {
    let root = tempdir().unwrap();
    let p = root.path();
    let output = Command::new("whoami")
        .args(["/user", "/fo", "csv", "/nh"])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    let sid = text.trim().rsplit('"').nth(1).unwrap();
    let acl = |args: [&str; 2]| {
        assert!(
            Command::new("icacls")
                .arg(p)
                .args(args)
                .output()
                .unwrap()
                .status
                .success()
        )
    };
    acl(["/deny", &format!("*{sid}:(WD)")]);
    let r = run(
        Create {
            parent: p.into(),
            name: "denied".into(),
            directory: false,
        },
        Cancel,
    );
    acl(["/remove:d", &format!("*{sid}")]);
    assert_eq!(
        r.errors[0].source.kind(),
        std::io::ErrorKind::PermissionDenied
    )
}
fn links(symbolic: bool) {
    let root = tempdir().unwrap();
    let p = root.path();
    let tree = p.join("tree");
    fs::create_dir(&tree).unwrap();
    let link = tree.join("link");
    let target = p.join("target");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("safe"), []).unwrap();
    if symbolic {
        std::os::windows::fs::symlink_dir(&target, &link).unwrap()
    } else {
        assert!(
            Command::new("cmd")
                .args(["/d", "/c", "mklink", "/J"])
                .arg(&link)
                .arg(&target)
                .status()
                .unwrap()
                .success()
        )
    }
    fail(paste(&[&tree], &target, false));
    fail(Delete(selected(&[&tree]), DeleteMode::PermanentConfirmed));
    assert!(target.join("safe").exists())
}
#[test]
fn junction() {
    links(false)
}
#[test]
#[ignore = "requires symlink permission"]
fn symbolic() {
    links(true)
}
#[test]
#[ignore = "requires Shell and fixed local temp volume"]
fn recycle() {
    let root = tempdir().unwrap();
    let a = root.path().join("anova-recycle-test.txt");
    fs::write(&a, b"disposable").unwrap();
    ok(Delete(selected(&[&a]), DeleteMode::Recycle));
    assert!(!a.exists());
    let folder = root.path().join("anova-recycle-folder");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("disposable"), "fixture").unwrap();
    ok(Delete(selected(&[&folder]), DeleteMode::Recycle));
    assert!(!folder.exists());
}
#[test]
#[ignore = "requires ANOVA_SECOND_VOLUME on another drive"]
fn cross_volume() {
    let root = tempdir().unwrap();
    let path = PathBuf::from(std::env::var_os("ANOVA_SECOND_VOLUME").unwrap());
    let other = tempfile::tempdir_in(path).unwrap();
    assert_ne!(
        other.path().components().next(),
        root.path().components().next()
    );
    let a = root.path().join("tree");
    fs::create_dir(&a).unwrap();
    fs::write(a.join("data"), b"verified").unwrap();
    ok(paste(&[&a], other.path(), true));
    assert!(!a.exists());
    assert_eq!(
        fs::read(other.path().join("tree/data")).unwrap(),
        b"verified"
    )
}
#[test]
#[ignore = "large copy timing"]
fn cancel_large() {
    let root = tempdir().unwrap();
    let p = root.path();
    let a = p.join("large");
    let dest = p.join("dest");
    fs::create_dir(&dest).unwrap();
    fs::File::create(&a).unwrap().set_len(2 << 30).unwrap();
    let (mut w, out) = Operations::spawn().unwrap();
    let (_, token) = w.submit(paste(&[&a], &dest, false)).unwrap();
    let mut start = None;
    let mut events = 0;
    loop {
        match out.recv_blocking().unwrap().1 {
            Message::Progress(p) if p.bytes > 0 => {
                events += 1;
                if events == 2 {
                    token.pause();
                    assert_eq!(token.state(), TaskState::Paused);
                    std::thread::sleep(Duration::from_millis(120));
                    token.resume();
                    token.pause();
                    start = Some(Instant::now());
                    token.request();
                    eprintln!("cancel requested at {} bytes", p.bytes)
                }
            }
            Message::Finished(r) => {
                assert_eq!(r.state, TaskState::Cancelled);
                let elapsed = start.unwrap().elapsed();
                eprintln!("cancel latency {elapsed:?}, {events} byte updates");
                assert!(elapsed < Duration::from_secs(10));
                break;
            }
            _ => {}
        }
    }
    assert!(a.exists());
    assert_eq!(fs::read_dir(dest).unwrap().count(), 0)
}
#[test]
fn merge_retains_sources_on_late_collision() {
    let root = tempdir().unwrap();
    let src = root.path().join("folder");
    let out = root.path().join("out");
    let dest = out.join("folder");
    fs::create_dir(&src).unwrap();
    fs::create_dir_all(dest.join("z")).unwrap();
    fs::write(src.join("a"), b"copy").unwrap();
    fs::write(src.join("z"), b"conflict").unwrap();
    let result = run(paste(&[&src], &out, true), Replace);
    assert_eq!(result.errors.len(), 1);
    assert_eq!(fs::read(src.join("a")).unwrap(), b"copy");
    assert!(src.join("z").exists());
    assert!(dest.join("z").is_dir());
    assert!(result.clipboard.unwrap().paths.contains(&src));
    fs::remove_dir(dest.join("z")).unwrap();
    let result = run(paste(&[&src], &out, true), Replace);
    assert_eq!(result.state, TaskState::Completed, "{:?}", result.errors);
    assert!(!src.exists());
    assert_eq!(fs::read(dest.join("z")).unwrap(), b"conflict");
}

#[test]
fn closing_event_stream_stops_conflict_and_queued_writes() {
    let root = tempdir().unwrap();
    let p = root.path();
    let a = p.join("item");
    fs::write(&a, []).unwrap();
    let (mut worker, events) = Operations::spawn().unwrap();
    worker.submit(paste(&[&a], p, false)).unwrap();
    let conflict = loop {
        if let Message::Conflict(c) = events.recv_blocking().unwrap().1 {
            break c;
        }
    };
    let (_, cancel) = worker
        .submit(Create {
            parent: p.into(),
            name: "queued".into(),
            directory: false,
        })
        .unwrap();
    drop(events);
    let start = Instant::now();
    while !cancel.requested() && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(10))
    }
    assert!(cancel.requested());
    assert!(conflict.reply.is_closed());
    assert!(!p.join("queued").exists());
}

#[test]
#[ignore = "sample process working set at each printed checkpoint"]
fn queue_memory_and_navigation() {
    let root = tempdir().unwrap();
    let item = root.path().join("pending");
    fs::write(&item, []).unwrap();
    let (mut worker, events) = Operations::spawn().unwrap();
    let (first, _) = worker.submit(paste(&[&item], root.path(), false)).unwrap();
    let conflict = loop {
        if let Message::Conflict(c) = events.recv_blocking().unwrap().1 {
            break c;
        }
    };
    let mut state = SelectionState::default();
    for index in 0..1_000_000 {
        let name = format!("synthetic-{index}");
        state.select(
            Arc::new(FileEntry {
                identity: None,
                id: EntryId(root.path().join(&name)),
                name: name.into(),
                kind: EntryKind::File,
                size: None,
                modified: None,
                hidden: false,
            }),
            true,
        )
    }
    let job = || Clipboard(state.snapshot(), ClipboardMode::Copy);
    let checkpoint = |phase: &str| {
        eprintln!("queue checkpoint {phase}");
        std::thread::sleep(Duration::from_secs(1))
    };
    checkpoint("empty");
    let mut ids = vec![first];
    for _ in 0..8 {
        let (id, token) = worker.submit(job()).unwrap();
        token.request();
        ids.push(id)
    }
    checkpoint("full");
    for _ in 0..10_000 {
        assert_eq!(
            worker.submit(job()).err().unwrap().kind(),
            std::io::ErrorKind::WouldBlock
        )
    }
    checkpoint("rejected");
    let (mut browser, updates) = anova_fs::Worker::spawn().unwrap();
    let other = tempdir().unwrap();
    let mut request = RequestId::default();
    browser.submit(
        request.advance(),
        anova_fs::Work::Open(Location(other.path().into()), ViewOptions::default()),
    );
    loop {
        match updates.recv_blocking().unwrap().event {
            anova_fs::Event::Complete { view, .. } => {
                assert!(view.entries.is_empty());
                break;
            }
            anova_fs::Event::Failed(e) => panic!("{e}"),
            _ => {}
        }
    }
    conflict
        .reply
        .send_blocking(ConflictPolicy {
            resolution: KeepBoth,
            all: false,
        })
        .unwrap();
    for expected in ids {
        loop {
            if let TaskEvent(id, Message::Finished(result)) = events.recv_blocking().unwrap() {
                assert_eq!(id, expected);
                assert_eq!(
                    result.state,
                    if id == first {
                        TaskState::Completed
                    } else {
                        TaskState::Cancelled
                    }
                );
                break;
            }
        }
    }
    assert!(root.path().join("pending (2)").is_file());
    assert_eq!(fs::read_dir(other.path()).unwrap().count(), 0);
}

#[test]
fn transfer_owns_inputs_after_close_and_never_changes_clipboard() -> std::io::Result<()> {
    let d = tempdir()?;
    let source = d.path().join("source");
    fs::write(&source, b"original")?;
    let mut dest = d.path().join("first");
    fs::create_dir(&dest)?;
    let mut workspace = Workspace::new(PaneId(1));
    workspace.tabs.push(Tab {
        id: TabId(2),
        panes: vec![PaneId(2)],
        ratio: 0.5,
        side: 0,
    });
    let (mut worker, events) = Operations::spawn()?;
    let (id, _) = worker.submit(Transfer(
        selected(&[&source]),
        ClipboardMode::Copy,
        dest.clone(),
    ))?;
    let dest_file = dest.join("source");
    dest = d.path().join("second");
    fs::create_dir(&dest)?;
    workspace.close(TabId(1));
    loop {
        let TaskEvent(actual, event) = events.recv_blocking().unwrap();
        assert_eq!(actual, id);
        if let Message::Finished(result) = event {
            assert!(result.clipboard.is_none());
            assert!(result.affects(Some(&Location(dest_file.parent().unwrap().into()))));
            assert!(!result.affects(Some(&Location(dest.clone()))));
            break;
        }
    }
    assert_eq!(fs::read(&dest_file)?, b"original");
    assert!(!dest.join("source").exists());
    fs::write(dest.join("source"), b"existing")?;
    let result = run(
        Transfer(selected(&[&source]), ClipboardMode::Cut, dest.clone()),
        KeepBoth,
    );
    assert!(result.clipboard.is_none());
    assert!(result.affects(Some(&Location(d.path().into()))));
    assert!(result.affects(Some(&Location(dest.clone()))));
    assert!(!source.exists());
    assert_eq!(fs::read(dest.join("source"))?, b"existing");
    assert_eq!(fs::read_dir(dest)?.count(), 2);
    Ok(())
}

#[test]
fn conflict_is_bound_to_job_after_switch_and_close() -> std::io::Result<()> {
    let d = tempdir()?;
    let src = d.path().join("item");
    fs::write(&src, b"new")?;
    let dest = d.path().join("target");
    fs::create_dir(&dest)?;
    let target = dest.join("item");
    fs::write(&target, b"existing")?;
    let mut w = Workspace::new(PaneId(1));
    w.tabs.push(Tab {
        id: TabId(2),
        panes: vec![PaneId(2)],
        ratio: 0.5,
        side: 0,
    });
    let (mut ops, events) = Operations::spawn()?;
    let (id, _) = ops.submit(Transfer(
        selected(&[&src]),
        ClipboardMode::Copy,
        dest.clone(),
    ))?;
    let mut replied = false;
    loop {
        let TaskEvent(actual, event) = events.recv_blocking().unwrap();
        assert_eq!(actual, id);
        match event {
            Message::Progress(_) => {}
            Message::Conflict(c) => {
                w.active = 1;
                w.close(TabId(1));
                assert_eq!(*w.focused(), PaneId(2));
                assert_eq!((c.source, c.target), (src.clone(), target.clone()));
                c.reply
                    .send_blocking(ConflictPolicy {
                        resolution: KeepBoth,
                        all: false,
                    })
                    .unwrap();
                replied = true;
            }
            Message::Finished(result) => {
                assert!(replied && result.clipboard.is_none());
                assert_eq!(result.state, TaskState::Completed);
                break;
            }
        }
    }
    assert_eq!(fs::read(target)?, b"existing");
    assert_eq!(fs::read(dest.join("item (2)"))?, b"new");
    Ok(())
}

#[test]
fn remove_queued_during_conflict() {
    let temp = tempdir().unwrap();
    let src = temp.path().join("src");
    let dst = temp.path().join("dst");
    fs::create_dir(&dst).unwrap();
    fs::write(&src, b"a").unwrap();
    fs::write(dst.join("src"), b"b").unwrap();
    let (mut w, out) = Operations::spawn().unwrap();
    let (first, c) = w.submit(paste(&[&src], &dst, false)).unwrap();
    let _conflict = loop {
        if let Message::Conflict(x) = out.recv_blocking().unwrap().1 {
            break x;
        }
    };
    assert_eq!(c.state(), TaskState::Waiting);
    let (second, token) = w
        .submit(Create {
            parent: dst.clone(),
            name: "never".into(),
            directory: false,
        })
        .unwrap();
    assert!(!token.pausable());
    assert!(w.remove(second));
    assert_eq!(token.state(), TaskState::Cancelled);
    c.request();
    for id in [second, first] {
        let TaskEvent(actual, Message::Finished(r)) = out.recv_blocking().unwrap() else {
            panic!()
        };
        assert_eq!(actual, id);
        assert_eq!(r.state, TaskState::Cancelled);
    }
    assert!(!dst.join("never").exists());
    assert_eq!(fs::read(dst.join("src")).unwrap(), b"b");
}
#[test]
fn retry_requires_original_file() {
    let root = tempdir().unwrap();
    let src = root.path().join("data");
    let dst = root.path().join("absent");
    fs::write(&src, b"old").unwrap();
    let mut r = run(paste(&[&src], &dst, false), Skip);
    assert_eq!(r.progress.failed, 1);
    let spec = r.retries.pop().unwrap();
    fs::create_dir(&dst).unwrap();
    fs::rename(&src, root.path().join("backup")).unwrap();
    fs::write(&src, b"new").unwrap();
    assert_eq!(run(Retry(spec.clone()), Skip).state, TaskState::Failed);
    fs::remove_file(&src).unwrap();
    fs::rename(root.path().join("backup"), &src).unwrap();
    fs::write(dst.join("data"), b"external").unwrap();
    assert_eq!(run(Retry(spec), Skip).progress.skipped, 1);
    assert_eq!(fs::read(dst.join("data")).unwrap(), b"external");
}

#[test]
fn absent_destination_reports_all_roots_and_retries_only_regular_copies() -> std::io::Result<()> {
    let root = tempdir()?;
    let data = root.path().join("data");
    let folder = root.path().join("folder");
    let absent = root.path().join("absent");
    fs::write(&data, "original")?;
    fs::create_dir(&folder)?;
    for moving in [false, true] {
        let result = run(paste(&[&data, &folder], &absent, moving), Skip);
        assert_eq!(result.state, TaskState::Failed);
        assert_eq!(result.progress.failed, 2);
        assert_eq!(result.outcomes.len(), 2);
        assert!(result.effects.is_empty());
        assert_eq!(result.retries.len(), usize::from(!moving));
        if !moving {
            assert_eq!(result.retries[0].source, data);
        }
        assert_eq!(fs::read(&data)?, b"original");
        assert!(folder.is_dir());
        assert!(!absent.try_exists()?);
    }
    Ok(())
}

#[test]
fn root_outcomes_and_destination_loss() -> std::io::Result<()> {
    let tmp = tempdir()?;
    let a = tmp.path().join("a");
    let b = tmp.path().join("b");
    let dst = tmp.path().join("dst");
    fs::create_dir(&dst)?;
    fs::write(&a, b"original")?;
    fs::write(&b, b"second")?;
    fs::write(dst.join("b"), b"existing")?;
    let (mut w, rx) = Operations::spawn()?;
    let (_, token) = w.submit(paste(&[&a, &b], &dst, false))?;
    let gone = tmp.path().join("offline");
    let r = loop {
        match rx.recv_blocking().unwrap().1 {
            Message::Conflict(c) => {
                assert_eq!(token.state(), TaskState::Waiting);
                fs::rename(&dst, &gone)?;
                c.reply
                    .send_blocking(ConflictPolicy {
                        resolution: Replace,
                        all: true,
                    })
                    .unwrap();
            }
            Message::Progress(_) => {}
            Message::Finished(r) => break r,
        }
    };
    assert_eq!(r.state, TaskState::Partial);
    assert_eq!(r.progress.items, 2);
    assert_eq!(r.progress.succeeded(), 1);
    assert_eq!(r.progress.failed, 1);
    assert_eq!(r.outcomes[0].status, ItemStatus::Succeeded);
    assert_eq!(r.outcomes[1].status, ItemStatus::Failed);
    assert_eq!(r.retries.len(), 1);
    assert_eq!(r.retries[0].source, b);
    fs::rename(&gone, &dst)?;
    let new = run(Retry(r.retries[0].clone()), KeepBoth);
    assert_eq!(new.state, TaskState::Completed);
    assert_eq!(fs::read(dst.join("b"))?, b"existing");
    assert_eq!(fs::read(dst.join("b (2)"))?, b"second");
    Ok(())
}
#[test]
#[ignore = "Writes a 2 GiB disposable copy"]
fn large_slow_receiver() -> std::io::Result<()> {
    let tmp = tempdir()?;
    let p = tmp.path().join("large");
    let dst = tmp.path().join("dst");
    fs::create_dir(&dst)?;
    let size = 2u64 << 30;
    fs::File::create(&p)?.set_len(size)?;
    let (mut w, rx) = Operations::spawn()?;
    let (id, token) = w.submit(paste(&[&p], &dst, false))?;
    let start = Instant::now();
    while !matches!(token.state(), TaskState::Completed | TaskState::Failed) {
        assert!(start.elapsed() < Duration::from_secs(180));
        std::thread::sleep(Duration::from_millis(40))
    }
    assert!(rx.len() <= 2);
    let TaskEvent(actual, Message::Progress(_)) = rx.recv_blocking().unwrap() else {
        panic!()
    };
    assert_eq!(actual, id);
    let TaskEvent(actual, Message::Finished(r)) = rx.recv_blocking().unwrap() else {
        panic!()
    };
    assert_eq!(actual, id);
    assert_eq!(r.state, TaskState::Completed);
    assert_eq!(r.progress.bytes, size);
    assert_eq!(r.progress.size, Some(size));
    assert_eq!(fs::metadata(dst.join("large"))?.len(), size);
    eprintln!(
        "2 GiB copy {:?}, {:.1} MiB/s",
        r.progress.elapsed,
        r.progress.speed().unwrap() / 1048576.
    );
    Ok(())
}

#[test]
fn preview_during_copy_conflict() {
    use anova_core::preview::{Content, Request};
    let root = tempdir().unwrap();
    let source = root.path().join("read.txt");
    let dest = root.path().join("target");
    fs::create_dir(&dest).unwrap();
    fs::write(&source, b"source").unwrap();
    fs::write(dest.join("read.txt"), b"existing").unwrap();
    let (mut operations, events) = Operations::spawn().unwrap();
    operations.submit(paste(&[&source], &dest, false)).unwrap();
    let conflict = loop {
        match events.recv_blocking().unwrap().1 {
            Message::Conflict(c) => break c,
            Message::Finished(_) => panic!("expected conflict"),
            _ => {}
        }
    };
    let (mut lane, rx) = anova_fs::preview::Lane::spawn(Default::default()).unwrap();
    let start = Instant::now();
    lane.submit(Request {
        pane: PaneId(1),
        serial: 1,
        page: 0,
        generation: Default::default(),
        path: source,
    })
    .unwrap();
    let (_, result) = rx.recv_blocking().unwrap();
    eprintln!("Preview while copy blocked: {:?}", start.elapsed());
    assert!(matches!(result.unwrap().content,Content::Text{body,..} if &*body=="source"));
    conflict
        .reply
        .send_blocking(ConflictPolicy {
            resolution: Skip,
            all: false,
        })
        .unwrap();
    while !matches!(events.recv_blocking().unwrap().1, Message::Finished(_)) {}
    assert_eq!(fs::read(dest.join("read.txt")).unwrap(), b"existing");
}

#[test]
#[ignore = "writes a disposable 1 GiB copy"]
fn preview_during_large_copy() {
    use anova_core::preview::{Content, Request};
    let root = tempdir().unwrap();
    let a = root.path().join("large");
    let dest = root.path().join("dest");
    fs::create_dir(&dest).unwrap();
    fs::File::create(&a).unwrap().set_len(1 << 30).unwrap();
    let text = root.path().join("preview.rs");
    fs::write(&text, "let x = 42;\n".repeat(200000)).unwrap();
    let (mut w, events) = Operations::spawn().unwrap();
    let (mut lane, rx) = anova_fs::preview::Lane::spawn(Default::default()).unwrap();
    let (_, token) = w.submit(paste(&[&a], &dest, false)).unwrap();
    let mut measured = false;
    loop {
        match events.recv_blocking().unwrap().1 {
            Message::Progress(p) if p.bytes > 0 && !measured => {
                let start = Instant::now();
                for serial in 1..=500 {
                    lane.submit(Request {
                        pane: PaneId(1),
                        serial,
                        page: 0,
                        generation: Default::default(),
                        path: text.clone(),
                    })
                    .unwrap();
                }
                let (r, result) = rx.recv_blocking().unwrap();
                assert_eq!(r.serial, 500);
                assert!(matches!(
                    result.unwrap().content,
                    Content::Text {
                        truncated: true,
                        ..
                    }
                ));
                eprintln!(
                    "Latest of 500, elapsed {:?}, submitted at {} bytes, copy state {:?}",
                    start.elapsed(),
                    p.bytes,
                    token.state()
                );
                measured = true;
            }
            Message::Finished(r) => {
                assert_eq!(r.state, TaskState::Completed);
                break;
            }
            _ => {}
        }
    }
    assert!(measured);
    assert_eq!(fs::metadata(dest.join("large")).unwrap().len(), 1 << 30);
}

#[test]
fn checked_search_snapshot_rejects_changed_renamed_and_deleted_hits() {
    let root = tempdir().unwrap();
    let path = root.path().join("hit");
    fs::write(&path, "old").unwrap();
    let hit = Arc::new(
        anova_fs::LocalFilesystem
            .open(&Location(root.path().into()))
            .unwrap()
            .next()
            .unwrap()
            .unwrap(),
    );
    let mut state = SelectionState::default();
    state.select(hit.clone(), false);
    let snapshot = state.snapshot().checked(true);
    state.clear();
    let other = root.path().join("other");
    fs::rename(&path, &other).unwrap();
    fail(RenameHit(hit.clone(), "wrong".into()));
    fs::write(&path, "replacement").unwrap();
    fail(Delete(snapshot.clone(), DeleteMode::PermanentConfirmed));
    fail(Clipboard(snapshot.clone(), ClipboardMode::Cut));
    assert_eq!(fs::read(&path).unwrap(), b"replacement");
    fs::remove_file(&path).unwrap();
    fail(Delete(snapshot, DeleteMode::PermanentConfirmed));
    assert_eq!(fs::read(other).unwrap(), b"old");
}

#[test]
fn checked_move_revalidates_later_hits_after_an_earlier_conflict()
-> Result<(), Box<dyn std::error::Error>> {
    let source = tempdir()?;
    let destination = tempdir()?;
    fs::write(source.path().join("a"), "source")?;
    let later = source.path().join("b");
    fs::write(&later, "later")?;
    let existing = destination.path().join("a");
    fs::write(&existing, "destination")?;
    let mut selection = SelectionState::default();
    for entry in anova_fs::LocalFilesystem.open(&Location(source.path().into()))? {
        selection.select(Arc::new(entry?), true);
    }
    let (mut lane, events) = Operations::spawn()?;
    lane.submit(Transfer(
        selection.snapshot().checked(true),
        ClipboardMode::Cut,
        destination.path().into(),
    ))?;
    let result = loop {
        match events.recv_blocking()?.1 {
            Message::Progress(_) => {}
            Message::Conflict(c) => {
                fs::rename(&later, source.path().join("saved"))?;
                fs::write(&later, "replacement")?;
                c.reply
                    .send_blocking(ConflictPolicy {
                        resolution: Skip,
                        all: false,
                    })
                    .unwrap();
            }
            Message::Finished(r) => break r,
        }
    };
    assert_eq!(result.progress.skipped, 1);
    assert_eq!(result.progress.failed, 1);
    assert!(result.effects.is_empty());
    assert_eq!(fs::read(&later)?, b"replacement");
    assert_eq!(fs::read(&existing)?, b"destination");
    assert!(!destination.path().join("b").try_exists()?);
    Ok(())
}

#[test]
fn checked_search_actions_keep_original_target() -> Result<(), Box<dyn std::error::Error>> {
    let root = tempdir()?;
    let mut selection = SelectionState::default();
    let mut snapshots = vec![];
    for name in ["one", "two"] {
        let directory = root.path().join(name);
        fs::create_dir(&directory)?;
        fs::write(directory.join("same.txt"), name)?;
        let hit = anova_fs::LocalFilesystem
            .open(&Location(directory))
            .unwrap()
            .next()
            .unwrap()?;
        selection.select(Arc::new(hit), false);
        snapshots.push(selection.snapshot().checked(true));
    }
    for mode in [ClipboardMode::Copy, ClipboardMode::Cut] {
        let result = run(Clipboard(snapshots[0].clone(), mode), Cancel);
        assert_eq!(
            result.clipboard.unwrap().paths.as_ref(),
            &snapshots[0].paths()
        );
    }
    ok(Delete(snapshots[0].clone(), DeleteMode::PermanentConfirmed));
    assert!(!root.path().join("one/same.txt").exists());
    assert_eq!(fs::read(root.path().join("two/same.txt"))?, b"two");
    Ok(())
}

#[test]
#[ignore = "Creates one million temporary entries, a 1 GiB copy and a large PNG"]
fn concurrent_search_load() -> Result<(), Box<dyn std::error::Error>> {
    use anova_core::search::*;
    use anova_fs::{Event, Work, Worker, recursive::Recursive, search::Lane};
    let temp = tempdir()?;
    let root = temp.path().join("million");
    fs::create_dir(&root)?;
    let clock = Instant::now();
    std::thread::scope(|scope| {
        for worker in 0..8 {
            let path = &root;
            scope.spawn(move || {
                for i in (worker..1_000_000).step_by(8) {
                    fs::File::create_new(path.join(format!("{i:07}.txt"))).unwrap();
                }
            });
        }
    });
    println!("Created million in {:?}", clock.elapsed());
    let png = temp.path().join("preview.png");
    image::RgbaImage::new(6000, 4000).save(&png)?;
    let dest = temp.path().join("dest");
    fs::create_dir(&dest)?;
    let src = temp.path().join("large");
    fs::File::create(&src)?.set_len(1 << 30)?;
    let (mut browser, updates) = Worker::lane(false)?;
    let (mut operations, events) = Operations::spawn()?;
    let (mut preview, decoded) = anova_fs::preview::Lane::spawn(Default::default())?;
    let (mut lane, rx) = Lane::spawn(Recursive)?;
    let (_, token) = operations.submit(paste(&[&src], &dest, false))?;
    loop {
        match events.recv_blocking()?.1 {
            Message::Progress(p) if p.bytes > 0 => break,
            Message::Finished(_) => panic!("No active copy"),
            _ => {}
        }
    }
    let started = Instant::now();
    browser.submit(
        RequestId::default().advance(),
        Work::Open(Location(root.clone()), Default::default()),
    );
    let browse = std::thread::spawn(move || {
        while let Ok(update) = updates.recv_blocking() {
            match update.event {
                Event::Complete { view, warnings, .. } => {
                    assert_eq!(warnings.count, 0);
                    assert_eq!(view.entries.len(), 1_000_000);
                    return started.elapsed();
                }
                Event::Failed(e) => panic!("{e}"),
                _ => {}
            }
        }
        panic!("Browser stopped")
    });
    preview
        .submit(anova_core::preview::Request {
            pane: PaneId(1),
            generation: Default::default(),
            serial: 1,
            page: 0,
            path: png,
        })
        .unwrap();
    lane.submit(SearchQuery {
        scope: SearchScope::Tree(root),
        pattern: "0000".into(),
        options: Default::default(),
    })?;
    let mut first = None;
    let mut loaded = None;
    let mut during = false;
    loop {
        let (_, event) = rx.recv_blocking()?;
        if first.is_none() && matches!(&event,SearchEvent::Batch(v,_) if !v.is_empty()) {
            first = Some(started.elapsed());
            println!(
                "First {:?}, copy {:?}, browsing {}",
                first,
                token.state(),
                !browse.is_finished()
            );
            assert_eq!(token.state(), TaskState::Running);
            assert!(!browse.is_finished());
        }
        if let SearchEvent::Batch(_, p) = &event {
            if loaded.is_none()
                && let Ok((_, result)) = decoded.try_recv()
            {
                assert!(matches!(
                    result.unwrap().content,
                    anova_core::preview::Content::Image { .. }
                ));
                loaded = Some(started.elapsed());
                println!("Preview received {:?} at {} scanned", loaded, p.scanned);
            } else if loaded.is_some() {
                during = true
            }
        }
        if let SearchEvent::Finished(summary) = event {
            let result = summary?;
            println!("Search {:?}, {:?}", started.elapsed(), result.progress);
            assert_eq!(result.progress.scanned, 1_000_000);
            assert!(result.first_error.is_none() && !result.truncated);
            break;
        }
    }
    println!("Browser {:?}", browse.join().unwrap());
    while let Ok(event) = events.recv_blocking() {
        if let Message::Finished(r) = event.1 {
            assert_eq!(r.state, TaskState::Completed);
            break;
        }
    }
    assert_eq!(fs::metadata(dest.join("large"))?.len(), 1 << 30);
    assert!(during && first.is_some());
    Ok(())
}

#[test]
fn zip_round_trip_and_refusal() {
    let root = tempdir().unwrap();
    let p = root.path();
    let a = p.join("a.txt");
    let b = p.join("中文.txt");
    fs::write(&a, "alpha").unwrap();
    fs::write(&b, "beta").unwrap();
    let pack = || PackZip(selected(&[&a, &b]));
    ok(pack());
    let z = p.join("a.txt.zip");
    let unpack = || UnpackZip(selected(&[&z]));
    fail(pack());
    ok(unpack());
    let folder = p.join("a.txt.zip.extracted");
    assert_eq!(fs::read(folder.join("中文.txt")).unwrap(), b"beta");
    fail(unpack());
    fs::rename(&folder, p.join("old")).unwrap();
    let good = fs::read(&z).unwrap();
    let mut bad = good.clone();
    bad[35] ^= 1;
    fs::write(&z, bad).unwrap();
    fail(unpack());
    assert!(!folder.exists());
    for name in [
        "../xx", "..\\xx", "C:foo", "a:ads", "NUL.x", "foo. ", "/root", "\\\\unc", "a//bc", "a. ..",
    ] {
        let mut bad = good.clone();
        for i in 0..bad.len() - 4 {
            if &bad[i..i + 5] == b"a.txt" {
                bad[i..i + 5].copy_from_slice(name.as_bytes())
            }
        }
        fs::write(&z, bad).unwrap();
        fail(unpack());
        assert!(!folder.exists());
        assert_eq!(fs::read(&a).unwrap(), b"alpha");
    }
    fs::write(z, good).unwrap();
    ok(UnpackZip(selected(&[&p.join("a.txt.zip")])));
}

#[test]
#[ignore = "requires an isolated disposable volume with 20-28 MiB free"]
fn zip_real_disk_full() {
    let volume = PathBuf::from(std::env::var_os("M8_DISPOSABLE_VOLUME").unwrap());
    assert!(volume.is_absolute());
    let external = tempdir().unwrap();
    let sentinel = external.path().join("keep");
    fs::write(&sentinel, b"outside").unwrap();
    let original = external.path().join("payload");
    fs::write(&original, vec![42; 16 << 20]).unwrap();
    ok(PackZip(selected(&[&original])));
    for unpack in [true, false] {
        let work = tempfile::tempdir_in(&volume).unwrap();
        let source = if unpack {
            original.with_extension("zip")
        } else {
            original.clone()
        };
        let input = work.path().join(source.file_name().unwrap());
        fs::copy(&source, &input).unwrap();
        let selection = selected(&[&input]);
        let op = if unpack {
            UnpackZip(selection)
        } else {
            PackZip(selection)
        };
        let result = run(op, Cancel);
        assert_eq!(fs::read(&sentinel).unwrap(), b"outside");
        assert_eq!(fs::read(&input).unwrap(), fs::read(source).unwrap());
        assert_eq!(result.state, TaskState::Failed, "{:?}", result.errors);
        assert_eq!(result.errors.len(), 1);
        assert_eq!(result.errors[0].source.raw_os_error(), Some(112));
        assert!(result.effects.is_empty());
        assert_eq!(fs::read_dir(work.path()).unwrap().count(), 1);
        work.close().unwrap();
    }
}

#[test]
fn zip_lock_limit_and_cancel() {
    let root = tempdir().unwrap();
    let external = tempdir().unwrap();
    let sentinel = external.path().join("keep");
    fs::write(&sentinel, "unchanged").unwrap();
    let input = root.path().join("source");
    let f = fs::File::create(&input).unwrap();
    f.set_len(65 << 20).unwrap();
    let pack = || PackZip(selected(&[&input]));
    fail(pack());
    drop(f);
    fail(pack());
    let f = fs::File::options()
        .read(true)
        .share_mode(0)
        .open(&input)
        .unwrap();
    fail(pack());
    drop(f);
    fs::File::create(&input).unwrap().set_len(64 << 20).unwrap();
    let (mut worker, events) = Operations::spawn().unwrap();
    let (_, token) = worker.submit(pack()).unwrap();
    token.request();
    loop {
        if let Message::Finished(result) = events.recv_blocking().unwrap().1 {
            assert_eq!(result.state, TaskState::Cancelled);
            break;
        }
    }
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    fs::write(&input, "retry").unwrap();
    ok(pack());
    assert_eq!(fs::read(sentinel).unwrap(), b"unchanged");
}

#[test]
fn deflate_requires_complete_stream_and_consistent_headers() {
    let root = tempdir().unwrap();
    let external = tempdir().unwrap();
    let sentinel = external.path().join("keep");
    fs::write(&sentinel, b"outside").unwrap();
    let z = root.path().join("sample.zip");
    let unpack = || UnpackZip(selected(&[&z]));
    // Python zipfile, safe.txt contains forty repetitions of abc.
    let original: Vec<u8> = vec![
        80, 75, 3, 4, 20, 0, 0, 0, 8, 0, 35, 9, 147, 93, 2, 240, 174, 156, 8, 0, 0, 0, 120, 0, 0,
        0, 8, 0, 0, 0, 115, 97, 102, 101, 46, 116, 120, 116, 75, 76, 74, 78, 28, 8, 4, 0, 80, 75,
        1, 2, 20, 0, 20, 0, 0, 0, 8, 0, 35, 9, 147, 93, 2, 240, 174, 156, 8, 0, 0, 0, 120, 0, 0, 0,
        8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 128, 1, 0, 0, 0, 0, 115, 97, 102, 101, 46, 116, 120,
        116, 80, 75, 5, 6, 0, 0, 0, 0, 1, 0, 1, 0, 54, 0, 0, 0, 46, 0, 0, 0, 0, 0,
    ];
    let central = original
        .windows(4)
        .position(|w| w == b"PK\x01\x02")
        .unwrap();
    for case in 0..6 {
        let mut bad = original.clone();
        match case {
            0 => {
                bad[22] = 119;
                bad[central + 24] = 119
            }
            1 => bad[central + 41] = 0xa0,
            2 => bad[central + 39] = 4,
            3 => bad[30] = b'X',
            4 => {
                bad[18] -= 1;
                bad[central + 20] -= 1;
                bad.remove(central - 1);
                let off = bad.len() - 6;
                bad[off] -= 1
            }
            _ => {
                bad[22..26].copy_from_slice(&100000u32.to_le_bytes());
                bad[central + 24..central + 28].copy_from_slice(&100000u32.to_le_bytes())
            }
        }
        fs::write(&z, bad).unwrap();
        fail(unpack());
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
        assert_eq!(fs::read(&sentinel).unwrap(), b"outside");
    }
    fs::write(&z, original).unwrap();
    ok(unpack());
    assert_eq!(
        fs::read(root.path().join("sample.zip.extracted/safe.txt")).unwrap(),
        b"abc".repeat(40)
    );
}

#[test]
fn zip_tree_stays_under_pinned_output() {
    let root = tempdir().unwrap();
    let folder = root.path().join("source");
    fs::create_dir(&folder).unwrap();
    let outside = root.path().join("outside");
    fs::write(&outside, b"sentinel").unwrap();
    let path = folder.join("input.zip");
    let output = folder.join("input.zip.extracted");
    let unpack = || UnpackZip(selected(&[&path]));
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/validation/m8");
    for stem in ["case", "conflict", "traversal", "mixed", "deep"] {
        fs::copy(fixtures.join(format!("{stem}.zip")), &path).unwrap();
        fail(unpack());
        assert!(!output.exists());
        assert_eq!(fs::read(&outside).unwrap(), b"sentinel");
    }
    let good = fs::read(fixtures.join("tree.zip")).unwrap();
    let mut bad = good.clone();
    bad[30 + "dir/sub/hello.txt".len()] ^= 4;
    fs::write(&path, bad).unwrap();
    fail(unpack());
    assert!(!output.exists());
    assert_eq!(fs::read(&outside).unwrap(), b"sentinel");
    fs::write(&path, good).unwrap();
    ok(unpack());
    assert_eq!(
        fs::read(output.join("dir/sub/hello.txt")).unwrap(),
        b"hello"
    );
    assert!(output.join("empty").is_dir());
    assert_eq!(fs::read(output.join("dir/other.txt")).unwrap(), b"hello");
}

#[test]
#[ignore = "Release desktop with Windows PNG thumbnail provider and 1 GiB free"]
fn transfer_and_thumbnail_during_checksum() -> std::io::Result<()> {
    use std::sync::atomic::Ordering;
    let tmp = tempdir()?;
    let sentinel = tmp.path().join("sentinel");
    fs::write(&sentinel, b"unchanged")?;
    let root = tmp.path().join("work");
    fs::create_dir(&root)?;
    let input = root.join("stream.bin");
    fs::File::create(&input)?.set_len(1 << 30)?;
    let picture = root.join("sample.png");
    image::RgbImage::from_pixel(160, 128, image::Rgb([42, 80, 120]))
        .save(&picture)
        .map_err(std::io::Error::other)?;
    let dest = root.join("copy");
    fs::create_dir(&dest)?;
    let job = anova_fs::tools::Job {
        algorithms: [true; 6],
        ..Default::default()
    };
    std::thread::scope(|scope| {
        let worker = scope.spawn(|| job.checksums(vec![input.clone()], false));
        let start = Instant::now();
        while job.metrics.hashed_bytes.load(Ordering::Relaxed) == 0 && !worker.is_finished() {
            assert!(start.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(!worker.is_finished());
        assert!(fs::File::options().write(true).open(&input).is_err());
        ok(paste(&[&picture], &dest, false));
        let preview = anova_fs::artwork::extract(&dest.join("sample.png"), 96, true)?;
        assert_eq!(
            preview.bgra.len(),
            (preview.width * preview.height * 4) as usize
        );
        assert_eq!(fs::read(picture)?, fs::read(dest.join("sample.png"))?);
        assert!(!worker.is_finished());
        println!(
            "{}x{} thumbnail and copy complete at {:?}, {} bytes streamed",
            preview.width,
            preview.height,
            start.elapsed(),
            job.metrics.hashed_bytes.load(Ordering::Relaxed)
        );
        job.cancel.store(true, Ordering::Relaxed);
        assert!(worker.join().unwrap().is_err());
        assert_eq!(fs::read(sentinel)?, b"unchanged");
        Ok(())
    })
}
