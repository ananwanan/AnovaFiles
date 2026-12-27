use super::*;
use std::time::Instant;

fn fixture(parent: &Path, pairs: &[(&str, &str)]) -> BatchPlan {
    let rows = pairs
        .iter()
        .map(|(a, b)| {
            fs::write(parent.join(a), a.as_bytes()).unwrap();
            (parent.join(a), b.to_string())
        })
        .collect();
    snapshot(
        parent.to_path_buf(),
        build_explicit(rows, || false).unwrap(),
        &|| false,
        &HashMap::new(),
    )
    .unwrap()
}

#[test]
fn cycles_case_chains_and_inverse() {
    let external = tempfile::tempdir().unwrap();
    let sentinel = external.path().join("outside");
    fs::write(&sentinel, b"outside").unwrap();
    for pairs in [
        vec![("a", "b"), ("b", "a")],
        vec![("a", "b"), ("b", "c"), ("c", "a")],
        vec![("a", "B"), ("b", "c"), ("c", "d")],
        vec![("a", "A")],
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let batch = fixture(tmp.path(), &pairs);
        let (tx, _rx) = async_channel::bounded(1);
        let mut task = Task::isolated(&tx);
        task.batch_rename(&batch).unwrap();
        assert!(task.result.errors.is_empty(), "{:?}", task.result.errors);
        for (a, b) in &pairs {
            assert_eq!(fs::read(tmp.path().join(b)).unwrap(), a.as_bytes())
        }
        let mut undo = Task::isolated(&tx);
        undo.batch_rename(&task.result.undo_batch.unwrap()).unwrap();
        assert!(undo.result.errors.is_empty());
        for (a, _) in &pairs {
            assert_eq!(fs::read(tmp.path().join(a)).unwrap(), a.as_bytes())
        }
        assert_eq!(fs::read(&sentinel).unwrap(), b"outside");
    }
}
#[test]
fn staged_failures() {
    let external = tempfile::tempdir().unwrap();
    let sentinel = external.path().join("outside");
    fs::write(&sentinel, b"outside").unwrap();
    for fault in ["stage", "publish", "restore", "cancel"] {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path();
        let batch = fixture(
            p,
            &[("a", "x"), ("b", if fault == "stage" { "B" } else { "y" })],
        );
        let (tx, _rx) = async_channel::bounded(1);
        let mut task = Task::isolated(&tx);
        let token = task.cancellation();
        let profile = tempfile::tempdir().unwrap();
        let updates = task.attach_batch_record(profile.path(), p);
        let mut collision = None;
        let mut start = None;
        task.run_batch(&batch, |step, i, temp| {
            if step == Position::Stage && i == 1 && fault == "stage" {
                collision = Some(p.join(temp));
                fs::write(p.join(temp), "occupied").unwrap();
            }
            if step == Position::Final && i == 1 {
                if fault == "cancel" {
                    start = Some(Instant::now());
                    token.request();
                } else {
                    if fault == "restore" {
                        fs::write(p.join("a"), "external").unwrap();
                    }
                    return Err(io::Error::other("Injected publication failure"));
                }
            }
            Ok(())
        })
        .unwrap();
        if let Some(start) = start {
            assert!(task.result.errors.is_empty());
            assert_eq!(task.result.progress.restored, 1);
            assert_eq!(task.result.progress.skipped, 1);
            assert_eq!(task.result.progress.succeeded(), 0);
            println!("Cancel to completed rollback {:?}", start.elapsed());
        } else {
            assert!(!task.result.errors.is_empty());
        }
        if let Some(collision) = collision {
            assert_eq!(fs::read(&collision).unwrap(), b"occupied");
            fs::remove_file(collision).unwrap();
        }
        assert_eq!(fs::read(p.join("b")).unwrap(), b"b");
        if fault == "restore" {
            assert_eq!(fs::read(p.join("a")).unwrap(), b"external");
            assert_eq!(fs::read(&task.result.effects[0]).unwrap(), b"a");
            let journal = fs::read_dir(p)
                .unwrap()
                .map(|d| d.unwrap().path())
                .find(|p| p.extension().is_some_and(|ext| ext == "jsonl"))
                .unwrap();
            assert!(
                fs::read_to_string(journal)
                    .unwrap()
                    .contains("\"from\":\"a\"")
            );
        } else {
            assert_eq!(fs::read(p.join("a")).unwrap(), b"a");
            assert_eq!(fs::read_dir(p).unwrap().count(), 2);
        }
        assert_eq!(fs::read(&sentinel).unwrap(), b"outside");
        drop(task);
        let view = updates.try_recv().unwrap();
        assert_eq!(view.pending, usize::from(fault == "restore"));
        if fault == "restore" {
            let review = view.first.unwrap();
            assert_eq!(review.title, "Batch rename");
            assert!(review.details.contains(".jsonl"));
        }
    }
}

#[test]
#[ignore = "Release disk timing trial"]
fn disk_timings() {
    for n in [100, 1000, 10000] {
        let tmp = tempfile::tempdir().unwrap();
        let mut selection = SelectionState::default();
        for i in 0..n {
            let name = format!("f{i:05}.txt");
            let path = tmp.path().join(&name);
            fs::write(&path, []).unwrap();
            selection.select(
                Arc::new(FileEntry {
                    identity: None,
                    id: EntryId(path),
                    name: name.into(),
                    kind: EntryKind::File,
                    size: None,
                    modified: None,
                    hidden: false,
                }),
                true,
            );
        }
        let start = Instant::now();
        let batch = preview_batch(
            selection.snapshot(),
            vec![RenameRule {
                enabled: true,
                scope: RenameScope::Full,
                pattern: RenamePattern::Prefix("new-".into()),
            }],
            || false,
        )
        .unwrap();
        let preview = start.elapsed();
        let (tx, _rx) = async_channel::bounded(1);
        let mut task = Task::isolated(&tx);
        let start = Instant::now();
        task.batch_rename(&batch).unwrap();
        assert!(task.result.errors.is_empty(), "{:?}", task.result.errors);
        let rename = start.elapsed();
        let mut undo = Task::isolated(&tx);
        let start = Instant::now();
        undo.batch_rename(&task.result.undo_batch.unwrap()).unwrap();
        assert!(undo.result.errors.is_empty());
        println!(
            "{n} preview {preview:?} rename {rename:?} throughput {:.1}/s undo {:?}",
            n as f64 / rename.as_secs_f64(),
            start.elapsed()
        );
    }
}

#[test]
fn alias_and_late_competitor_are_rejected() {
    let external = tempfile::tempdir().unwrap();
    let sentinel = external.path().join("outside");
    fs::write(&sentinel, b"outside").unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path();
    let batch = fixture(p, &[("a", "x"), ("b", "y")]);
    let alias = build_explicit(vec![(p.join("A"), "alias".into())], || false).unwrap();
    assert!(snapshot(p.into(), alias, &|| false, &HashMap::new()).is_err());
    let (tx, _rx) = async_channel::bounded(1);
    let mut task = Task::isolated(&tx);
    task.run_batch(&batch, |step, i, _| {
        if step == Position::Final && i == 1 {
            File::create_new(p.join("y"))?.write_all(b"external")?;
        }
        Ok(())
    })
    .unwrap();
    assert!(!task.result.errors.is_empty());
    assert!(task.result.effects.is_empty());
    assert_eq!(fs::read(p.join("y")).unwrap(), b"external");
    assert_eq!(fs::read(p.join("a")).unwrap(), b"a");
    assert_eq!(fs::read(p.join("b")).unwrap(), b"b");
    assert_eq!(fs::read(&sentinel).unwrap(), b"outside");
}
