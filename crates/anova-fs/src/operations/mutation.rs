//! Local mutations bind one component to a pinned ancestor chain.
//! Neither a late path lookup nor a missing path authorizes replacement.
use super::*;
use native::{Mode, relative};

pub(super) struct Parent {
    chain: Vec<File>,
}

pub(super) fn name(path: &Path) -> io::Result<&str> {
    path.file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| invalid("Unsupported filename"))
}

impl Parent {
    pub(super) fn pin(path: &Path) -> io::Result<Self> {
        validate_components(path)?;
        let chain = native::tool_parents(path.parent().ok_or_else(|| invalid("Missing parent"))?)?;
        let parent = Self { chain };
        native::check_case(parent.root()?)?;
        Ok(parent)
    }

    pub(super) fn root(&self) -> io::Result<&File> {
        self.chain
            .last()
            .ok_or_else(|| invalid("Missing parent handle"))
    }

    pub(super) fn create(&self, path: &Path, directory: bool) -> io::Result<File> {
        relative(
            self.root()?,
            name(path)?,
            if directory {
                Mode::NewDirectory
            } else {
                Mode::NewFile
            },
        )
    }

    // The caller owns the returned handle through commit/rollback. When
    // deleting a directory postorder its timestamp has changed by design.
    pub(super) fn checked(
        &self,
        path: &Path,
        mode: Mode,
        expected: &Stamp,
        postorder: bool,
    ) -> io::Result<File> {
        let leaf = name(path)?;
        let file = relative(self.root()?, leaf, mode)?;
        let current = Stamp::from_file(&file)?;
        if current != *expected
            && !(postorder && expected.dir && current.dir && current.id == expected.id)
        {
            return Err(invalid("Item changed during operation"));
        }
        native::exact_name(&file, leaf)?;
        Ok(file)
    }
}

pub(super) fn rename(src: &Path, dest: &Path, expected: &Stamp, to: &Parent) -> io::Result<()> {
    let from = Parent::pin(src)?;
    let file = from.checked(src, Mode::Rename, expected, false)?;
    native::publish(&file, to.root()?, name(dest)?)
}

pub(super) fn discard(path: &Path, expected: &Stamp) -> io::Result<()> {
    let parent = Parent::pin(path)?;
    let file = parent.checked(path, Mode::Rename, expected, true)?;
    native::discard(&file)
}

pub(super) fn temporary_name() -> io::Result<String> {
    Ok(format!(
        ".anova-{}-{:x}.tmp",
        std::process::id(),
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos()
    ))
}

