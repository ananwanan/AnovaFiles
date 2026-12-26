use crate::{FilesystemError, SelectionSnapshot};
use std::{collections::BTreeSet, path::PathBuf, sync::Arc};

pub type OperationError = FilesystemError;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TaskId(pub u64);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskState {
    Pending,
    Running,
    Paused,
    Waiting,
    Cancelling,
    Completed,
    Partial,
    Failed,
    Cancelled,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeleteMode {
    Recycle,
    PermanentConfirmed,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardMode {
    Copy,
    Cut,
}
#[derive(Clone)]
pub struct ClipboardState {
    pub mode: ClipboardMode,
    pub paths: Arc<BTreeSet<PathBuf>>,
}
impl ClipboardState {
    pub fn remaining(&self, moved: &[PathBuf]) -> Self {
        let mut next = self.clone();
        if self.mode == ClipboardMode::Cut && !moved.is_empty() {
            let paths = Arc::make_mut(&mut next.paths);
            for path in moved {
                paths.remove(path);
            }
        }
        next
    }
}
#[derive(Clone, Debug)]
pub struct RetryCopy {
    pub source: PathBuf,
    pub parent: PathBuf,
    pub identity: (u32, u64),
    pub len: u64,
    pub modified: std::time::SystemTime,
}
/// Retains the catalog's native identity until a worker has locked the inputs.
/// The callback must only be invoked on a worker. It is additional validation,
/// never authorization to trust member names or skip parsing the locked input.
pub type ArchiveGuard = Arc<dyn Fn() -> std::io::Result<()> + Send + Sync>;

pub struct Compression {
    /// Zero selects Store. Levels 1 through 9 select LZMA2 for 7z.
    pub level: u8,
    pub solid: bool,
    pub encrypt_headers: bool,
    pub volume_bytes: Option<u64>,
    /// A user-configured absolute path. None selects built-in 7z creation.
    pub rar_backend: Option<PathBuf>,
}

/// This type deliberately has no Debug or serialization support. Credentials
/// are scoped to a submitted operation and must stay out of history.
pub enum ArchiveJob {
    Create {
        sources: SelectionSnapshot,
        destination: PathBuf,
        options: Compression,
        password: Option<String>,
    },
    Extract {
        source: PathBuf,
        guard: ArchiveGuard,
        destination: PathBuf,
        /// Catalog node IDs, including implicit folders. None selects all.
        selected: Option<Arc<std::collections::HashSet<usize>>>,
        password: Option<String>,
    },
    Test {
        source: PathBuf,
        guard: ArchiveGuard,
        password: Option<String>,
    },
}

pub enum FileOperation {
    Archive(Box<ArchiveJob>),
    PackZip(SelectionSnapshot),
    BatchRename(Arc<crate::BatchPlan>),
    UnpackZip(SelectionSnapshot),
    Retry(RetryCopy),
    Create {
        parent: PathBuf,
        name: String,
        directory: bool,
    },
    Rename(PathBuf, String),
    RenameHit(Arc<crate::FileEntry>, String),
    OpenHit(Arc<crate::FileEntry>),
    CopyPaths(SelectionSnapshot),
    Clipboard(SelectionSnapshot, ClipboardMode),
    Transfer(SelectionSnapshot, ClipboardMode, PathBuf),
    Paste(ClipboardState, PathBuf),
    PasteSystem(PathBuf, u32),
    Delete(SelectionSnapshot, DeleteMode),
    Open(PathBuf),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictResolution {
    Replace,
    Skip,
    KeepBoth,
    Cancel,
}
#[derive(Clone, Copy)]
pub struct ConflictPolicy {
    pub resolution: ConflictResolution,
    pub all: bool,
}
#[derive(Default, Clone, Debug)]
pub struct TaskProgress {
    pub current: Option<PathBuf>,
    pub restored: usize,
    pub items: usize,
    pub failed: usize,
    pub elapsed: std::time::Duration,
    pub total: usize,
    pub bytes: u64,
    pub size: Option<u64>,
    pub skipped: usize,
}
pub struct ConflictItem {
    pub directory: bool,
    pub size: u64,
    pub modified: std::time::SystemTime,
}
impl TaskProgress {
    pub fn speed(&self) -> Option<f64> {
        (self.bytes > 0 && !self.elapsed.is_zero())
            .then(|| self.bytes as f64 / self.elapsed.as_secs_f64())
    }
    pub fn eta(&self) -> Option<f64> {
        Some(self.size?.checked_sub(self.bytes)? as f64 / self.speed()?)
    }
    pub fn succeeded(&self) -> usize {
        self.items
            .saturating_sub(self.failed + self.skipped + self.restored)
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemStatus {
    Succeeded,
    Skipped,
    Failed,
    Cancelled,
}
#[derive(Debug)]
pub struct ItemOutcome {
    pub source: PathBuf,
    pub status: ItemStatus,
    pub effects: std::ops::Range<usize>,
    pub errors: std::ops::Range<usize>,
}
pub struct TaskResult {
    pub outcomes: Vec<ItemOutcome>,
    pub retries: Vec<RetryCopy>,
    pub skipped_paths: Vec<PathBuf>,
    pub state: TaskState,
    pub progress: TaskProgress,
    pub affected: BTreeSet<PathBuf>,
    pub effects: Vec<PathBuf>,
    pub errors: Vec<OperationError>,
    pub select: Option<PathBuf>,
    pub undo_batch: Option<Arc<crate::BatchPlan>>,
    pub clipboard_version: u32,
    pub clipboard: Option<ClipboardState>,
}

impl TaskResult {
    pub fn affects(&self, location: Option<&crate::Location>) -> bool {
        location.is_some_and(|l| self.affected.contains(&l.0))
    }
}
