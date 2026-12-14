use std::{
    fs,
    io::{self, ErrorKind},
    path::Path,
    sync::Arc,
    time::{Duration, Instant, UNIX_EPOCH},
};

use anova_core::{
    EntryKind, Filesystem, Location, RequestId, SelectionState, SortColumn, ViewOptions,
};
use anova_fs::{Event, LocalFilesystem, Update, Work, Worker};

fn load(path: &Path) -> Vec<anova_core::FileEntry> {
    LocalFilesystem
        .open(&Location(path.into()))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap()
}

#[test]
fn empty_nested_unicode_long_and_metadata() -> io::Result<()> {
    let root = tempfile::tempdir()?;
    assert!(load(root.path()).is_empty());
    let nested = root.path().join("資料 folder").join("日本語 🐈");
    fs::create_dir_all(&nested)?;
    let mut long = nested.clone();
    for i in 0..5 {
        long.push(format!("{i}-{}end", "long segment ".repeat(5)));
    }
    fs::create_dir_all(&long)?;
    let name = "中文 日本語 🎄.txt";
    let file = fs::File::create(long.join(name))?;
    file.set_len(4_097)?;
    let entries = load(&long);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name, name);
    assert_eq!(entries[0].id.0, long.join(name));
    assert_eq!(entries[0].size, Some(4_097));
    assert!(entries[0].modified.is_some());
    Ok(())
}

#[test]
fn sorts_filters_and_retains_selection_by_path_across_refresh() -> io::Result<()> {
    let root = tempfile::tempdir()?;
    fs::create_dir(root.path().join("Z folder"))?;
    for (name, bytes, seconds) in [("A.txt", 11, 200), ("b.txt", 2, 100), ("note", 1, 300)] {
        let file = fs::File::create(root.path().join(name))?;
        file.set_len(bytes)?;
        file.set_modified(UNIX_EPOCH + Duration::from_secs(seconds))?;
    }
    let entries: Vec<_> = load(root.path()).into_iter().map(Arc::new).collect();
    let mut options = ViewOptions::default();
    options.sort.column = SortColumn::Size;
    let view = options.project(&entries, || false).unwrap();
    assert_eq!(view.entries[0].kind, EntryKind::Directory);
    assert_eq!(view.entries[3].name, "A.txt");
    options.sort.toggle(SortColumn::Modified);
    let view = options.project(&entries, || false).unwrap();
    assert_eq!(view.entries[1].name, "b.txt");
    assert_eq!(view.entries[3].name, "note");
    let first = view.entries[1].clone();
    let last = view.entries[3].clone();
    let mut selection = SelectionState::default();
    selection.select(first.clone(), false);
    selection.select(last.clone(), true);
    assert_eq!(selection.count(), 2);
    selection.select(last.clone(), true);
    assert_eq!(selection.count(), 1);
    selection.range(&view.entries[1..=3], last, false);
    assert_eq!(selection.count(), 3);
    selection.select_all(&view.entries);
    assert_eq!(selection.count(), 4);
    fs::remove_file(root.path().join("note"))?;
    let refreshed: Vec<_> = load(root.path()).into_iter().map(Arc::new).collect();
    options.query = ".txt".into();
    let view = options.project(&refreshed, || false).unwrap();
    selection.retain(|entry| view.index(entry).map(|index| view.entries[index].clone()));
    assert_eq!(selection.count(), 2);
    assert!(selection.contains(&first));
    selection.clear();
    assert_eq!(selection.count(), 0);
    Ok(())
}

#[test]
fn missing_directory_has_typed_error() {
    let root = tempfile::tempdir().unwrap();
    let missing = root.path().join("missing");
    let error = LocalFilesystem
        .open(&Location(missing.clone()))
        .err()
        .unwrap();
    assert_eq!(error.source.kind(), ErrorKind::NotFound);
    assert_eq!(error.path, Some(missing));
}

