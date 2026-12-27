mod recovery;
use crate::journal::Journal;
use anova_core::*;
pub(crate) use recovery::Action as RecoveryAction;
pub use recovery::{Recovery, RecoveryNotice, RecoveryView};
use std::sync::atomic::{AtomicBool, Ordering};
type Archive = Arc<Mutex<(VecDeque<String>, bool)>>;
fn kind(op: &FileOperation) -> &'static str {
    use FileOperation::*;
    match op {
        Archive(job) => match job.as_ref() {
            ArchiveJob::Create { options, .. } if options.rar_backend.is_some() => "Create RAR",
            ArchiveJob::Create { .. } => "Create 7z",
            ArchiveJob::Extract { .. } => "Extract archive",
            ArchiveJob::Test { .. } => "Test archive",
        },
        BatchRename(plan) if plan.undo => "Undo batch rename",
        BatchRename(_) => "Batch rename",
        PackZip(_) => "Create ZIP",
        UnpackZip(_) => "Extract ZIP",
        Retry(_) => "Retry copy",
        Create { .. } => "Create",
        CopyPaths(..) => "Copy paths",
        OpenHit(..) => "Open",
        RenameHit(..) | Rename(..) => "Rename",
        Clipboard(..) => "Clipboard",
        Transfer(_, ClipboardMode::Copy, _) => "Copy",
        Transfer(..) => "Move",
        Paste(..) | PasteSystem(..) => "Paste",
        Delete(_, DeleteMode::Recycle) => "Recycle",
        Delete(..) => "Delete",
        Open(_) => "Open",
    }
}

use async_channel::{Receiver, Sender, bounded};
use std::{
    collections::VecDeque,
    io,
    path::PathBuf,
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant},
};

