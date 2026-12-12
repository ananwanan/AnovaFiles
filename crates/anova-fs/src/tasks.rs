use anova_core::*;
use async_channel::{Receiver, Sender, bounded};
use std::{
    io,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);
impl Cancel {
    pub fn request(&self) {
        self.0.store(true, Ordering::Release)
    }
    pub fn requested(&self) -> bool {
        self.0.load(Ordering::Acquire)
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
struct Job(TaskId, Cancel, FileOperation);
pub struct Operations {
    queue: Sender<Job>,
    next: u64,
    closed: Cancel,
}
impl Drop for Operations {
    fn drop(&mut self) {
        self.closed.request();
        self.queue.close();
    }
}
impl Operations {
    pub fn spawn() -> io::Result<(Self, Receiver<TaskEvent>)> {
        Self::with_owner(None)
    }
    pub fn with_owner(owner: Option<isize>) -> io::Result<(Self, Receiver<TaskEvent>)> {
        let (queue, rx) = bounded(8);
        let (events, out) = bounded(16);
        let closed = Cancel::default();
        let stop = closed.clone();
        std::thread::Builder::new()
            .name("file-operations".into())
            .spawn(move || {
                while let Ok(Job(id, cancel, op)) = rx.recv_blocking() {
                    let mut task = Task {
                        owner,
                        id,
                        cancel,
                        stop: stop.clone(),
                        events: &events,
                        last: Instant::now(),
                        policy: None,
                        result: TaskResult {
                            state: TaskState::Running,
                            progress: Default::default(),
                            affected: Default::default(),
                            effects: vec![],
                            errors: vec![],
                            select: None,
                            clipboard: None,
                        },
                    };
                    task.publish(true);
                    let status = task.execute(op);
                    if let Err(e) = status {
                        task.result.errors.push(e)
                    }
                    let r = &mut task.result;
                    r.affected.extend(
                        r.effects
                            .iter()
                            .filter_map(|path| path.parent().map(PathBuf::from)),
                    );
                    r.state = if task.cancel.requested() || stop.requested() {
                        TaskState::Cancelled
                    } else if r.errors.is_empty() && r.progress.skipped == 0 {
                        TaskState::Completed
                    } else if r.effects.is_empty() && !r.errors.is_empty() {
                        TaskState::Failed
                    } else {
                        TaskState::Partial
                    };
                    if events
                        .send_blocking(TaskEvent(id, Message::Finished(task.result)))
                        .is_err()
                    {
                        stop.request()
                    }
                }
            })?;
        Ok((
            Self {
                queue,
                next: 0,
                closed,
            },
            out,
        ))
    }
    pub fn submit(&mut self, op: FileOperation) -> io::Result<(TaskId, Cancel)> {
        self.next += 1;
        let id = TaskId(self.next);
        let cancel = Cancel::default();
        self.queue
            .try_send(Job(id, cancel.clone(), op))
            .map_err(|e| {
                if e.is_full() {
                    io::Error::new(io::ErrorKind::WouldBlock, "Operation queue full")
                } else {
                    io::Error::new(io::ErrorKind::BrokenPipe, "Worker stopped")
                }
            })?;
        Ok((id, cancel))
    }
}
pub(crate) struct Task<'a> {
    pub owner: Option<isize>,
    id: TaskId,
    cancel: Cancel,
    stop: Cancel,
    events: &'a Sender<TaskEvent>,
    last: Instant,
    pub result: TaskResult,
    policy: Option<ConflictPolicy>,
}
impl Task<'_> {
    pub fn check(&self) -> io::Result<()> {
        if self.cancel.requested() || self.stop.requested() || self.events.is_closed() {
            self.cancel.request();
            return Err(io::Error::new(io::ErrorKind::Interrupted, "Task cancelled"));
        }
        Ok(())
    }
    pub fn publish(&mut self, force: bool) {
        if force || self.last.elapsed() >= Duration::from_millis(80) {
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
