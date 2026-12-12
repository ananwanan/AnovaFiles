use crate::{FilesystemError, SelectionSnapshot};
use std::{collections::BTreeSet, path::PathBuf, sync::Arc};

pub type OperationError = FilesystemError;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TaskId(pub u64);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskState {
    Pending,
    Running,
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
pub enum FileOperation {
    Create {
        parent: PathBuf,
        name: String,
        directory: bool,
    },
    Rename(PathBuf, String),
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
    pub items: usize,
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
pub struct TaskResult {
    pub state: TaskState,
    pub progress: TaskProgress,
    pub affected: BTreeSet<PathBuf>,
    pub effects: Vec<PathBuf>,
    pub errors: Vec<OperationError>,
    pub select: Option<PathBuf>,
    pub clipboard: Option<ClipboardState>,
}

impl TaskResult {
    pub fn affects(&self, location: Option<&crate::Location>) -> bool {
        location.is_some_and(|l| self.affected.contains(&l.0))
    }
}