#[cfg(windows)]
#[test]
fn junction_and_hidden_attributes() -> io::Result<()> {
    use std::process::Command;
    let root = tempfile::tempdir()?;
    let target = root.path().join("target");
    let junction = root.path().join("junction");
    fs::create_dir(&target)?;
    fs::write(target.join("child"), [])?;
    let status = Command::new("cmd")
        .args(["/d", "/c", "mklink", "/J"])
        .arg(&junction)
        .arg(&target)
        .status()?;
    assert!(status.success());
    let hidden = root.path().join("hidden");
    fs::write(&hidden, [])?;
    assert!(
        Command::new("attrib")
            .arg("+H")
            .arg(&hidden)
            .status()?
            .success()
    );
    let entries = load(root.path());
    assert_eq!(entries.len(), 3);
    assert_eq!(
        entries
            .iter()
            .find(|entry| entry.name == "junction")
            .unwrap()
            .kind,
        EntryKind::DirectoryLink
    );
    assert!(
        entries
            .iter()
            .find(|entry| entry.name == "hidden")
            .unwrap()
            .hidden
    );
    assert_eq!(load(&junction)[0].name, "child");
    fs::remove_dir(&junction)?;
    Ok(())
}

#[cfg(windows)]
#[test]
#[ignore = "requires Windows Developer Mode or the Create symbolic links privilege"]
fn directory_and_dangling_file_symlinks() -> io::Result<()> {
    use std::os::windows::fs::{symlink_dir, symlink_file};
    let root = tempfile::tempdir()?;
    let target = root.path().join("folder");
    fs::create_dir(&target)?;
    let file = target.join("file");
    fs::write(&file, [])?;
    symlink_dir(&target, root.path().join("folder link"))?;
    symlink_file(&file, root.path().join("file link"))?;
    fs::remove_file(file)?;
    let entries = load(root.path());
    assert!(
        entries
            .iter()
            .any(|entry| entry.kind == EntryKind::DirectoryLink)
    );
    assert!(
        entries
            .iter()
            .any(|entry| entry.kind == EntryKind::Link && entry.size.is_none())
    );
    Ok(())
}

#[cfg(windows)]
#[test]
fn denied_directory_reports_permission_error() -> io::Result<()> {
    use std::process::Command;
    let identity = Command::new("whoami")
        .args(["/user", "/fo", "csv", "/nh"])
        .output()?;
    assert!(identity.status.success());
    let text = String::from_utf8_lossy(&identity.stdout);
    let sid = text.trim().rsplit('"').nth(1).unwrap();
    assert!(sid.starts_with("S-1-"));
    let root = tempfile::tempdir()?;
    let folder = root.path().join("denied");
    fs::create_dir(&folder)?;
    let directory = || {
        let mut command = Command::new("icacls");
        command.arg(&folder);
        command
    };
    assert!(
        directory()
            .args(["/deny", &format!("*{sid}:(RD)")])
            .output()?
            .status
            .success()
    );
    let error = LocalFilesystem.open(&Location(folder.clone())).err();
    assert!(
        directory()
            .args(["/remove:d", &format!("*{sid}")])
            .output()?
            .status
            .success()
    );
    assert_eq!(error.unwrap().source.kind(), ErrorKind::PermissionDenied);
    Ok(())
}

fn next(receiver: &async_channel::Receiver<Update>) -> Update {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        match receiver.try_recv() {
            Ok(update) => return update,
            Err(async_channel::TryRecvError::Empty) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(error) => panic!("Worker event unavailable: {error}"),
        }
    }
}

