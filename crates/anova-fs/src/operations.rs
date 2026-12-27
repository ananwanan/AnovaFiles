pub mod batch;
mod mutation;
mod native;
mod zip_job;

use super::{tasks::Task, windows};
use anova_core::*;
use mutation::Parent;
use native::Mode;
pub(crate) use native::local;
use std::{
    collections::HashMap,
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
struct Destination<'a> {
    path: &'a Path,
    parent_id: (u32, u64),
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
    changed: i64,
}
impl Stamp {
    fn from_file(file: &File) -> io::Result<Self> {
        let m = file.metadata()?;
        if m.file_attributes() & 1024 != 0 || !(m.is_file() || m.is_dir()) {
            return Err(invalid("Links and reparse points are unsupported"));
        }
        Ok(Self {
            id: windows::handle_identity(file)?,
            dir: m.is_dir(),
            len: m.len(),
            modified: m.modified()?,
            changed: native::change_time(file)?,
        })
    }
}
fn stamp(p: &Path) -> io::Result<Stamp> {
    Stamp::from_file(&inspect_metadata(p)?)
}
fn inspect_metadata(p: &Path) -> io::Result<File> {
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
    };
    // Read identity and metadata from the same non-following handle.
    File::options()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(p)
}
/// Revalidate a selected search result on a worker before using its path.
pub fn check_hit(entry: &FileEntry) -> io::Result<()> {
    validate_hit(entry, &stamp(&entry.id.0)?)
}

