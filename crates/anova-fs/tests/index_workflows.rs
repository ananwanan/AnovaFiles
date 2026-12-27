#![cfg(windows)]
//! End-to-end tests use the production recursive Windows watch, index writer,
//! WAL readers, native task scheduler and real files on a disposable volume.
use anova_core::{search::*, *};
use anova_fs::{
    Message, Operations, TaskEvent,
    archive::{Format, Snapshot},
    index::{Action, Event, Provider, Service},
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};
#[path = "index_workflows/mixed.rs"]
mod mixed;

type TestResult = Result<(), Box<dyn std::error::Error>>;

struct Index {
    service: Service,
    provider: Provider,
    events: async_channel::Receiver<Event>,
}
#[track_caller]
fn until(mut check: impl FnMut() -> bool) {
    let start = Instant::now();
    while !check() {
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "Timed out waiting for filesystem convergence"
        );
        thread::sleep(Duration::from_millis(10));
    }
}
#[derive(Default)]
struct Results(Vec<FileEntry>);
impl SearchSink for Results {
    fn cancelled(&self) -> bool {
        false
    }
    fn visit(&mut self, item: Result<Option<FileEntry>, SearchError>) -> bool {
        if let Some(hit) = item.unwrap() {
            self.0.push(hit)
        }
        true
    }
}
impl Index {
    fn new(db: &Path) -> Self {
        let (service, provider, events) = Service::spawn(db.into()).unwrap();
        Self {
            service,
            provider,
            events,
        }
    }
    #[track_caller]
    fn wait(&self, mut check: impl FnMut(Event) -> bool) {
        until(|| {
            while let Ok(e) = self.events.try_recv() {
                if let Event::State(s) = &e {
                    assert!(s.message.is_empty(), "{}", s.message);
                }
                if check(e) {
                    return true;
                }
            }
            assert!(!self.events.is_closed(), "Index worker stopped");
            false
        });
    }
    #[track_caller]
    fn ready(&self, n: usize) {
        self.wait(|e|matches!(e,Event::State(s) if s.roots.len()==n && s.roots.iter().all(|r|r.state=="ready")))
    }
    fn find(&self, root: &Path, term: &str) -> Result<Vec<FileEntry>, SearchError> {
        let q = SearchQuery {
            scope: SearchScope::Tree(root.into()),
            pattern: term.into(),
            options: SearchOptions {
                strategy: Strategy::Index,
                ..Default::default()
            },
        };
        let mut hits = Results::default();
        self.provider.run(&q, &mut hits)?;
        Ok(hits.0)
    }
    #[track_caller]
    fn expect(&self, root: &Path, term: &str, expected: &[&Path]) -> Vec<FileEntry> {
        let mut hits = vec![];
        until(|| {
            while let Ok(event) = self.events.try_recv() {
                if let Event::State(s) = event {
                    assert!(s.message.is_empty(), "{}", s.message)
                }
            }
            let Ok(mut result) = self.find(root, term) else {
                return false;
            };
            result.sort_by(|a, b| a.id.0.cmp(&b.id.0));
            if !result
                .iter()
                .map(|e| e.id.0.as_path())
                .eq(expected.iter().copied())
            {
                return false;
            }
            hits = result;
            true
        });
        hits
    }
    fn close(self) {
        drop(self.service);
        until(|| {
            while self.events.try_recv().is_ok() {}
            self.events.is_closed()
        });
    }
}
#[test]
fn event_stream_ends_after_writer_lease_release() -> TestResult {
    use std::os::windows::fs::OpenOptionsExt;
    let fixture = tempfile::tempdir()?;
    let db = fixture.path().join("profile/files.db");
    let root = fixture.path().join("watched");
    fs::create_dir(&root)?;
    for attempt in 0..12 {
        let index = Index::new(&db);
        if attempt == 0 {
            index.service.submit(Action::Add(root.clone()))?;
        }
        index.ready(1);
        // Receive disconnection directly, without a grace period or retry.
        drop(index.service);
        while index.events.recv_blocking().is_ok() {}
        let lease = fs::File::options()
            .read(true)
            .write(true)
            .share_mode(0)
            .open(db.with_extension("lock"))?;
        drop(lease);
    }
    fixture.close()?;
    Ok(())
}