#[derive(Clone)]
pub struct Cancel(Arc<Control>);
struct Control {
    state: Mutex<TaskState>,
    wake: Condvar,
    pause: bool,
}
impl Cancel {
    fn new(pause: bool) -> Self {
        Self(Arc::new(Control {
            state: Mutex::new(TaskState::Pending),
            wake: Condvar::new(),
            pause,
        }))
    }
    fn lock(&self) -> std::sync::MutexGuard<'_, TaskState> {
        self.0.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn state(&self) -> TaskState {
        *self.lock()
    }
    pub fn request(&self) {
        let mut state = self.lock();
        if matches!(
            *state,
            TaskState::Pending | TaskState::Running | TaskState::Paused | TaskState::Waiting
        ) {
            *state = TaskState::Cancelling;
            self.0.wake.notify_all()
        }
    }
    pub fn requested(&self) -> bool {
        matches!(self.state(), TaskState::Cancelling | TaskState::Cancelled)
    }
    pub fn pausable(&self) -> bool {
        self.0.pause
    }
    pub fn pause(&self) {
        if self.pausable() {
            self.transition(TaskState::Running, TaskState::Paused)
        }
    }
    pub fn resume(&self) {
        self.transition(TaskState::Paused, TaskState::Running)
    }
    fn transition(&self, from: TaskState, to: TaskState) {
        let mut s = self.lock();
        if *s == from {
            *s = to;
            self.0.wake.notify_all()
        }
    }
}
pub struct Conflict {
    pub source: PathBuf,
    pub target: PathBuf,
    pub details: [ConflictItem; 2],
    pub reply: Sender<ConflictPolicy>,
}
pub enum Message {
    Progress(TaskProgress),
    Conflict(Conflict),
    Finished(TaskResult),
}
pub struct TaskEvent(pub TaskId, pub Message);
struct Job(TaskId, Cancel, FileOperation, Option<u32>);
pub struct Operations {
    pub recovery: Recovery,
    pub review: Receiver<RecoveryView>,
    tools: Sender<(u64, String, bool)>,
    native: bool,
    archive: Archive,
    clear: Arc<AtomicBool>,
    queue: Arc<Mutex<VecDeque<Job>>>,
    wake: Sender<()>,
    events: Sender<TaskEvent>,
    active: Arc<Mutex<Option<Cancel>>>,
    next: u64,
    closed: Cancel,
}
impl Drop for Operations {
    fn drop(&mut self) {
        self.closed.request();
        self.wake.close();

        if let Some(c) = self
            .active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            c.request()
        }
        for job in self.queue.lock().unwrap_or_else(|e| e.into_inner()).iter() {
            job.1.request()
        }
    }
}
impl Operations {
    pub fn begin_tool(&mut self, label: &'static str) -> io::Result<TaskId> {
        if self.tools.len() >= 28 {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        self.next += 1;
        let id = TaskId(self.next);
        self.tools
            .try_send((id.0, label.into(), false))
            .map_err(|_| io::ErrorKind::BrokenPipe)?;
        let _ = self.wake.try_send(());
        Ok(id)
    }
    pub fn finish_tool(
        &self,
        id: TaskId,
        label: &'static str,
        state: TaskState,
        items: usize,
        elapsed: Duration,
        metrics: &crate::tools::Measurements,
    ) {
        let mut row = format!(
            "{label} {state:?} | {items} rows | {:.2}s",
            elapsed.as_secs_f64()
        );
        let files = metrics.discovered_files.load(Ordering::Relaxed);
        let dirs = metrics.discovered_dirs.load(Ordering::Relaxed);
        let hashed = metrics.hashed.load(Ordering::Relaxed);
        let bytes = metrics
            .hashed_bytes
            .load(Ordering::Relaxed)
            .saturating_add(metrics.compared_bytes.load(Ordering::Relaxed));
        if files + dirs > 0 {
            row.push_str(&format!(" | {files} files, {dirs} folders"));
        }
        if hashed > 0 || bytes > 0 {
            row.push_str(&format!(" | {hashed} hashed, {bytes} B read"));
        }

        let _ = self.tools.try_send((id.0, row, true));
        let _ = self.wake.try_send(());
    }
    pub fn history(&self) -> (VecDeque<String>, bool) {
        self.archive
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
    pub fn clear_history(&self) {
        self.clear.store(true, Ordering::Release);
        let _ = self.wake.try_send(());
    }
    /// Explicit headless entry point for isolated callers without a desktop profile.
    pub fn spawn() -> io::Result<(Self, Receiver<TaskEvent>)> {
        Self::start(None)
    }
    pub fn with_owner(owner: Option<isize>) -> io::Result<(Self, Receiver<TaskEvent>)> {
        if owner.is_none_or(|hwnd| hwnd == 0) {
            return Err(io::Error::other(
                "File operations unavailable without a window for recovery.",
            ));
        }
        Self::start(owner)
    }
    fn start(owner: Option<isize>) -> io::Result<(Self, Receiver<TaskEvent>)> {
        let (wake, rx) = bounded(1);
        let (tools, updates) = bounded(32);
        let queue = Arc::new(Mutex::new(VecDeque::new()));
        let jobs = queue.clone();
        let active = Arc::new(Mutex::new(None));
        let current = active.clone();
        let (events, out) = bounded(16);
        let closed = Cancel::new(false);
        let stop = closed.clone();
        let sender = events.clone();
        let archive = Archive::default();
        let view = archive.clone();
        let clear = Arc::new(AtomicBool::new(false));
        let reset = clear.clone();
        let (recovery, review) = Recovery::channel();
        let writes = recovery.clone();
        std::thread::Builder::new()
            .name("file-operations".into())
            .spawn(move || {
                let path = owner.and_then(|_| Journal::path().ok());
                let authorized = owner.is_none()
                    || writes.load(path.as_deref().and_then(|p| p.parent()));
                let path = path.filter(|_| authorized);
                let mut journal = path.as_deref().map(Journal::read).transpose();
                let update = |log: &mut io::Result<Option<Journal>>, save: bool| {
                    let (rows, failed) = match (log, path.as_deref()) {
                        (Ok(Some(j)), Some(p)) => (j.rows(), save && j.save(p).is_err()),
                        _ => (VecDeque::new(), owner.is_some()),
                    };
                    *view.lock().unwrap_or_else(|e| e.into_inner()) = (rows, failed);
                };
                update(&mut journal, false);
                // One bounded search snapshot, tied to our exact clipboard sequence.
                let mut checked_clipboard = None;
                while rx.recv_blocking().is_ok() {
                    if reset.swap(false, Ordering::AcqRel) {
                        match &mut journal {
                            Ok(Some(j)) => j.clear_rows(),
                            Err(_) => journal = path.as_deref().map(Journal::reset).transpose(),
                            _ => {}
                        }
                        update(&mut journal, true);
                    }

                    loop {
                        while let Ok((id, row, done)) = updates.try_recv() {
                            if let Ok(Some(j)) = &mut journal {
                                j.tool(id, row, done);
                                update(&mut journal, true)
                            }
                        }
                        let Some(Job(id, cancel, op, version)) =
                            jobs.lock().unwrap_or_else(|e| e.into_inner()).pop_front()
                        else {
                            break;
                        };
                        *current.lock().unwrap_or_else(|e| e.into_inner()) = Some(cancel.clone());
                        cancel.transition(TaskState::Pending, TaskState::Running);

                        let mut task = Task::new(owner, version, id, cancel, stop.clone(), &events);
                        task.checked_clipboard = checked_clipboard.take();
                        let name = kind(&op);
                        if let Ok(Some(j)) = &mut journal {
                            j.start(name);
                            update(&mut journal, true)
                        }
                        task.publish(true);
                        let ticket = if owner.is_some() {
                            writes.operation(&op)
                        } else {
                            Ok(recovery::Ticket::default())
                        };
                        let status = match ticket {
                            Ok(ticket) => {
                                task.ticket = ticket;
                                task.execute(op)
                            }
                            Err(e) => {
                                task.result.progress.total = 1;
                                Err(OperationError::new("Save recovery record before writing", None, e))
                            }
                        };
                        if let Err(e) = status
                            && !task.cancel.requested()
                        {
                            if task.result.progress.items == 0 {
                                task.result.progress.failed = task.result.progress.total;
                                task.result.progress.items = task.result.progress.total;
                            }
                            task.result.errors.push(e)
                        }
                        checked_clipboard = task.checked_clipboard.take();
                        let r = &mut task.result;
                        r.affected.extend(
                            r.effects
                                .iter()
                                .filter_map(|path| path.parent().map(PathBuf::from)),
                        );
                        r.progress.elapsed = task.started.elapsed();
                        let mut state = task.cancel.lock();
                        r.state = if (*state == TaskState::Cancelling || stop.requested())
                            && r.effects.is_empty()
                        {
                            TaskState::Cancelled
                        } else if *state == TaskState::Cancelling
                            && r.progress.items < r.progress.total
                        {
                            TaskState::Partial
                        } else if r.errors.is_empty() && r.progress.skipped == 0 {
                            TaskState::Completed
                        } else if r.effects.is_empty() && !r.errors.is_empty() {
                            TaskState::Failed
                        } else {
                            TaskState::Partial
                        };
                        *state = r.state;
                        drop(state);
                        if let Ok(Some(j)) = &mut journal {
                            let p = &r.progress;
                            let recovery = if p.restored > 0 {
                                format!(" / {} restored", p.restored)
                            } else {
                                String::new()
                            };
                            j.finish(format!(
                                "{name} {:?} | {} OK / {} skipped / {} failed{recovery} | {} B | {:.2}s",
                                r.state,
                                p.succeeded(),
                                p.skipped,
                                p.failed,
                                p.bytes,
                                p.elapsed.as_secs_f64()
                            ));
                            update(&mut journal, true);
                        }
                        drop(task.ticket);
                        *current.lock().unwrap_or_else(|e| e.into_inner()) = None;
                        if events
                            .send_blocking(TaskEvent(id, Message::Finished(task.result)))
                            .is_err()
                        {
                            stop.request()
                        }
                    }
                }
            })?;
        Ok((
            Self {
                recovery,
                review,
                tools,
                native: owner.is_some(),
                archive,
                clear,
                queue,
                wake,
                events: sender,
                active,
                next: 0,
                closed,
            },
            out,
        ))
    }
    pub fn submit(&mut self, op: FileOperation) -> io::Result<(TaskId, Cancel)> {
        self.next += 1;
        let id = TaskId(self.next);
        let cancel = Cancel::new(matches!(
            op,
            FileOperation::Paste(..)
                | FileOperation::Transfer(..)
                | FileOperation::PasteSystem(..)
                | FileOperation::Retry(_)
        ));
        let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        if queue.len() >= 8 {
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "Operation queue full",
            ));
        }
        if self.wake.is_closed() || self.events.is_closed() {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        let version = if self.native
            && matches!(
                op,
                FileOperation::Clipboard(..) | FileOperation::CopyPaths(..)
            ) {
            Some(crate::sequence())
        } else {
            None
        };
        queue.push_back(Job(id, cancel.clone(), op, version));
        let _ = self.wake.try_send(());
        Ok((id, cancel))
    }
    pub fn remove(&self, id: TaskId) -> bool {
        let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(index) = queue.iter().position(|j| j.0 == id) {
            let c = queue[index].1.clone();
            c.request();
            let result = TaskResult {
                state: TaskState::Cancelled,
                outcomes: vec![],
                retries: vec![],
                skipped_paths: vec![],
                progress: Default::default(),
                affected: Default::default(),
                effects: vec![],
                errors: vec![],
                select: None,
                undo_batch: None,
                clipboard_version: 0,
                clipboard: None,
            };
            if self
                .events
                .try_send(TaskEvent(id, Message::Finished(result)))
                .is_ok()
            {
                *c.lock() = TaskState::Cancelled;
                queue.remove(index);
            }
            return true;
        }
        false
    }
}
pub(crate) struct Task<'a> {
    ticket: recovery::Ticket,
    pub checked_clipboard: Option<(u32, SelectionSnapshot)>,
    pub owner: Option<isize>,
    pub version: Option<u32>,
    id: TaskId,
    cancel: Cancel,
    stop: Cancel,
    events: &'a Sender<TaskEvent>,
    last: Instant,
    started: Instant,
    pub result: TaskResult,
    policy: Option<ConflictPolicy>,
}
impl<'a> Task<'a> {
    fn new(
        owner: Option<isize>,
        version: Option<u32>,
        id: TaskId,
        cancel: Cancel,
        stop: Cancel,
        events: &'a Sender<TaskEvent>,
    ) -> Self {
        Task {
            checked_clipboard: None,
            ticket: Default::default(),
            owner,
            version,
            id,
            cancel,
            stop,
            events,
            last: Instant::now(),
            started: Instant::now(),
            policy: None,
            result: TaskResult {
                outcomes: vec![],
                retries: vec![],
                skipped_paths: vec![],
                state: TaskState::Running,
                progress: Default::default(),
                affected: Default::default(),
                effects: vec![],
                errors: vec![],
                select: None,
                undo_batch: None,
                clipboard_version: 0,
                clipboard: None,
            },
        }
    }
    #[cfg(test)]
    pub(crate) fn isolated(events: &'a Sender<TaskEvent>) -> Self {
        Self::new(
            None,
            None,
            TaskId(1),
            Cancel::new(false),
            Cancel::new(false),
            events,
        )
    }

