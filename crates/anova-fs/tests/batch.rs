#![cfg(windows)]

use anova_core::{rename::*, *};
use anova_fs::{Message, Operations, TaskEvent, preview_batch};
use std::{fs, os::windows::fs::OpenOptionsExt, path::Path, process::Command, sync::Arc};

fn preview(paths: &[&Path]) -> Result<Arc<BatchPlan>, String> {
    let mut selected = SelectionState::default();
    for path in paths {
        selected.select(
            Arc::new(FileEntry {
                identity: None,
                id: EntryId(path.to_path_buf()),
                name: path.file_name().unwrap().to_owned(),
                kind: if path.is_dir() {
                    EntryKind::Directory
                } else {
                    EntryKind::File
                },
                size: None,
                modified: None,
                hidden: false,
            }),
            true,
        );
    }
    preview_batch(
        selected.snapshot(),
        vec![RenameRule {
            enabled: true,
            scope: RenameScope::Filename,
            pattern: RenamePattern::Prefix("new-".into()),
        }],
        || false,
    )
    .map(Arc::new)
}

fn submit(batch: Arc<BatchPlan>) -> TaskResult {
    let (mut queue, events) = Operations::spawn().unwrap();
    let (id, _) = queue.submit(FileOperation::BatchRename(batch)).unwrap();
    loop {
        let TaskEvent(actual, event) = events.recv_blocking().unwrap();
        assert_eq!(actual, id);
        match event {
            Message::Finished(result) => return result,
            Message::Conflict(_) => panic!("batch must not offer overwrite"),
            Message::Progress(_) => {}
        }
    }
}

fn isolated(test: impl FnOnce(&Path, &Path)) {
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let sentinel = outside.path().join("keep");
    fs::write(&sentinel, b"outside").unwrap();
    test(root.path(), &sentinel);
    assert_eq!(fs::read(sentinel).unwrap(), b"outside");
    assert!(fs::read_dir(root.path()).unwrap().all(|e| {
        !e.unwrap()
            .file_name()
            .to_str()
            .unwrap()
            .starts_with(".anova-rename-")
    }));
}

#[test]
fn hidden_and_long_names_round_trip() {
    isolated(|root, _| {
        let a = root.join(".config");
        let b = root.join(format!("{}.txt", "文".repeat(240)));
        fs::write(&a, b"hidden").unwrap();
        fs::write(&b, b"long").unwrap();
        assert!(
            Command::new("attrib")
                .arg("+H")
                .arg(&a)
                .status()
                .unwrap()
                .success()
        );
        let result = submit(preview(&[&a, &b]).unwrap());
        assert_eq!(result.state, TaskState::Completed, "{:?}", result.errors);
        assert_eq!(fs::read(root.join("new-.config")).unwrap(), b"hidden");
        assert_eq!(
            submit(result.undo_batch.unwrap()).state,
            TaskState::Completed
        );
        assert_eq!(fs::read(a).unwrap(), b"hidden");
        assert_eq!(fs::read(b).unwrap(), b"long");
    });
}

#[test]
fn changed_parent_and_replaced_undo_source_are_refused() {
    isolated(|root, _| {
        let parent = root.join("folder");
        fs::create_dir(&parent).unwrap();
        let a = parent.join("source");
        fs::write(&a, b"source").unwrap();
        let plan = preview(&[&a]).unwrap();
        fs::rename(&parent, root.join("previous")).unwrap();
        fs::create_dir(&parent).unwrap();
        fs::write(&a, b"replacement").unwrap();
        assert_eq!(submit(plan).state, TaskState::Failed);
        assert_eq!(fs::read(root.join("previous/source")).unwrap(), b"source");
        let inverse = submit(preview(&[&a]).unwrap()).undo_batch.unwrap();
        let target = parent.join("new-source");
        fs::rename(&target, parent.join("backup")).unwrap();
        fs::write(&target, b"independent").unwrap();
        assert_eq!(submit(inverse).state, TaskState::Failed);
        assert!(!a.exists());
        assert_eq!(fs::read(target).unwrap(), b"independent");
        assert_eq!(fs::read(parent.join("backup")).unwrap(), b"replacement");
    });
}