#[test]
fn watch_case_rename_attributes_offline_changes_and_multiple_roots() -> TestResult {
    let fixture = tempfile::tempdir()?;
    let db = fixture.path().join("profile/index/files.db");
    let root = fixture.path().join("data");
    let second = fixture.path().join("independent");
    fs::create_dir(&root)?;
    fs::create_dir(&second)?;
    let index = Index::new(&db);
    index.ready(0);
    assert!(!db.exists());
    index.service.submit(Action::Add(root.clone()))?;
    index.ready(1);
    index.service.submit(Action::Add(second.clone()))?;
    index.ready(2);
    let first = root.join("event.txt");
    let start = Instant::now();
    fs::write(&first, b"A")?;
    let hit = index.expect(&root, "event", &[&first]).remove(0);
    println!(
        "watch_create_visible_ms {:.2}",
        start.elapsed().as_secs_f64() * 1000.
    );
    assert_eq!(hit.size, Some(1));
    fs::write(&first, b"changed")?;
    until(|| {
        index
            .find(&root, "event")
            .is_ok_and(|v| v.first().is_some_and(|hit| hit.size == Some(7)))
    });
    let hidden = std::process::Command::new("attrib")
        .arg("+h")
        .arg(&first)
        .status()?;
    assert!(hidden.success());
    index.expect(&root, "event", &[]);
    assert!(
        std::process::Command::new("attrib")
            .arg("-h")
            .arg(&first)
            .status()?
            .success()
    );
    index.expect(&root, "event", &[&first]);
    let upper = root.join("EVENT.txt");
    fs::rename(&first, &upper)?;
    index.expect(&root, "event", &[&upper]);
    let moved = second.join("event.txt");
    fs::rename(&upper, &moved)?;
    index.expect(&root, "event", &[]);
    index.expect(&second, "event", &[&moved]);
    index.service.submit(Action::Enable(2, false))?;
    index.wait(|e| matches!(e,Event::State(s) if s.roots[1].state=="disabled"));
    assert!(index.find(&second, "event").is_err());
    fs::remove_file(&moved)?;
    index.service.submit(Action::Enable(2, true))?;
    index.ready(2);
    index.expect(&second, "event", &[]);
    index.close();
    fs::write(&first, b"offline")?;
    let reopened = Index::new(&db);
    reopened.ready(2);
    reopened.expect(&root, "event", &[&first]);
    reopened.service.submit(Action::Remove(1))?;
    reopened.ready(1);
    assert!(reopened.find(&root, "event").is_err());
    reopened.service.submit(Action::Clear)?;
    reopened.ready(0);
    reopened.close();
    assert_eq!(fs::read(first)?, b"offline");
    let conn = rusqlite::Connection::open(db)?;
    assert_eq!(
        conn.query_row("SELECT count(*) FROM entries", [], |r| r.get::<_, i64>(0))?,
        0
    );
    Ok(())
}
fn archive(job: ArchiveJob, cancel: bool) -> TaskResult {
    operate(FileOperation::Archive(Box::new(job)), cancel)
}
fn operate(job: FileOperation, cancel: bool) -> TaskResult {
    let (mut jobs, events) = Operations::spawn().unwrap();
    let (id, token) = jobs.submit(job).unwrap();
    if cancel {
        token.request()
    }
    loop {
        let TaskEvent(n, msg) = events.recv_blocking().unwrap();
        assert_eq!(n, id);
        match msg {
            Message::Finished(r) => return r,
            Message::Conflict(_) => panic!("Unexpected fixture conflict"),
            Message::Progress(_) => {}
        }
    }
}
fn extract(snapshot: &Arc<Snapshot>, source: &Path, destination: PathBuf) -> ArchiveJob {
    let s = snapshot.clone();
    ArchiveJob::Extract {
        source: source.into(),
        destination,
        guard: Arc::new(move || {
            s.validate()
                .map_err(|e| std::io::Error::other(format!("{e:?}")))
        }),
        selected: None,
        password: None,
    }
}
#[test]
fn indexed_seven_zip_create_open_extract_move_and_independent_cancellation() -> TestResult {
    let fixture = tempfile::tempdir()?;
    let root = fixture.path().join("workspace");
    let folder = root.join("source");
    fs::create_dir_all(&folder)?;
    let path = folder.join("payload.bin");
    let bytes = b"only the chosen archive can write this output";
    fs::write(&path, bytes)?;
    let db = fixture.path().join("settings/Index/files.db");
    let index = Index::new(&db);
    index.service.submit(Action::Add(root.clone()))?;
    index.ready(1);
    let hit = index.expect(&root, "payload", &[&path]).remove(0);
    let mut selection = SelectionState::default();
    selection.select(Arc::new(hit), true);
    let out = folder.join("package.7z");
    let job = ArchiveJob::Create {
        sources: selection.snapshot().checked(true),
        destination: out.clone(),
        password: None,
        options: Compression {
            level: 1,
            solid: false,
            encrypt_headers: false,
            volume_bytes: None,
            rar_backend: None,
        },
    };
    let result = archive(job, false);
    assert_eq!(result.state, TaskState::Completed, "{:?}", result.errors);
    let found = index.expect(&root, ".7z", &[&out]).remove(0);
    anova_fs::check_hit(&found)?;
    let catalog = Arc::new(Snapshot::open(&found.id.0, || false).unwrap());
    assert_eq!(catalog.format, Format::SevenZip);
    let cancelled = root.join("cancelled");
    let result = archive(extract(&catalog, &out, cancelled.clone()), true);
    assert_eq!(result.state, TaskState::Cancelled);
    assert!(!cancelled.exists());
    index.expect(&root, ".7z", &[&out]);
    // No manual refresh. A new directory can require watcher reconciliation.
    let live = root.join("active");
    let result = archive(extract(&catalog, &out, live.clone()), false);
    assert_eq!(result.state, TaskState::Completed, "{:?}", result.errors);
    let published = live.join("payload.bin");
    index.expect(&root, "payload", &[&published, &path]);
    assert_eq!(fs::read(&published)?, bytes);
    fs::remove_file(published)?;
    index.expect(&root, "payload", &[&path]);
    // Pause a real rebuild while the independent operation queue extracts.
    for n in 0..512 {
        fs::File::create_new(root.join(format!("burst-{n:03}")))?;
    }
    let scan = Arc::new(anova_fs::index::Scan::default());
    scan.pause(true);
    index.service.submit(Action::Refresh(1, scan.clone()))?;
    index.wait(|e| matches!(e, Event::Started(_,token) if Arc::ptr_eq(&token,&scan)));
    let dest = root.join("target");
    let result = archive(extract(&catalog, &out, dest.clone()), false);
    assert_eq!(result.state, TaskState::Completed, "{:?}", result.errors);
    let unpacked = dest.join("payload.bin");
    assert_eq!(fs::read(&unpacked)?, bytes);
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
    index.expect(&root, "payload", &[&path, &unpacked]);
    let renamed = folder.join("moved.7z");
    fs::rename(&out, &renamed)?;
    assert!(catalog.validate().is_err());
    drop(catalog);
    index.expect(&root, ".7z", &[&renamed]);
    let changed = root.join("relocated");
    fs::rename(&folder, &changed)?;
    let new = changed.join("moved.7z");
    index.expect(&root, ".7z", &[&new]);
    fs::remove_file(&new)?;
    index.expect(&root, ".7z", &[]);
    assert_eq!(fs::read(unpacked)?, bytes);
    index.close();
    Ok(())
}

