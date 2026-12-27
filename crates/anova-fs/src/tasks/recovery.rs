//! Outstanding writes are evidence for a human reviewer. Never use the
//! contents of a recovery record to authorize a filesystem operation.
use super::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::Read,
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
    },
    path::Path,
    time::SystemTime,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT,
};

const CAPACITY: usize = 12;
const LIMIT: usize = 8 * 1024 * 1024;

#[derive(Clone, Copy, Serialize, Deserialize)]
pub(crate) enum Action {
    Create,
    Transfer,
    Rename,
    Batch,
    Archive,
    Extract,
    Delete,
    Export,
    RecycleDuplicate,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    id: u64,
    started: u64,
    action: Action,
    source: Option<Vec<u16>>,
    target: Option<Vec<u16>>,
    artifact: Option<Vec<u16>>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Ledger {
    version: u8,
    next: u64,
    pending: Vec<Record>,
}

#[derive(Default)]
pub struct RecoveryView {
    pub pending: usize,
    pub first: Option<RecoveryNotice>,
    pub error: Option<String>,
}

pub struct RecoveryNotice {
    pub id: u64,
    pub title: &'static str,
    pub guidance: &'static str,
    pub details: String,
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Invalid recovery.json. Preserve it for review",
    )
}

fn encode(path: &Path) -> io::Result<Vec<u16>> {
    let units: Vec<_> = path.as_os_str().encode_wide().take(32768).collect();
    check_path(&units)?;
    Ok(units)
}

fn check_path(path: &[u16]) -> io::Result<()> {
    if path.is_empty() || path.len() > 32767 || path.contains(&0) {
        return Err(invalid());
    }
    Ok(())
}

impl Record {
    fn notice(&self) -> RecoveryNotice {
        use Action::*;
        let (title, guidance) = match self.action {
            Create => (
                "Create",
                "Check whether the new item exists before creating another.",
            ),
            Transfer => (
                "Copy or move",
                "Compare all sources and destinations. Preserve .anova-* stages and backups.",
            ),
            Rename => (
                "Rename",
                "Check both names and verify the original file identity.",
            ),
            Batch => (
                "Batch rename",
                "Keep the .jsonl map and all stages. Match each file ID before restoring names.",
            ),
            Archive => (
                "Archive creation",
                "Keep all inputs. Verify the archive and all volumes before use.",
            ),
            Extract => (
                "Archive extraction",
                "Check published files and .anova-* stages against the source archive.",
            ),
            Delete => (
                "Removal",
                "Check the original location, Recycle Bin and backups. Do not repeat removal.",
            ),
            Export => (
                "Report export",
                "Check the report and any .anova-export-* backup before retrying.",
            ),
            RecycleDuplicate => (
                "Duplicate recycling",
                "Verify the keeper. Check the stage, original location and Recycle Bin.",
            ),
        };
        let mut details = format!(
            "{title} • Outcome unknown • Start time {} UTC (Unix seconds)",
            self.started
        );
        let labels = match self.action {
            RecycleDuplicate => ["Keeper", "Original", "Recycle stage"],
            Batch => ["Folder", "Folder", "Journal"],
            _ => ["Source sample", "Target", "Stage or backup"],
        };
        for (label, value) in labels
            .into_iter()
            .zip([&self.source, &self.target, &self.artifact])
        {
            if let Some(path) = value {
                // Diagnostic text only. Preserve the counted UTF-16 in the ledger.
                let text = String::from_utf16_lossy(path).replace(char::is_control, "�");
                details.push_str(&format!("\n{label} • {text}"));
            }
        }
        RecoveryNotice {
            id: self.id,
            title,
            guidance,
            details,
        }
    }
}

fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    let f = match File::options()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
    {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        other => other?,
    };
    if f.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(invalid());
    }
    let mut bytes = Vec::new();
    f.take((LIMIT + 1) as u64).read_to_end(&mut bytes)?;
    if bytes.len() > LIMIT {
        return Err(invalid());
    }
    Ok(Some(bytes))
}