    #[cfg(test)]
    pub(crate) fn cancellation(&self) -> Cancel {
        self.cancel.clone()
    }
    pub fn cancelled(&self) -> bool {
        self.cancel.requested()
    }
    pub fn check(&self) -> io::Result<()> {
        while self.cancel.state() == TaskState::Paused
            && !self.stop.requested()
            && !self.events.is_closed()
        {
            let _wait = self.cancel.0.wake.wait_timeout_while(
                self.cancel.lock(),
                Duration::from_millis(50),
                |s| *s == TaskState::Paused,
            );
        }
        if self.cancel.requested() || self.stop.requested() || self.events.is_closed() {
            self.cancel.request();
            return Err(io::Error::new(io::ErrorKind::Interrupted, "Task cancelled"));
        }
        Ok(())
    }
    pub fn publish(&mut self, force: bool) {
        if self.events.is_empty() && (force || self.last.elapsed() >= Duration::from_millis(80)) {
            self.result.progress.elapsed = self.started.elapsed();
            let _ = self.events.try_send(TaskEvent(
                self.id,
                Message::Progress(self.result.progress.clone()),
            ));
            self.last = Instant::now()
        }
    }
    pub fn resolve(
        &mut self,
        source: PathBuf,
        target: PathBuf,
        details: [ConflictItem; 2],
    ) -> io::Result<ConflictResolution> {
        let decision = if let Some(policy) = self.policy {
            policy
        } else {
            loop {
                self.check()?;
                let mut state = self.cancel.lock();
                if *state == TaskState::Running {
                    *state = TaskState::Waiting;
                    break;
                }
            }
            let (reply, rx) = bounded(1);
            self.events
                .send_blocking(TaskEvent(
                    self.id,
                    Message::Conflict(Conflict {
                        source,
                        target,
                        details,
                        reply,
                    }),
                ))
                .map_err(|_| io::ErrorKind::BrokenPipe)?;
            loop {
                self.check()?;
                match rx.try_recv() {
                    Ok(p) => break p,
                    Err(e) if e.is_closed() => {
                        self.cancel.request();
                        self.check()?
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(20)),
                }
            }
        };
        self.cancel
            .transition(TaskState::Waiting, TaskState::Running);
        if decision.all {
            self.policy = Some(decision)
        }
        if decision.resolution == ConflictResolution::Cancel {
            self.cancel.request();
            self.check()?
        }
        Ok(decision.resolution)
    }
}
