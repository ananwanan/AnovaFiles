pub mod batch;
mod native;
pub(crate) use native::local;
mod zip_job;
use super::{tasks::Task, windows};
use anova_core::*;
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path, PathBuf, Prefix},
    sync::Arc,
    time::SystemTime,
};

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.to_owned())
}
fn name_ok(name: &str) -> io::Result<()> {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_uppercase();
    if name.is_empty()
        || name.ends_with(['.', ' '])
        || name.chars().any(|c| c < ' ' || r#"<>:"/\|?*"#.contains(c))
        || name.encode_utf16().count() > 255
        || matches!(
            stem.as_str(),
            "AUX" | "CON" | "NUL" | "PRN" | "CONIN$" | "CONOUT$"
        )
        || ["COM", "LPT"].iter().any(|prefix| {
            stem.strip_prefix(prefix)
                .is_some_and(|n| n.chars().count() == 1 && "0123456789¹²³".contains(n))
        })
    {
        return Err(invalid("Invalid or reserved Windows name"));
    }
    Ok(())
}
fn validate_components(p: &Path) -> io::Result<()> {
    if !matches!(p.components().next(),Some(Component::Prefix(prefix)) if matches!(prefix.kind(),Prefix::Disk(_)|Prefix::VerbatimDisk(_)|Prefix::UNC(..)|Prefix::VerbatimUNC(..)))
        || !p.is_absolute()
        || p.file_name().is_none()
        || p.components()
            .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
        || p.ancestors().any(|a| {
            a.file_name().and_then(|s| s.to_str()).is_some_and(|n| {
                name_ok(n).is_err()
                    || n.eq_ignore_ascii_case("$Recycle.Bin")
                    || n.eq_ignore_ascii_case("System Volume Information")
            })
        })
    {
        return Err(invalid("Unsafe operation path"));
    }
    Ok(())
}
fn guard(p: &Path) -> io::Result<()> {
    validate_components(p)?;
    for ancestor in p.ancestors().skip(1) {
        if fs::symlink_metadata(ancestor)?.file_attributes() & 1024 != 0 {
            return Err(invalid("Operation through reparse point refused"));
        }
    }
    Ok(())
}
fn protect(path: &Path) -> io::Result<()> {
    guard(path)?;
    stamp(path)?;
    let candidate = fs::canonicalize(path)?;
    if candidate.file_name().is_none() {
        return Err(invalid("Volume root"));
    }
    for key in [
        "SystemRoot",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramData",
        "USERPROFILE",
    ] {
        if let Some(root) = std::env::var_os(key)
            && let Ok(root) = fs::canonicalize(root)
            && (root.starts_with(&candidate)
                || (key == "SystemRoot" && candidate.starts_with(&root)))
        {
            return Err(invalid("Protected system or profile path"));
        }
    }
    Ok(())
}
struct Removal {
    src: PathBuf,
    source: Stamp,
    dest: PathBuf,
    copied: Stamp,
}
fn writable(p: &Path) -> io::Result<()> {
    let m = fs::symlink_metadata(p)?;
    if !m.is_dir() && m.permissions().readonly() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Refusing to remove a read-only file",
        ));
    }
    Ok(())
}
#[derive(Debug, PartialEq, Clone)]
struct Stamp {
    id: (u32, u64),
    dir: bool,
    len: u64,
    modified: SystemTime,
}
fn stamp(p: &Path) -> io::Result<Stamp> {
    let m = fs::symlink_metadata(p)?;
    if m.file_attributes() & 1024 != 0 || !(m.is_file() || m.is_dir()) {
        return Err(invalid("Links and reparse points are unsupported"));
    }
    Ok(Stamp {
        id: windows::identity(p)?,
        dir: m.is_dir(),
        len: m.len(),
        modified: m.modified()?,
    })
}
/// Revalidate a selected search result on a worker before using its path.
pub fn check_hit(entry: &FileEntry) -> io::Result<()> {
    let current = stamp(&entry.id.0)?;
    if entry.identity.is_some_and(|id| id != current.id)
        || entry.kind.is_directory() != current.dir
        || entry.size.is_some_and(|n| n != current.len)
        || entry.modified != Some(current.modified)
    {
        return Err(invalid("Search result changed. Search again"));
    }
    Ok(())
}
fn existing(p: &Path) -> io::Result<Option<Stamp>> {
    match stamp(p) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        other => other.map(Some),
    }
}
fn unchanged(p: &Path, s: &Stamp) -> io::Result<()> {
    if &stamp(p)? != s {
        return Err(invalid("Item changed during operation"));
    }
    Ok(())
}
fn alternate(p: &Path) -> io::Result<PathBuf> {
    for n in 2..100_002 {
        let mut name = p
            .file_stem()
            .ok_or_else(|| invalid("Missing name"))?
            .to_owned();
        name.push(format!(" ({n})"));
        if let Some(ext) = p.extension() {
            name.push(".");
            name.push(ext)
        }
        let path = p.with_file_name(name);
        if existing(&path)?.is_none() {
            return Ok(path);
        }
    }
    Err(invalid("No free name"))
}
fn context(op: &'static str, p: &Path, e: io::Error) -> OperationError {
    OperationError::new(op, Some(p.to_owned()), e)
}
impl Task<'_> {
    fn prepare(
        &self,
        snapshot: &SelectionSnapshot,
    ) -> Result<std::collections::BTreeSet<PathBuf>, OperationError> {
        let mut paths = std::collections::BTreeSet::new();
        for (i, entry) in snapshot.entries().enumerate() {
            let path = &entry.id.0;
            if snapshot.requires_validation() {
                check_hit(entry).map_err(|e| context("Validate result", path, e))?;
            }
            if i % 128 == 0 {
                self.check().map_err(|e| context("Prepare", path, e))?;
            }
            paths.insert(path.to_owned());
        }
        Ok(paths)
    }
    pub fn execute(&mut self, op: FileOperation) -> Result<(), OperationError> {
        use FileOperation::*;
        self.check()
            .map_err(|e| OperationError::new("Start", None, e))?;
        self.result.progress.total = 1;
        match op {
            Archive(job) => return self.archive_job(*job),
            BatchRename(plan) => return self.batch_rename(&plan),
            PackZip(snapshot) => return self.zip_job(snapshot, false),
            UnpackZip(snapshot) => return self.zip_job(snapshot, true),
            Retry(expected) => {
                let p = &expected.source;
                let result = (|| {
                    guard(p)?;
                    let dest = expected
                        .parent
                        .join(p.file_name().ok_or_else(|| invalid("Missing name"))?);
                    guard(&dest)?;
                    let original = Stamp {
                        id: expected.identity,
                        len: expected.len,
                        modified: expected.modified,
                        dir: false,
                    };
                    unchanged(p, &original)?;
                    self.result.progress.size = Some(original.len);
                    self.transfer(p, &dest, false, 0, &mut vec![], Some(&original))
                })();
                if self.result.progress.skipped > 0 {
                    self.result.skipped_paths.push(p.clone())
                }
                self.record(p, "Retry copy", result);
                return Ok(());
            }
            Clipboard(snapshot, mode) => {
                let paths = Arc::new(self.prepare(&snapshot)?);
                self.result.progress.total = paths.len();

                let board = ClipboardState { paths, mode };
                if let Some(owner) = self.owner {
                    self.result.clipboard_version =
                        windows::clipboard::publish(owner, &board, self.version)
                            .map_err(|e| OperationError::new("Copy to clipboard", None, e))?;
                }
                self.result.progress.items = board.paths.len();
                self.result.clipboard = Some(board);
                return Ok(());
            }
            Create {
                parent,
                name,
                directory,
            } => {
                let path = parent.join(&name);
                name_ok(&name)
                    .and_then(|_| guard(&path))
                    .and_then(|_| {
                        if directory {
                            fs::create_dir(&path)
                        } else {
                            File::create_new(&path).map(drop)
                        }
                    })
                    .map_err(|e| context("Create", &path, e))?;
                self.result.effects.push(path.clone());
                self.result.select = Some(path)
            }
            RenameHit(hit, name) => {
                check_hit(&hit).map_err(|e| context("Validate rename", &hit.id.0, e))?;
                return self.execute(Rename(hit.id.0.clone(), name));
            }
            OpenHit(hit) => {
                check_hit(&hit).map_err(|e| context("Validate open", &hit.id.0, e))?;
                return self.execute(Open(hit.id.0.clone()));
            }
            CopyPaths(snapshot) => {
                let owner = self.owner.ok_or_else(|| {
                    OperationError::new(
                        "Clipboard unavailable",
                        None,
                        io::ErrorKind::Unsupported.into(),
                    )
                })?;
                windows::clipboard::publish_paths(owner, snapshot, self.version)
                    .map_err(|e| OperationError::new("Copy paths", None, e))?;
            }
            Rename(src, name) => {
                name_ok(&name).map_err(|e| context("Rename", &src, e))?;
                let dest = src.with_file_name(&name);
                protect(&src)
                    .and_then(|_| stamp(&src))
                    .and_then(|_| windows::rename(&src, &dest, false))
                    .map_err(|e| context("Rename", &src, e))?;
                self.result.effects.extend([src, dest.clone()]);
                self.result.select = Some(dest)
            }
            Open(path) => guard(&path)
                .and_then(|_| stamp(&path))
                .and_then(|_| windows::shell(&path, false))
                .map_err(|e| context("Open", &path, e))?,
            Delete(snapshot, mode) => {
                let paths = self.prepare(&snapshot)?;
                self.result.progress.total = paths.len();
                for p in paths {
                    if self.check().is_err() {
                        break;
                    }
                    let r = protect(&p).and_then(|_| self.erase(&p, mode));
                    self.record(&p, "Delete", r);
                }
                return Ok(());
            }
            Transfer(snapshot, mode, parent) => {
                let board = ClipboardState {
                    mode,
                    paths: Arc::new(self.prepare(&snapshot)?),
                };
                let outcome = self.execute(Paste(board, parent));
                self.result.clipboard = None;
                return outcome;
            }
            PasteSystem(parent, version) => {
                let owner = self.owner.ok_or_else(|| {
                    OperationError::new(
                        "Clipboard unavailable",
                        None,
                        io::ErrorKind::Unsupported.into(),
                    )
                })?;
                let (board, version) = windows::clipboard::read(owner, version)
                    .map_err(|e| OperationError::new("Read clipboard", None, e))?;
                let count = board.paths.len();
                self.execute(Paste(board, parent))?;
                if let Some(left) = &self.result.clipboard
                    && left.mode == ClipboardMode::Cut
                    && left.paths.len() < count
                {
                    self.result.clipboard_version =
                        windows::clipboard::publish(owner, left, Some(version)).map_err(|e| {
                            OperationError::new("Update clipboard after move", None, e)
                        })?;
                }
                return Ok(());
            }
            Paste(board, parent) => {
                let moving = board.mode == ClipboardMode::Cut;
                self.result.progress.total = board.paths.len();
                let mut moved = vec![];
                if !moving && board.paths.len() > 1 && board.paths.len() <= 4096 {
                    let mut sum = Some(0u64);
                    for path in board.paths.iter() {
                        if self.check().is_err() {
                            return Ok(());
                        }
                        sum = sum.and_then(|n| {
                            guard(path).ok()?;
                            let s = stamp(path).ok()?;
                            if s.dir { None } else { n.checked_add(s.len) }
                        });
                        if sum.is_none() {
                            break;
                        }
                    }
                    self.result.progress.size = sum;
                }
                for p in board.paths.iter() {
                    if self.check().is_err() {
                        break;
                    }
                    let skipped = self.result.progress.skipped;
                    let mut retry = None;
                    let before = self.result.effects.len();
                    let r = (if moving { protect(p) } else { guard(p) }).and_then(|_| {
                        let dest =
                            parent.join(p.file_name().ok_or_else(|| invalid("Missing name"))?);
                        let s = stamp(p)?;
                        if !moving && !s.dir {
                            retry = Some(RetryCopy {
                                source: p.clone(),
                                parent: parent.clone(),
                                identity: s.id,
                                len: s.len,
                                modified: s.modified,
                            });
                        }
                        guard(&dest)?;
                        if s.dir {
                            for a in fs::canonicalize(&parent)?.ancestors() {
                                if windows::identity(a)? == s.id {
                                    return Err(invalid("Destination inside source"));
                                }
                            }
                        } else if board.paths.len() == 1 {
                            self.result.progress.size = Some(s.len)
                        }
                        if s.dir {
                            let bytes = self.measure_tree(p, 0, &mut 0)?;
                            if board.paths.len() == 1 {
                                self.result.progress.size = bytes;
                            }
                        }
                        let mut removals = Vec::new();
                        self.transfer(p, &dest, moving, 0, &mut removals, Some(&s))?;
                        if moving && self.result.progress.skipped == skipped {
                            self.finish_move(removals)?
                        }
                        Ok(())
                    });
                    if self.result.progress.skipped > skipped {
                        self.result.progress.skipped = skipped + usize::from(r.is_ok());
                        if r.is_ok() {
                            self.result.skipped_paths.push(p.clone());
                        }
                    }
                    if r.is_err()
                        && !self.cancelled()
                        && before == self.result.effects.len()
                        && self.result.retries.len() < 32
                        && let Some(spec) = retry
                    {
                        self.result.retries.push(spec)
                    }
                    if moving && r.is_ok() && skipped == self.result.progress.skipped {
                        moved.push(p.clone())
                    }
                    self.record(p, if moving { "Move" } else { "Copy" }, r)
                }
                if moving {
                    self.result.clipboard = Some(board.remaining(&moved))
                }
                return Ok(());
            }
        }
        self.result.progress.items = 1;
        Ok(())
    }
    fn record(&mut self, path: &Path, action: &'static str, r: io::Result<()>) {
        let start = self
            .result
            .outcomes
            .last()
            .map(|v| (v.effects.end, v.errors.end))
            .unwrap_or_default();
        let status = match r {
            Ok(()) if self.result.skipped_paths.last().is_some_and(|p| p == path) => {
                ItemStatus::Skipped
            }
            Ok(()) => ItemStatus::Succeeded,
            Err(_) if self.cancelled() => ItemStatus::Cancelled,
            Err(e) => {
                self.result.progress.failed += 1;
                self.result.progress.size = None;
                self.result.errors.push(context(action, path, e));
                ItemStatus::Failed
            }
        };
        if status != ItemStatus::Cancelled {
            self.result.progress.items += 1;
        }
        self.result.outcomes.push(ItemOutcome {
            source: path.to_owned(),
            status,
            effects: start.0..self.result.effects.len(),
            errors: start.1..self.result.errors.len(),
        });
        self.publish(false)
    }
    fn measure_tree(
        &self,
        path: &Path,
        depth: usize,
        count: &mut usize,
    ) -> io::Result<Option<u64>> {
        self.check()?;
        guard(path)?;
        if depth > 256 || *count >= 1_000_000 {
            return Err(invalid("Preparation limit exceeded"));
        }
        *count += 1;
        let s = stamp(path)?;
        if !s.dir {
            return Ok(Some(s.len));
        }
        let mut sum = Some(0u64);
        for child in fs::read_dir(path)? {
            let n = self.measure_tree(&child?.path(), depth + 1, count)?;
            sum = sum.zip(n).and_then(|(a, b)| a.checked_add(b));
        }
        Ok(sum)
    }
    fn walk(&self, p: &Path, depth: usize, list: &mut Vec<(PathBuf, Stamp)>) -> io::Result<()> {
        self.check()?;
        guard(p)?;
        if depth > 256 {
            return Err(invalid("Directory nesting limit"));
        }
        let s = stamp(p)?;
        if s.dir {
            for child in fs::read_dir(p)? {
                self.walk(&child?.path(), depth + 1, list)?
            }
        }
        if list.len() >= 1_000_000 {
            return Err(invalid("Preparation limit exceeded"));
        }
        list.push((p.to_owned(), s));
        Ok(())
    }
    fn erase(&mut self, p: &Path, mode: DeleteMode) -> io::Result<()> {
        let mut list = vec![];
        self.walk(p, 0, &mut list)?;
        self.check()?;
        for (path, _) in &list {
            self.check()?;
            writable(path)?
        }
        if mode == DeleteMode::Recycle {
            if let Some((_, s)) = list.last() {
                unchanged(p, s)?
            }
            windows::shell(p, true)?;
            self.result.effects.push(p.to_owned())
        } else {
            for (item, s) in list {
                self.check()?;
                guard(&item)?;
                if s.dir {
                    if stamp(&item)?.id != s.id {
                        return Err(invalid("Directory replaced"));
                    }
                    fs::remove_dir(&item)?
                } else {
                    unchanged(&item, &s)?;
                    writable(&item)?;
                    fs::remove_file(&item)?
                }
                self.result.effects.push(item)
            }
        }
        Ok(())
    }
}
impl Task<'_> {
    // Cross-volume moves and merges retain the entire source until all
    // copies in this selection root have succeeded and been revalidated.
    fn finish_move(&mut self, removals: Vec<Removal>) -> io::Result<()> {
        for item in &removals {
            self.check()?;
            unchanged(&item.src, &item.source)?;
            unchanged(&item.dest, &item.copied)?;
            writable(&item.src)?;
        }
        for item in removals {
            self.check()?;
            guard(&item.src)?;
            guard(&item.dest)?;
            unchanged(&item.dest, &item.copied)?;
            if item.source.dir {
                if stamp(&item.src)?.id != item.source.id {
                    return Err(invalid("Source directory changed"));
                }
                fs::remove_dir(&item.src)?;
            } else {
                unchanged(&item.src, &item.source)?;
                writable(&item.src)?;
                fs::remove_file(&item.src)?;
            }
            self.result.effects.push(item.src);
        }
        Ok(())
    }
    fn transfer(
        &mut self,
        src: &Path,
        target: &Path,
        moving: bool,
        depth: usize,
        removals: &mut Vec<Removal>,
        expected: Option<&Stamp>,
    ) -> io::Result<()> {
        self.check()?;
        if depth > 256 {
            return Err(invalid("Directory nesting limit"));
        }
        guard(src)?;
        guard(target)?;
        let s = stamp(src)?;
        if expected.is_some_and(|old| old != &s) {
            return Err(invalid("Source replaced"));
        }
        let mut dest = target.to_owned();
        let mut old = existing(target)?;
        if let Some(t) = &old {
            if moving && s.id == t.id {
                return Err(invalid("Same source and destination"));
            }
            let describe = |m: &Stamp| ConflictItem {
                directory: m.dir,
                size: m.len,
                modified: m.modified,
            };
            let decision = self.resolve(src.into(), dest.clone(), [describe(&s), describe(t)])?;
            self.check()?;
            unchanged(src, &s)?;
            unchanged(target, t)?;
            match decision {
                ConflictResolution::KeepBoth => {
                    dest = alternate(target)?;
                    old = None
                }
                ConflictResolution::Skip => {
                    self.result.progress.size = None;
                    self.result.progress.skipped += 1;
                    return Ok(());
                }
                ConflictResolution::Replace if s.dir != t.dir || s.id == t.id => {
                    return Err(invalid("Cannot replace same item or different types"));
                }
                ConflictResolution::Replace => {}
                ConflictResolution::Cancel => return Err(invalid("Cancelled")),
            }
        }
        if moving && depth == 0 && old.is_none() {
            self.check()?;
            unchanged(src, &s)?;
            match windows::rename(src, &dest, false) {
                Ok(()) => {
                    self.result.effects.extend([src.into(), dest]);
                    if depth == 0 {
                        self.result.progress.size = None;
                    }
                    return Ok(());
                }
                Err(e) if e.raw_os_error() == Some(17) => {}
                Err(e) => return Err(e),
            }
        }
        if s.dir {
            if old.is_none() {
                fs::create_dir(&dest)?;
                self.result.effects.push(dest.clone())
            }
            let id = stamp(&dest)?.id;
            for child in fs::read_dir(src)? {
                let child = child?;
                if stamp(&dest)?.id != id || stamp(src)?.id != s.id {
                    return Err(invalid("Directory changed"));
                }
                self.transfer(
                    &child.path(),
                    &dest.join(child.file_name()),
                    moving,
                    depth + 1,
                    removals,
                    None,
                )?;
            }
        } else {
            if moving {
                writable(src)?
            }
            if old.is_some() {
                writable(&dest)?
            }
            self.copy_file(src, &dest, &s, old.as_ref())?;
        }
        if moving {
            let copied = stamp(&dest)?;
            if !s.dir && copied.len != s.len {
                return Err(invalid("Destination size changed"));
            }
            if removals.len() >= 1_000_000 {
                return Err(invalid("Move limit exceeded"));
            }
            removals.push(Removal {
                src: src.to_owned(),
                source: s,
                dest,
                copied,
            });
        }
        Ok(())
    }

    fn copy_file(
        &mut self,
        src: &Path,
        dest: &Path,
        s: &Stamp,
        old: Option<&Stamp>,
    ) -> io::Result<()> {
        let mut input = File::options().read(true).share_mode(1).open(src)?;
        unchanged(src, s)?;
        let temp = dest.with_file_name(format!(
            ".anova-{}-{}.tmp",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let mut output = File::options()
            .write(true)
            .create_new(true)
            .share_mode(0)
            .open(&temp)?;
        let staged = windows::handle_identity(&output);
        let result = (|| {
            if let Err(error) = &staged {
                return Err(io::Error::other(error.to_string()));
            }
            let mut buf = vec![0u8; 1024 * 1024];
            loop {
                self.check()?;
                let n = input.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                output.write_all(&buf[..n])?;
                self.result.progress.bytes += n as u64;
                if self
                    .result
                    .progress
                    .size
                    .is_some_and(|n| self.result.progress.bytes > n)
                {
                    self.result.progress.size = None;
                }
                self.publish(false)
            }
            output.sync_all()?;
            if output.metadata()?.len() != s.len {
                return Err(io::Error::other("Length mismatch"));
            }
            drop(output);
            guard(dest)?;
            if Some(&stamp(&temp)?.id) != staged.as_ref().ok() {
                return Err(invalid("Staging file changed"));
            }
            self.check()?;
            unchanged(src, s)?;
            if let Some(previous) = old {
                unchanged(dest, previous)?
            }
            windows::rename(&temp, dest, old.is_some())?;
            self.result.effects.push(dest.into());
            Ok(())
        })();
        if result.is_err()
            && let Err(e) = (|| {
                guard(&temp)?;
                if Some(&stamp(&temp)?.id) != staged.as_ref().ok() {
                    return Err(invalid("Staging identity lost"));
                }
                fs::remove_file(&temp)
            })()
        {
            self.result.effects.push(temp.clone());
            self.result
                .errors
                .push(context("Remove staging file", &temp, e))
        }
        result
    }
}
#[cfg(windows)]
pub mod tools;