#[test]
fn rapid_open_and_close_under_backpressure() -> io::Result<()> {
    let root = tempfile::tempdir()?;
    let first = root.path().join("first");
    let last = root.path().join("last");
    fs::create_dir(&first)?;
    fs::create_dir(&last)?;
    fs::write(last.join("sentinel"), [])?;
    for index in 0..4096 {
        fs::write(first.join(index.to_string()), [])?;
    }
    let (mut worker, updates) = Worker::spawn()?;
    assert!(matches!(next(&updates).event, Event::Bookmarks(_)));
    let mut id = RequestId::default();
    worker.submit(
        id.advance(),
        Work::Open(Location(first.clone()), ViewOptions::default()),
    );
    assert!(matches!(next(&updates).event, Event::Opened));
    assert!(matches!(next(&updates).event, Event::Batch(_)));
    for _ in 0..100 {
        worker.submit(
            id.advance(),
            Work::Open(Location(first.clone()), ViewOptions::default()),
        );
    }
    worker.submit(
        id.advance(),
        Work::Open(Location(last), ViewOptions::default()),
    );
    loop {
        let update = next(&updates);
        if update.id == id
            && let Event::Complete { view, .. } = update.event
        {
            assert_eq!(view.entries.len(), 1);
            assert_eq!(view.entries[0].name, "sentinel");
            break;
        }
    }
    worker.submit(
        id.advance(),
        Work::Open(Location(first), ViewOptions::default()),
    );
    assert!(matches!(next(&updates).event, Event::Opened));
    assert!(matches!(next(&updates).event, Event::Batch(_)));
    drop(worker);
    assert!(updates.is_closed());
    Ok(())
}

#[test]
#[ignore = "creates a configurable number of files in the system temp directory"]
fn real_directory_stress() -> io::Result<()> {
    let count = std::env::var("ANOVA_STRESS_ENTRIES")
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(1_000);
    let root = tempfile::tempdir()?;
    let fixture_start = Instant::now();
    for index in 0..count {
        fs::write(root.path().join(format!("{index:07}.txt")), [])?;
    }
    eprintln!("Fixture: {count} files in {:.2?}", fixture_start.elapsed());
    measure_directory(root.path(), count)
}

#[test]
#[ignore = "read an existing isolated GUI stress fixture"]
fn paired_directory_stress() -> io::Result<()> {
    let path = std::env::var_os("ANOVA_STRESS_FIXTURE").ok_or(ErrorKind::InvalidInput)?;
    let count: usize = std::env::var("ANOVA_STRESS_ENTRIES")
        .ok()
        .and_then(|s| s.parse().ok())
        .ok_or(ErrorKind::InvalidInput)?;
    // GUI trials include an empty child used to start each navigation.
    measure_directory(Path::new(&path), count + 1)
}

fn measure_directory(root: &Path, count: usize) -> io::Result<()> {
    let (mut worker, updates) = Worker::spawn()?;
    let _ = updates.recv_blocking().unwrap();
    let mut id = RequestId::default();
    let started = Instant::now();
    worker.submit(
        id.advance(),
        Work::Open(Location(root.into()), ViewOptions::default()),
    );
    let mut first = None;
    let mut scanned = None;
    let mut seen = 0;
    loop {
        match updates.recv_blocking().unwrap().event {
            Event::Batch(batch) => {
                first.get_or_insert(started.elapsed());
                seen += batch.len();
                if seen == count {
                    scanned = Some(started.elapsed());
                }
            }
            Event::Failed(error) => panic!("{error}"),
            Event::Complete { view, warnings, .. } => {
                assert_eq!(warnings.count, 0);
                assert_eq!(view.entries.len(), count);
                eprintln!(
                    "Real {count}: first batch {:.2?}, last batch {:.2?}, sorted completion {:.2?}",
                    first.unwrap(),
                    scanned.unwrap(),
                    started.elapsed()
                );
                break;
            }
            _ => {}
        }
    }
    Ok(())
}