#[test]
fn mixed_undo_and_replay_preserve_external_data() {
    isolated(|root, _| {
        let a = root.join("中文😀.tar.gz");
        let b = root.join("folder.v1");
        fs::write(&a, b"data").unwrap();
        fs::create_dir(&b).unwrap();
        fs::write(b.join("child"), b"child").unwrap();
        let plan = preview(&[&a, &b]).unwrap();
        let result = submit(plan.clone());
        assert_eq!(result.state, TaskState::Completed, "{:?}", result.errors);
        assert_eq!(result.progress.succeeded(), 2);
        assert_eq!(submit(plan).state, TaskState::Failed);
        let inverse = result.undo_batch.unwrap();
        fs::write(&a, b"external").unwrap();
        assert_eq!(submit(inverse.clone()).state, TaskState::Failed);
        assert_eq!(fs::read(&a).unwrap(), b"external");
        assert_eq!(
            fs::read(root.join("new-folder.v1/child")).unwrap(),
            b"child"
        );
        fs::remove_file(&a).unwrap();
        let result = submit(inverse);
        assert_eq!(result.state, TaskState::Completed, "{:?}", result.errors);
        assert_eq!(fs::read(a).unwrap(), b"data");
        assert_eq!(fs::read(b.join("child")).unwrap(), b"child");
    });
}

#[test]
fn reject_stale_locked_and_occupied_targets() {
    for case in ["deleted", "modified", "replaced", "locked", "occupied"] {
        isolated(|root, sentinel| {
            let a = root.join("item");
            let b = root.join("second");
            let target = root.join("new-item");
            fs::write(&a, b"data").unwrap();
            fs::write(&b, b"stable").unwrap();
            assert!(preview(&[&a, sentinel]).is_err());
            let plan = preview(&[&a, &b]).unwrap();
            let mut lock = None;
            match case {
                "deleted" => fs::remove_file(&a).unwrap(),
                "modified" => fs::write(&a, b"changed").unwrap(),
                "replaced" => {
                    fs::rename(&a, root.join("old")).unwrap();
                    fs::write(&a, b"data").unwrap();
                }
                "locked" => {
                    lock = Some(
                        fs::File::options()
                            .read(true)
                            .share_mode(0)
                            .open(&a)
                            .unwrap(),
                    )
                }
                _ => {
                    fs::write(&target, b"external").unwrap();
                    assert!(!preview(&[&a]).unwrap().plan.can_apply());
                }
            }
            let result = submit(plan);
            drop(lock);
            assert_eq!(result.state, TaskState::Failed, "{case}");
            assert!(result.undo_batch.is_none());
            assert_eq!(fs::read(b).unwrap(), b"stable");
            if case == "occupied" {
                assert_eq!(fs::read(target).unwrap(), b"external");
            } else {
                assert!(!target.exists());
            }
            if case == "deleted" {
                assert!(!a.exists());
            } else if case == "modified" {
                assert_eq!(fs::read(a).unwrap(), b"changed");
            } else {
                assert_eq!(fs::read(a).unwrap(), b"data");
            }
        });
    }
}

#[test]
fn deny_delete_and_delete_child() {
    isolated(|root, _| {
        let a = root.join("locked");
        fs::write(&a, b"original").unwrap();
        let acl = |path: &Path, args: &[&str]| {
            assert!(
                Command::new("icacls")
                    .arg(path)
                    .args(args)
                    .status()
                    .unwrap()
                    .success()
            )
        };
        acl(root, &["/deny", "*S-1-1-0:(DC)"]);
        acl(&a, &["/deny", "*S-1-1-0:(DE)"]);
        let result = preview(&[&a]).map(submit);
        acl(&a, &["/remove:d", "*S-1-1-0"]);
        acl(root, &["/remove:d", "*S-1-1-0"]);
        let result = result.unwrap();
        assert_eq!(result.state, TaskState::Failed);
        assert_eq!(fs::read(a).unwrap(), b"original");
    });
}

#[test]
fn reject_junction_and_ancestor() {
    isolated(|root, sentinel| {
        let link = root.join("link");
        assert!(
            Command::new("cmd")
                .args(["/d", "/c", "mklink", "/J"])
                .arg(&link)
                .arg(sentinel.parent().unwrap())
                .status()
                .unwrap()
                .success()
        );
        assert!(preview(&[&link]).is_err());
        assert!(preview(&[&link.join("keep")]).is_err());
        fs::remove_dir(link).unwrap();
    });
}