fn validate_hit(entry: &FileEntry, current: &Stamp) -> io::Result<()> {
    if entry.identity.is_some_and(|id| id != current.id)
        || entry.kind.is_directory() != current.dir
        || entry.size.is_some_and(|n| n != current.len)
        || entry.modified != Some(current.modified)
    {
        return Err(invalid("Search result changed. Search again"));
    }
    Ok(())
}
// Selection preparation can precede an arbitrarily long conflict wait.
// Keep the actual entries for a second validation at each mutation.
fn checked_entries(snapshot: &SelectionSnapshot) -> HashMap<&Path, &FileEntry> {
    if snapshot.requires_validation() {
        snapshot
            .entries()
            .map(|e| (e.id.0.as_path(), e.as_ref()))
            .collect()
    } else {
        HashMap::new()
    }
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
                    let original = stamp(p)?;
                    if original.dir
                        || original.id != expected.identity
                        || original.len != expected.len
                        || original.modified != expected.modified
                    {
                        return Err(invalid("Retry source changed"));
                    }
                    self.result.progress.size = Some(original.len);
                    let target = Destination {
                        path: &dest,
                        parent_id: windows::identity(&expected.parent)?,
                    };
                    self.transfer(p, target, false, 0, &mut vec![], Some(&original))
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
                self.checked_clipboard = (self.owner.is_some() && snapshot.requires_validation())
                    .then_some((self.result.clipboard_version, snapshot));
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
                    .and_then(|_| Parent::pin(&path)?.create(&path, directory).map(drop))
                    .map_err(|e| context("Create", &path, e))?;
                self.result.effects.push(path.clone());
                self.result.select = Some(path)
            }
            RenameHit(hit, name) => {
                self.rename_item(&hit.id.0, name, Some(&hit))?;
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
            Rename(src, name) => self.rename_item(&src, name, None)?,
            Open(path) => guard(&path)
                .and_then(|_| stamp(&path))
                .and_then(|_| windows::shell(&path, false))
                .map_err(|e| context("Open", &path, e))?,
            Delete(snapshot, mode) => {
                let paths = self.prepare(&snapshot)?;
                let hits = checked_entries(&snapshot);
                self.result.progress.total = paths.len();
                for p in paths {
                    if self.check().is_err() {
                        break;
                    }
                    let r = protect(&p)
                        .and_then(|_| self.erase(&p, mode, hits.get(p.as_path()).copied()));
                    self.record(&p, "Delete", r);
                }
                return Ok(());
            }
            Transfer(snapshot, mode, parent) => {
                let board = ClipboardState {
                    mode,
                    paths: Arc::new(self.prepare(&snapshot)?),
                };
                let outcome = self.paste(board, parent, checked_entries(&snapshot));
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
                let selected = self
                    .checked_clipboard
                    .take()
                    .filter(|(sequence, _)| *sequence == version);
                let hits = selected
                    .as_ref()
                    .map(|(_, selection)| checked_entries(selection))
                    .unwrap_or_default();
                let outcome = self.paste(board, parent, hits);
                self.checked_clipboard = selected;
                outcome?;
                if let Some(left) = &self.result.clipboard
                    && left.mode == ClipboardMode::Cut
                    && left.paths.len() < count
                {
                    self.result.clipboard_version =
                        windows::clipboard::publish(owner, left, Some(version)).map_err(|e| {
                            OperationError::new("Update clipboard after move", None, e)
                        })?;
                    self.checked_clipboard = self
                        .checked_clipboard
                        .take()
                        .filter(|_| !left.paths.is_empty())
                        .map(|(_, selection)| (self.result.clipboard_version, selection));
                }
                return Ok(());
            }
            Paste(board, parent) => return self.paste(board, parent, HashMap::new()),
        }
        self.result.progress.items = 1;
        Ok(())
    }

    fn rename_item(
        &mut self,
        src: &Path,
        name: String,
        hit: Option<&FileEntry>,
    ) -> Result<(), OperationError> {
        let dest = src.with_file_name(&name);
        let work = || {
            name_ok(&name)?;
            protect(src)?;
            let expected = stamp(src)?;
            if let Some(entry) = hit {
                validate_hit(entry, &expected)?;
            }
            self.check()?;
            mutation::rename(src, &dest, &expected, &Parent::pin(&dest)?)
        };
        work().map_err(|e| context("Rename", src, e))?;
        self.result.effects.extend([src.into(), dest.clone()]);
        self.result.select = Some(dest);
        Ok(())
    }

    fn paste(
        &mut self,
        board: ClipboardState,
        parent: PathBuf,
        hits: HashMap<&Path, &FileEntry>,
    ) -> Result<(), OperationError> {
        if let Some(path) = board.paths.first() {
            self.record_source(path)
                .map_err(|e| context("Record transfer source", path, e))?;
        }
        let moving = board.mode == ClipboardMode::Cut;
        self.result.progress.total = board.paths.len();
        // Freeze the destination once for the whole job, including a failed
        // lookup. Record that failure per root after capturing safe retries.
        let parent_id = windows::identity(&parent);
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
                let dest = parent.join(p.file_name().ok_or_else(|| invalid("Missing name"))?);
                let s = stamp(p)?;
                if !hits.is_empty() {
                    let hit = hits
                        .get(p.as_path())
                        .ok_or_else(|| invalid("Search selection changed"))?;
                    validate_hit(hit, &s)?;
                }
                if !moving && !s.dir {
                    retry = Some(RetryCopy {
                        source: p.clone(),
                        parent: parent.clone(),
                        identity: s.id,
                        len: s.len,
                        modified: s.modified,
                    });
                }
                let parent_id = parent_id.as_ref().copied().map_err(|e| {
                    io::Error::new(
                        e.kind(),
                        format!("Check transfer destination {}: {e}", parent.display()),
                    )
                })?;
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
                    // A native rename preserves the entire object. Check
                    // copy and merge trees before creating any output.
                    let copying = !moving || s.id.0 != parent_id.0 || existing(&dest)?.is_some();
                    let bytes = self.measure_tree(p, 0, &mut 0, copying)?;
                    if board.paths.len() == 1 {
                        self.result.progress.size = bytes;
                    }
                }
                let mut removals = Vec::new();
                let target = Destination {
                    path: &dest,
                    parent_id,
                };
                self.transfer(p, target, moving, 0, &mut removals, Some(&s))?;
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
        copying: bool,
    ) -> io::Result<Option<u64>> {
        self.check()?;
        guard(path)?;
        if depth > 256 || *count >= 1_000_000 {
            return Err(invalid("Preparation limit exceeded"));
        }
        *count += 1;
        let handle = inspect_metadata(path)?;
        let s = Stamp::from_file(&handle)?;
        if copying {
            native::require_unnamed(&handle)?;
        }
        drop(handle);
        if !s.dir {
            return Ok(Some(s.len));
        }
        let mut sum = Some(0u64);
        for child in fs::read_dir(path)? {
            let n = self.measure_tree(&child?.path(), depth + 1, count, copying)?;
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
    fn erase(&mut self, p: &Path, mode: DeleteMode, hit: Option<&FileEntry>) -> io::Result<()> {
        let mut list = vec![];
        self.walk(p, 0, &mut list)?;
        let (_, root) = list
            .last()
            .ok_or_else(|| invalid("Missing deletion target"))?;
        if let Some(entry) = hit {
            validate_hit(entry, root)?;
        }
        self.check()?;
        for (path, _) in &list {
            self.check()?;
            writable(path)?
        }
        if mode == DeleteMode::Recycle {
            let parent = Parent::pin(p)?;
            let _verified = parent.checked(p, Mode::RecycleRead, root, false)?;
            self.check()?;
            windows::shell(p, true)?;
            self.result.effects.push(p.to_owned())
        } else {
            for (item, s) in list {
                self.check()?;
                mutation::discard(&item, &s)?;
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
            self.remove_after_copy(&item)?;
            self.result.effects.push(item.src);
        }
        Ok(())
    }
    fn transfer(
        &mut self,
        src: &Path,
        destination: Destination<'_>,
        moving: bool,
        depth: usize,
        removals: &mut Vec<Removal>,
        expected: Option<&Stamp>,
    ) -> io::Result<()> {
        self.check()?;
        if depth > 256 {
            return Err(invalid("Directory nesting limit"));
        }
        let target = destination.path;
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
        // The folder may have been swapped while a conflict dialog was
        // open. Pin and match it *after* the decision, through publication.
        let to = Parent::pin(&dest)?;
        if windows::handle_identity(to.root()?)? != destination.parent_id {
            return Err(invalid("Transfer destination replaced"));
        }
        if moving && depth == 0 && old.is_none() {
            self.check()?;
            unchanged(src, &s)?;
            match mutation::rename(src, &dest, &s, &to) {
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
        let published_id = if s.dir {
            let from = Parent::pin(src)?;
            let source = from.checked(src, Mode::Parent, &s, false)?;
            native::require_unnamed(&source)?;
            let folder = if let Some(previous) = &old {
                to.checked(&dest, Mode::Parent, previous, false)?
            } else {
                let handle = to.create(&dest, true)?;
                self.result.effects.push(dest.clone());
                handle
            };
            // At depth > 0 the caller already pins both parents. Retain
            // only the new pair of directory handles across recursion.
            if depth > 0 {
                drop(from);
                drop(to);
            }
            let id = windows::handle_identity(&folder)?;
            for child in fs::read_dir(src)? {
                let child = child?;
                if stamp(&dest)?.id != id || stamp(src)?.id != s.id {
                    return Err(invalid("Directory changed"));
                }
                self.transfer(
                    &child.path(),
                    Destination {
                        path: &dest.join(child.file_name()),
                        parent_id: id,
                    },
                    moving,
                    depth + 1,
                    removals,
                    None,
                )?;
            }
            id
        } else {
            if moving {
                writable(src)?
            }
            if old.is_some() {
                writable(&dest)?
            }
            self.copy_file(src, &dest, &s, old.as_ref(), &to)?
        };
        if moving {
            let copied = stamp(&dest)?;
            if copied.id != published_id || (!s.dir && copied.len != s.len) {
                return Err(invalid("Destination changed after publication"));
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
        to: &Parent,
    ) -> io::Result<(u32, u64)> {
        let from = Parent::pin(src)?;
        let mut input = from.checked(src, Mode::Source, s, false)?;
        native::require_unnamed(&input)?;
        let root = to.root()?;
        let name = mutation::name(dest)?;
        let temp = mutation::temporary_name()?;
        let mut output = native::relative(root, &temp, Mode::Stage)?;
        let result = (|| {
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
            self.check()?;
            if Stamp::from_file(&input)? != *s {
                return Err(invalid("Source changed while copying"));
            }
            native::require_unnamed(&input)?;
            let staged = windows::handle_identity(&output)?;
            let commit = || native::publish(&output, root, name);
            if let Some(previous) = old {
                let file = to.checked(dest, Mode::VerifiedMove, previous, false)?;
                self.publish_replacement(root, dest, &file, commit)?;
            } else {
                commit()?;
            }
            self.result.effects.push(dest.into());
            Ok(staged)
        })();
        if result.is_err()
            && let Err(e) = native::discard(&output)
        {
            let path = dest.with_file_name(temp);
            self.result
                .errors
                .push(context("Remove staging file", &path, e));
            self.result.effects.push(path);
        }
        result
    }
}
#[cfg(windows)]
pub mod tools;
