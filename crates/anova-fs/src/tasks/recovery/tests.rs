use super::*;
use std::{os::windows::ffi::OsStringExt, process::Command, thread};
#[test]
fn missing_window_cannot_disable_recovery_for_desktop_jobs() {
    assert!(Operations::with_owner(None).is_err());
    assert!(Operations::with_owner(Some(0)).is_err());
}

fn started(root: &Path) -> (Recovery, Receiver<RecoveryView>) {
    let (recovery, updates) = Recovery::channel();
    assert!(recovery.load(Some(root)));
    (recovery, updates)
}

impl Recovery {
    pub(crate) fn isolated(root: &Path) -> (Self, Receiver<RecoveryView>) {
        started(root)
    }
}

impl Task<'_> {
    pub(crate) fn attach_batch_record(
        &mut self,
        profile: &Path,
        parent: &Path,
    ) -> Receiver<RecoveryView> {
        let (recovery, updates) = started(profile);
        self.ticket = recovery
            .begin(Action::Batch, Some(parent), None, None)
            .unwrap();
        updates
    }
}

#[test]
fn blocks_unsafe_writes_without_altering_corrupt_or_newer_records() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("recovery.json");
    for input in [
        b"{".as_slice(),
        br#"{"version":2,"next":1,"pending":[]}"#,
        br#"{"version":1,"next":2,"pending":[{"id":2,"started":0,"action":"Batch"}]}"#,
        br#"{"version":1,"next":2,"pending":[{"id":1,"started":0,"action":"Batch","source":[0]}]}"#,
        br#"{"version":1,"next":2,"pending":[{"id":1,"started":0,"action":"Invalid"}]}"#,
    ] {
        fs::write(&path, input)?;
        let (service, views) = Recovery::channel();
        assert!(!service.load(Some(dir.path())));
        assert!(views.try_recv().unwrap().error.is_some());
        assert!(
            service
                .begin(Action::Create, None, Some(&path), None)
                .is_err()
        );
        assert!(service.acknowledge(1).is_err());
        assert_eq!(fs::read(&path)?, input);
    }
    let file = File::create(&path)?;
    file.set_len(LIMIT as u64 + 1)?;
    drop(file);
    assert!(Store::open(dir.path()).is_err());
    Ok(())
}

#[test]
fn failed_commit_keeps_evidence_across_restart_and_does_not_replay() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let path = root.join("recovery.json");
    let dest = root.join("changed");
    let source = root.join("missing");
    let artifact = root.join(".anova-backup.tmp");
    let (service, views) = started(root);
    assert!(Store::open(root).is_err());
    let task = service.begin(Action::Transfer, Some(&source), Some(&dest), None)?;
    task.backup(&dest, &artifact)?;
    let id = task.id;
    assert!(service.acknowledge(id).is_err());
    assert_eq!(views.try_recv().unwrap().pending, 0);
    let original = fs::read(&path)?;
    let lock = File::options().read(true).share_mode(1).open(&path)?;
    drop(task);
    let review = views.try_recv().unwrap();
    assert!(review.error.is_some());
    assert_eq!(review.pending, 1);
    assert!(review.first.unwrap().details.contains(".anova-backup.tmp"));
    assert_eq!(fs::read(&path)?, original);
    drop(lock);
    drop(service);
    fs::write(&dest, b"later writer")?;
    fs::write(&artifact, b"original data")?;
    for _ in 0..2 {
        let (service, views) = started(root);
        assert_eq!(views.try_recv().unwrap().first.unwrap().id, id);
        assert_eq!(fs::read(&path)?, original);
        drop(service);
    }
    let (service, views) = started(root);
    service.acknowledge(id)?;
    let after = fs::read(&path)?;
    service.acknowledge(id)?;
    assert_eq!(views.try_recv().unwrap().pending, 0);
    assert_eq!(fs::read(&path)?, after);
    assert_eq!(fs::read(&dest)?, b"later writer");
    assert_eq!(fs::read(&artifact)?, b"original data");
    assert!(!source.exists());
    Ok(())
}

#[test]
fn action_matrix_preserves_native_names_and_excludes_passwords() -> io::Result<()> {
    let root = tempfile::tempdir()?;
    let (service, updates) = started(root.path());
    let input = root
        .path()
        .join(std::ffi::OsString::from_wide(&[0xd800, 97]));
    let dest = root.path().join("destination");
    let item = FileOperation::Archive(Box::new(ArchiveJob::Extract {
        source: input.clone(),
        guard: Arc::new(|| panic!("inspection must not run the archive backend")),
        selected: None,
        destination: dest.clone(),
        password: Some("never-persist".to_owned()),
    }));
    let ticket = service.operation(&item)?;
    let raw = fs::read_to_string(root.path().join("recovery.json"))?;
    assert!(!raw.contains("never-persist"));
    let ledger: Ledger = serde_json::from_str(&raw)?;
    assert_eq!(ledger.pending[0].source, Some(encode(&input)?));
    let concurrent = service.operation(&FileOperation::Rename(dest, "other".into()))?;
    ticket.retain();
    drop(ticket);
    let view = updates.try_recv().unwrap();
    assert_eq!(view.pending, 1);
    assert_eq!(view.first.unwrap().title, "Archive extraction");
    drop(concurrent);
    assert_eq!(updates.try_recv().unwrap().pending, 1);
    for action in [
        Action::Archive,
        Action::Batch,
        Action::Delete,
        Action::Rename,
        Action::Create,
        Action::Transfer,
        Action::Export,
        Action::RecycleDuplicate,
    ] {
        let task = service.begin(action, Some(&input), None, None)?;
        task.retain();
    }
    assert_eq!(updates.try_recv().unwrap().pending, 9);
    for _ in 9..CAPACITY {
        service
            .begin(Action::Create, Some(&input), None, None)?
            .retain();
    }
    assert!(
        service
            .begin(Action::Create, Some(&input), None, None)
            .is_err()
    );
    assert_eq!(updates.try_recv().unwrap().pending, CAPACITY);
    service.acknowledge(1)?;
    let fresh = service.begin(Action::Create, Some(&input), None, None)?;
    assert!(fresh.id > CAPACITY as u64);
    drop(fresh);
    assert_eq!(updates.try_recv().unwrap().pending, CAPACITY - 1);
    Ok(())
}