#[test]
fn indexed_zip_extraction_converges_without_manual_refresh() -> TestResult {
    let fixture = tempfile::tempdir()?;
    let root = fixture.path().join("workspace");
    fs::create_dir(&root)?;
    let path = root.join("tree.zip");
    fs::write(
        &path,
        include_bytes!("../../../docs/validation/m8/tree.zip"),
    )?;
    let index = Index::new(&fixture.path().join("settings/Index/files.db"));
    index.service.submit(Action::Add(root.clone()))?;
    index.ready(1);
    let hit = index.expect(&root, "tree.zip", &[&path]).remove(0);
    anova_fs::check_hit(&hit)?;
    let catalog = Arc::new(Snapshot::open(&hit.id.0, || false).unwrap());
    assert_eq!(catalog.format, Format::Zip);
    let dest = root.join("unpacked");
    let result = archive(extract(&catalog, &path, dest.clone()), false);
    assert_eq!(result.state, TaskState::Completed, "{:?}", result.errors);
    let hello = dest.join("dir/sub/hello.txt");
    let other = dest.join("dir/other.txt");
    index.expect(&root, ".txt", &[&other, &hello]);
    assert_eq!(fs::read(&hello)?, b"hello");
    assert_eq!(fs::read(&other)?, b"hello");
    fs::rename(dest.join("dir"), dest.join("new"))?;
    let renamed = dest.join("new/sub/hello.txt");
    index.expect(&root, "hello", &[&renamed]);
    assert!(!hello.exists());
    index.close();
    Ok(())
}