struct Store {
    _lease: File,
    path: PathBuf,
    previous: Option<Vec<u8>>,
    ledger: Ledger,
    live: HashSet<u64>,
}
impl Store {
    fn open(root: &Path) -> io::Result<Self> {
        fs::create_dir_all(root)?;
        let lease = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(root.join("recovery.lock"))?;
        if lease.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(invalid());
        }
        let path = root.join("recovery.json");
        let previous = read(&path)?;
        let ledger = if let Some(data) = &previous {
            let ledger: Ledger = serde_json::from_slice(data).map_err(|_| invalid())?;
            if ledger.version != 1 || ledger.next == 0 || ledger.pending.len() > CAPACITY {
                return Err(invalid());
            }
            let mut last = 0;
            for row in &ledger.pending {
                if row.id <= last || row.id >= ledger.next {
                    return Err(invalid());
                }
                last = row.id;
                for path in [&row.source, &row.target, &row.artifact]
                    .into_iter()
                    .flatten()
                {
                    check_path(path)?;
                }
            }
            ledger
        } else {
            Ledger {
                version: 1,
                next: 1,
                pending: Vec::new(),
            }
        };
        Ok(Self {
            _lease: lease,
            path,
            previous,
            ledger,
            live: HashSet::new(),
        })
    }
    fn publish(&mut self, next: Ledger) -> io::Result<()> {
        let bytes = serde_json::to_vec(&next)?;
        if bytes.len() > LIMIT {
            return Err(invalid());
        }
        if read(&self.path)? != self.previous {
            return Err(io::Error::other(
                "recovery.json changed externally. Preserve it and restart",
            ));
        }
        Journal::publish(
            &self.path,
            &bytes,
            self.previous.is_some(),
            std::thread::sleep,
        )?;
        self.ledger = next;
        self.previous = Some(bytes);
        Ok(())
    }
    fn remove(&mut self, id: u64) -> io::Result<()> {
        if self.live.contains(&id) {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        let mut next = self.ledger.clone();
        next.pending.retain(|r| r.id != id);
        if next.pending.len() != self.ledger.pending.len() {
            self.publish(next)?;
        }
        Ok(())
    }
    fn view(&self) -> RecoveryView {
        let mut interrupted = self
            .ledger
            .pending
            .iter()
            .filter(|r| !self.live.contains(&r.id));
        RecoveryView {
            pending: self.ledger.pending.len() - self.live.len(),
            first: interrupted.next().map(Record::notice),
            error: None,
        }
    }
}

struct Inner {
    store: Mutex<io::Result<Store>>,
    updates: Sender<RecoveryView>,
}

/// Only clone this handle on the GUI thread. All methods can perform disk I/O.
#[derive(Clone, Default)]
pub struct Recovery(Option<Arc<Inner>>);