#[test]
fn two_bounded_lanes_do_not_cross_cancel_or_reuse_closed_ids() -> io::Result<()> {
    use anova_core::PaneId;
    let d = tempfile::tempdir()?;
    let (mut a, ea) = Worker::lane(false)?;
    let (mut b, eb) = Worker::lane(false)?;
    assert_eq!((ea.capacity(), eb.capacity()), (Some(4), Some(4)));
    let work = || Work::Open(Location(d.path().into()), ViewOptions::default());
    let mut id = RequestId::default();
    let old = id.advance();
    b.schedule(PaneId(3), old, work());
    a.schedule(PaneId(1), old, work());
    let retired = next(&ea);
    assert!(!retired.matches(PaneId(2), old));
    for _ in 0..1000 {
        a.schedule(PaneId(2), id.advance(), work())
    }
    assert!(!retired.matches(PaneId(1), id));
    let start = Instant::now();
    loop {
        let e = next(&ea);
        if e.matches(PaneId(2), id) && matches!(e.event, Event::Complete { .. }) {
            break;
        }
    }
    eprintln!("Supersession to final empty listing: {:?}", start.elapsed());
    for _ in 0..2 {
        assert!(next(&eb).matches(PaneId(3), old))
    }
    drop((a, b));
    assert!(ea.is_closed() && eb.is_closed());
    Ok(())
}

#[cfg(windows)]
#[test]
fn native_changes_follow_the_visible_generation() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut lane, events) = Worker::lane(false)?;
    let mut generation = RequestId::default();
    let pane = anova_core::PaneId(42);
    let path = dir.path().join("資料");
    let renamed = dir.path().join("renamed");
    for step in 0..4 {
        let id = generation.advance();
        lane.schedule(
            pane,
            id,
            Work::Open(Location(dir.path().into()), Default::default()),
        );
        while !matches!(next(&events).event, Event::Complete { .. }) {}
        match step {
            0 => fs::write(&path, [])?,
            1 => {
                for n in 0..32 {
                    fs::write(&path, [n])?
                }
            }
            2 => fs::rename(&path, &renamed)?,
            _ => fs::remove_file(&renamed)?,
        }
        let update = next(&events);
        assert!(update.matches(pane, id));
        assert!(matches!(update.event, Event::Changed));
    }
    lane.cancel();
    fs::write(path, [])?;
    std::thread::sleep(Duration::from_millis(500));
    assert!(events.is_empty());
    Ok(())
}

#[cfg(windows)]
#[test]
fn watcher_recovers_after_directory_loss() -> io::Result<()> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("visible");
    fs::create_dir(&path)?;
    let (mut lane, events) = Worker::lane(false)?;
    let mut generation = RequestId::default();
    let mut refresh = |expected: Option<usize>| {
        let id = generation.advance();
        lane.submit(id, Work::Open(Location(path.clone()), Default::default()));
        loop {
            let event = next(&events);
            if event.id != id {
                continue;
            }
            match event.event {
                Event::Failed(_) => {
                    assert_eq!(expected, None);
                    break;
                }
                Event::Complete { entries, .. } => {
                    assert_eq!(expected, Some(entries.len()));
                    break;
                }
                _ => {}
            }
        }
    };
    refresh(Some(0));
    fs::rename(&path, root.path().join("away"))?;
    assert!(matches!(next(&events).event, Event::Changed));
    refresh(None);
    fs::create_dir(&path)?;
    fs::write(path.join("back"), [])?;
    refresh(Some(1));
    fs::write(path.join("second"), [])?;
    assert!(matches!(next(&events).event, Event::Changed));
    refresh(Some(2));
    Ok(())
}

#[test]
#[ignore = "requires M6_SAMPLE_PNG from the isolated decode benchmark"]
fn profile_preview_decode() {
    let path = std::env::var_os("M6_SAMPLE_PNG").unwrap().into();
    let (mut lane, replies) = anova_fs::preview::Lane::spawn(Default::default()).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));
    let start = std::time::Instant::now();
    lane.submit(anova_core::preview::Request {
        pane: anova_core::PaneId(1),
        serial: 1,
        page: 0,
        generation: Default::default(),
        path,
    })
    .unwrap();
    let preview = replies.recv_blocking().unwrap().1.unwrap();
    eprintln!("Ready after {:?}", start.elapsed());
    assert!(matches!(
        preview.content,
        anova_core::preview::Content::Image {
            width: 8000,
            height: 4000,
            ..
        }
    ));
    std::thread::sleep(std::time::Duration::from_millis(300));
    drop(preview);
    std::thread::sleep(std::time::Duration::from_millis(300));
}