#[test]
#[ignore = "Two local volumes and the Shell Recycle Bin. Set ANOVA_SECOND_VOLUME to a disposable test parent"]
fn cross_volume_and_shell_recycle_converge() -> TestResult {
    let fixture = tempfile::tempdir()?;
    let root = fixture.path().join("workspace");
    let other = tempfile::tempdir_in(std::env::var_os("ANOVA_SECOND_VOLUME").unwrap())?;
    let dest = other.path();
    assert_ne!(root.components().next(), dest.components().next());
    fs::create_dir(&root)?;
    let name = "anova-disposable-archive.zip";
    let path = root.join(name);
    let bytes = include_bytes!("../../../docs/validation/m8/tree.zip");
    fs::write(&path, bytes)?;
    let index = Index::new(&fixture.path().join("settings/Index/files.db"));
    index.service.submit(Action::Add(root.clone()))?;
    index.ready(1);
    index.service.submit(Action::Add(dest.into()))?;
    index.ready(2);
    let first = index.expect(&root, name, &[&path]).remove(0);
    anova_fs::check_hit(&first)?;
    let mut selected = SelectionState::default();
    selected.select(Arc::new(first), true);
    let result = operate(
        FileOperation::Paste(
            ClipboardState {
                paths: Arc::new(selected.snapshot().paths()),
                mode: ClipboardMode::Cut,
            },
            dest.into(),
        ),
        false,
    );
    assert_eq!(result.state, TaskState::Completed, "{:?}", result.errors);
    let moved = dest.join(name);
    assert_eq!(fs::read(&moved)?, bytes);
    assert!(!path.exists());
    index.expect(&root, name, &[]);
    let hit = index.expect(dest, name, &[&moved]).remove(0);
    anova_fs::check_hit(&hit)?;
    let mut target = SelectionState::default();
    target.select(Arc::new(hit), true);
    let result = operate(
        FileOperation::Delete(target.snapshot().checked(true), DeleteMode::Recycle),
        false,
    );
    assert_eq!(result.state, TaskState::Completed, "{:?}", result.errors);
    index.expect(dest, name, &[]);
    assert!(!moved.exists());
    index.close();
    Ok(())
}