impl Task<'_> {
    // Hold both handles until rollback or publication has completed. The
    // exclusive backup and restoration renames never replace a competitor.
    pub(super) fn publish_replacement(
        &mut self,
        parent: &File,
        target: &Path,
        previous: &File,
        commit: impl FnOnce() -> io::Result<()>,
    ) -> io::Result<()> {
        if previous.metadata()?.permissions().readonly() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Cannot replace a read-only destination",
            ));
        }
        let leaf = name(target)?;
        let backup = temporary_name()?;
        let recovery = target.with_file_name(&backup);
        self.record_backup(target, &recovery)?;
        self.check()?;
        native::publish(previous, parent, &backup)?;
        let result = commit();
        let (action, cleanup) = if result.is_err() {
            ("Restore backup", native::publish(previous, parent, leaf))
        } else {
            ("Retained backup", native::discard(previous))
        };
        if let Err(e) = cleanup {
            self.retain_backup();
            self.result.errors.push(context(action, &recovery, e));
            self.result.effects.push(recovery);
        }
        result
    }

    // Deferred move cleanup is destructive. Compare through both locked
    // handles, including when a writer restored an old length or timestamp.
    pub(super) fn remove_after_copy(&self, removal: &Removal) -> io::Result<()> {
        let from = Parent::pin(&removal.src)?;
        let to = Parent::pin(&removal.dest)?;
        let directory = removal.source.dir;
        let mut source = from.checked(
            &removal.src,
            if directory {
                Mode::Rename
            } else {
                Mode::VerifiedMove
            },
            &removal.source,
            true,
        )?;
        let mut dest = to.checked(
            &removal.dest,
            if directory {
                Mode::Parent
            } else {
                Mode::Source
            },
            &removal.copied,
            false,
        )?;
        if !directory {
            let mut a = vec![0; 256 * 1024];
            let mut b = vec![0; a.len()];
            loop {
                self.check()?;
                let n = source.read(&mut a)?;
                if n == 0 {
                    break;
                }
                dest.read_exact(&mut b[..n])?;
                if a[..n] != b[..n] {
                    return Err(invalid("Copied content changed. Source retained"));
                }
            }
            if dest.read(&mut b[..1])? != 0 {
                return Err(invalid("Copied length changed. Source retained"));
            }
        }
        self.check()?;
        native::require_unnamed(&source)?;
        native::discard(&source)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn rollback_restores_only_when_free_and_preserves_both_recovery_files() -> io::Result<()> {
        for competitor in [false, true] {
            let fixture = tempdir()?;
            let target = fixture.path().join("target");
            fs::write(&target, "original")?;
            let parent = Parent::pin(&target)?;
            let previous = parent.checked(&target, Mode::VerifiedMove, &stamp(&target)?, false)?;
            let (tx, _rx) = async_channel::bounded(1);
            let mut task = Task::isolated(&tx);
            let problem = task
                .publish_replacement(parent.root()?, &target, &previous, || {
                    if competitor {
                        File::create_new(&target)?.write_all(b"late arrival")?;
                    }
                    Err(io::Error::from_raw_os_error(112))
                })
                .unwrap_err();
            assert_eq!(problem.raw_os_error(), Some(112));
            drop(previous);
            drop(parent);
            if competitor {
                assert_eq!(task.result.errors.len(), 1);
                assert_eq!(task.result.effects.len(), 1);
                assert_eq!(fs::read(&target)?, b"late arrival");
                assert_eq!(fs::read(&task.result.effects[0])?, b"original");
                assert_eq!(fs::read_dir(fixture.path())?.count(), 2);
            } else {
                assert!(task.result.errors.is_empty());
                assert!(task.result.effects.is_empty());
                assert_eq!(fs::read(&target)?, b"original");
                assert_eq!(fs::read_dir(fixture.path())?.count(), 1);
            }
            fixture.close()?;
        }
        Ok(())
    }

    #[test]
    fn merge_never_removes_sources_for_different_bytes_or_unreliable_destinations() -> io::Result<()>
    {
        let root = tempdir()?;
        let src = root.path().join("source");
        let dest = root.path().join("dest");
        fs::write(&src, b"payload")?;
        fs::write(&dest, b"changed")?;
        let (tx, _rx) = async_channel::bounded(1);
        let task = Task::isolated(&tx);
        // Supply fresh metadata to exercise the byte check independently.
        let mut item = Removal {
            source: stamp(&src)?,
            copied: stamp(&dest)?,
            src,
            dest,
        };
        let error = task.remove_after_copy(&item).unwrap_err();
        assert!(
            error.to_string().contains("Copied content changed"),
            "{error}"
        );
        assert_eq!(fs::read(&item.src)?, b"payload");
        fs::write(&item.dest, b"payload")?;
        item.copied = stamp(&item.dest)?;
        fs::rename(&item.dest, root.path().join("parked"))?;
        fs::write(&item.dest, b"payload")?;
        assert!(task.remove_after_copy(&item).is_err());
        assert_eq!(fs::read(&item.src)?, b"payload");
        root.close()
    }

    #[test]
    fn named_streams_prevent_deferred_file_and_directory_removal() -> io::Result<()> {
        for directory in [false, true] {
            let root = tempdir()?;
            let src = root.path().join("src");
            let dest = root.path().join("dest");
            for path in [&src, &dest] {
                if directory {
                    fs::create_dir(path)?;
                } else {
                    fs::write(path, "equal")?;
                }
            }
            let stream = root.path().join("src:extra");
            fs::write(&stream, "unmatched")?;
            // Match current identity and timestamps to isolate the final
            // stream check from the other source-change checks.
            let item = Removal {
                source: stamp(&src)?,
                copied: stamp(&dest)?,
                src,
                dest,
            };
            let (tx, _rx) = async_channel::bounded(1);
            let task = Task::isolated(&tx);
            let error = task.remove_after_copy(&item).unwrap_err();
            assert!(error.to_string().contains("named data streams"), "{error}");
            assert_eq!(fs::read(&stream)?, b"unmatched");
            root.close()?;
        }
        Ok(())
    }

    #[test]
    fn replacement_cannot_retarget_rename_or_permanent_removal() -> io::Result<()> {
        let root = tempdir()?;
        let file = root.path().join("file");
        fs::write(&file, b"first")?;
        let expected = stamp(&file)?;
        let original = root.path().join("saved");
        fs::rename(&file, &original)?;
        fs::write(&file, b"other")?;
        let target = root.path().join("renamed");
        assert!(rename(&file, &target, &expected, &Parent::pin(&target)?).is_err());
        assert!(discard(&file, &expected).is_err());
        assert_eq!(fs::read(file)?, b"other");
        assert_eq!(fs::read(original)?, b"first");
        assert!(!target.try_exists()?);
        root.close()
    }
}