impl Recovery {
    pub(super) fn channel() -> (Self, Receiver<RecoveryView>) {
        let (updates, rx) = bounded(1);
        let store = Mutex::new(Err(io::ErrorKind::WouldBlock.into()));
        (Self(Some(Arc::new(Inner { store, updates }))), rx)
    }
    pub(super) fn load(&self, root: Option<&Path>) -> bool {
        let Some(inner) = &self.0 else { return true };
        let mut state = inner.store.lock().unwrap_or_else(|e| e.into_inner());
        *state = root
            .ok_or_else(|| io::Error::other("Application profile unavailable"))
            .and_then(Store::open);
        let view = match &*state {
            Ok(store) => store.view(),
            Err(error) => RecoveryView {
                error: Some(format!(
                    "Writes unavailable. Check profile access or close the other instance and restart. {error}"
                )),
                ..Default::default()
            },
        };
        let _ = inner.updates.force_send(view);
        state.is_ok()
    }
    fn change<T>(
        &self,
        notify: bool,
        f: impl FnOnce(&mut Store) -> io::Result<T>,
    ) -> io::Result<T> {
        let inner = self.0.as_ref().ok_or(io::ErrorKind::Unsupported)?;
        let mut state = inner
            .store
            .lock()
            .map_err(|_| io::Error::other("Restart after recovery failure"))?;
        let store = state
            .as_mut()
            .map_err(|e| io::Error::new(e.kind(), e.to_string()))?;
        let outcome = f(store);
        if notify || outcome.is_err() {
            let mut view = store.view();
            if let Err(e) = &outcome {
                view.error = Some(format!("Could not update recovery.json. {e}"));
            }
            let _ = inner.updates.force_send(view);
        }
        outcome
    }
    /// Explicit review only. The named data files are never opened.
    pub fn acknowledge(&self, id: u64) -> io::Result<()> {
        self.change(true, |store| store.remove(id))
    }
    pub(crate) fn begin(
        &self,
        action: Action,
        source: Option<&Path>,
        target: Option<&Path>,
        artifact: Option<&Path>,
    ) -> io::Result<Ticket> {
        if self.0.is_none() {
            return Ok(Ticket::default());
        }
        let id = self.change(false, |store| {
            if store.ledger.pending.len() >= CAPACITY {
                return Err(io::Error::other(
                    "Recovery log full. Review interrupted operations in Tasks",
                ));
            }
            let mut next = store.ledger.clone();
            let id = next.next;
            next.next = id.checked_add(1).ok_or_else(invalid)?;
            next.pending.push(Record {
                id,
                started: SystemTime::now()
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .map_err(io::Error::other)?
                    .as_secs(),
                action,
                source: source.map(encode).transpose()?,
                target: target.map(encode).transpose()?,
                artifact: artifact.map(encode).transpose()?,
            });
            store.publish(next)?;
            store.live.insert(id);
            Ok(id)
        })?;
        Ok(Ticket {
            recovery: self.clone(),
            id,
            retain: AtomicBool::new(false),
        })
    }
    pub(super) fn operation(&self, op: &FileOperation) -> io::Result<Ticket> {
        use FileOperation::*;
        let paths = match op {
            Open(..) | OpenHit(..) | CopyPaths(..) | Clipboard(..) => return Ok(Ticket::default()),
            Archive(job) => match job.as_ref() {
                ArchiveJob::Create {
                    sources,
                    destination,
                    ..
                } => (
                    Action::Archive,
                    sources.iter_paths().next(),
                    Some(destination.as_path()),
                ),
                ArchiveJob::Extract {
                    source,
                    destination,
                    ..
                } => (
                    Action::Extract,
                    Some(source.as_path()),
                    Some(destination.as_path()),
                ),
                ArchiveJob::Test { .. } => return Ok(Ticket::default()),
            },
            PackZip(s) | UnpackZip(s) => {
                let source = s.iter_paths().next();
                (
                    if matches!(op, PackZip(_)) {
                        Action::Archive
                    } else {
                        Action::Extract
                    },
                    source,
                    source.and_then(Path::parent),
                )
            }
            BatchRename(plan) => (Action::Batch, Some(plan.parent.as_path()), None),
            Create { parent, name, .. } => {
                return self.begin(Action::Create, None, Some(&parent.join(name)), None);
            }
            Rename(src, name) => {
                return self.begin(
                    Action::Rename,
                    Some(src),
                    Some(&src.with_file_name(name)),
                    None,
                );
            }
            RenameHit(hit, name) => {
                return self.begin(
                    Action::Rename,
                    Some(&hit.id.0),
                    Some(&hit.id.0.with_file_name(name)),
                    None,
                );
            }
            Transfer(_, _, parent) | Paste(_, parent) | PasteSystem(parent, _) => {
                (Action::Transfer, None, Some(parent.as_path()))
            }
            Retry(spec) => (
                Action::Transfer,
                Some(spec.source.as_path()),
                Some(spec.parent.as_path()),
            ),
            Delete(s, _) => (Action::Delete, s.iter_paths().next(), None),
        };
        self.begin(paths.0, paths.1, paths.2, None)
    }
}

#[derive(Default)]
pub(crate) struct Ticket {
    recovery: Recovery,
    id: u64,
    retain: AtomicBool,
}
impl Ticket {
    fn amend(&self, f: impl FnOnce(&mut Record) -> io::Result<()>) -> io::Result<()> {
        if self.id == 0 {
            return Ok(());
        }
        if self.retain.load(Ordering::Relaxed) {
            return Err(io::Error::other("Review previous backup first"));
        }
        self.recovery.change(false, |store| {
            let mut next = store.ledger.clone();
            let row = next
                .pending
                .iter_mut()
                .find(|r| r.id == self.id)
                .ok_or_else(invalid)?;
            f(row)?;
            store.publish(next)
        })
    }
    pub(crate) fn backup(&self, target: &Path, backup: &Path) -> io::Result<()> {
        self.amend(|row| {
            row.target = Some(encode(target)?);
            row.artifact = Some(encode(backup)?);
            Ok(())
        })
    }
    pub(crate) fn retain(&self) {
        self.retain.store(true, Ordering::Relaxed);
    }
}
impl Drop for Ticket {
    fn drop(&mut self) {
        if self.id == 0 {
            return;
        }
        let retain = self.retain.load(Ordering::Relaxed) || std::thread::panicking();
        // Only workers own tickets. Failure to publish a terminal transition
        // leaves a conservative review marker and notifies the current UI.
        let _ = self.recovery.change(true, |store| {
            store.live.remove(&self.id);
            if retain {
                Ok(())
            } else {
                store.remove(self.id)
            }
        });
    }
}

impl Task<'_> {
    pub(crate) fn record_backup(&self, target: &Path, backup: &Path) -> io::Result<()> {
        self.ticket.backup(target, backup)
    }
    pub(crate) fn retain_backup(&self) {
        self.ticket.retain();
    }
    pub(crate) fn record_source(&self, path: &Path) -> io::Result<()> {
        self.ticket.amend(|row| {
            row.source = Some(encode(path)?);
            Ok(())
        })
    }
}