#[test]
fn external_edit_before_review_is_preserved() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let (service, updates) = started(dir.path());
    let path = dir.path().join("recovery.json");
    let task = service.begin(Action::Rename, Some(&path), None, None)?;
    fs::write(&path, b"changed by a different writer")?;
    drop(task);
    assert!(service.acknowledge(1).is_err());
    assert!(updates.try_recv().unwrap().error.is_some());
    assert_eq!(fs::read(&path)?, b"changed by a different writer");
    Ok(())
}

#[test]
fn killed_copy_and_killed_review() -> io::Result<()> {
    const CHILD: &str = "ANOVA_TEST_RECOVERY_CHILD";
    if let Some(phase) = std::env::var_os(CHILD) {
        let root = crate::storage::data_directory().unwrap();
        assert!(phase == "conflict" || phase == "review");
        assert!(root.starts_with(std::env::temp_dir()));
        assert_eq!(fs::read(root.join("fixture"))?, b"recovery child");
        let ready = || -> io::Result<()> {
            File::create_new(root.join(&phase))?;
            thread::sleep(Duration::from_secs(45));
            panic!("parent did not terminate child")
        };
        if phase == "conflict" {
            let (mut worker, events) = Operations::with_owner(Some(1))?;
            let state = ClipboardState {
                paths: Arc::new([root.join("source")].into()),
                mode: ClipboardMode::Copy,
            };
            worker.submit(FileOperation::Paste(state, root.join("dest")))?;
            while let Ok(event) = events.recv_blocking() {
                match event.1 {
                    Message::Conflict(_pending) => return ready(),
                    Message::Finished(result) => panic!("{:?}", result.errors),
                    _ => {}
                }
            }
        } else {
            // Stop after writing and flushing the reviewed snapshot, before
            // replacing the live file. A reader deliberately denies deletion.
            let store = Store::open(&root)?;
            let mut ledger = store.ledger.clone();
            ledger.pending.clear();
            let lock = File::options().read(true).share_mode(1).open(&store.path)?;
            let err = crate::storage::publish(
                &store.path,
                &serde_json::to_vec(&ledger)?,
                store.previous.as_deref(),
                |_| {
                    ready().unwrap();
                },
            );
            drop(lock);
            panic!("publication should have been interrupted: {err:?}");
        }
        panic!("worker exited before conflict")
    }

    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    fs::write(root.join("fixture"), b"recovery child")?;
    fs::write(root.join("source"), b"source contents")?;
    fs::create_dir(root.join("dest"))?;
    fs::write(root.join("dest/source"), b"competitor")?;
    for phase in ["conflict", "review"] {
        let mut child = Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                "tasks::recovery::tests::killed_copy_and_killed_review",
                "--nocapture",
            ])
            .env(CHILD, phase)
            .env("ANOVA_DATA_DIR", root)
            .spawn()?;
        let start = Instant::now();
        while !root.join(phase).is_file() {
            if let Some(status) = child.try_wait()? {
                panic!("early child exit during {phase}: {status}");
            }
            if start.elapsed() > Duration::from_secs(30) {
                child.kill()?;
                child.wait()?;
                panic!("timed out during {phase}");
            }
            thread::sleep(Duration::from_millis(10));
        }
        child.kill()?;
        assert!(!child.wait()?.success());
        let history = Journal::read(&root.join("tasks.json"))?.rows();
        assert_eq!(history.len(), 1);
        assert!(history[0].contains("Interrupted"));
        let store = Store::open(root)?;
        let view = store.view();
        assert_eq!(view.pending, 1);
        let record = view.first.unwrap();
        assert_eq!(record.id, 1);
        assert_eq!(record.title, "Copy or move");
        assert!(record.details.contains("dest"));
        assert_eq!(fs::read(root.join("source"))?, b"source contents");
        assert_eq!(fs::read(root.join("dest/source"))?, b"competitor");
    }
    let (service, updates) = started(root);
    service.acknowledge(1)?;
    assert_eq!(updates.try_recv().unwrap().pending, 0);
    drop(service);
    tmp.close()
}
