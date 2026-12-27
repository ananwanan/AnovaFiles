use super::*;
use crate::windows::watch::Subtree;
use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel},
    },
    thread,
    time::Instant,
};
#[derive(Debug, Clone)]
pub enum Action {
    Add(PathBuf),
    Refresh(i64, Arc<Scan>),
    Enable(i64, bool),
    Remove(i64),
    Clear,
}
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub roots: Vec<Root>,
    pub path: PathBuf,
    pub bytes: u64,
    pub message: String,
}
pub enum Event {
    State(Snapshot),
    Started(PathBuf, Arc<Scan>),
    Progress(u64, u64),
    Finished {
        files: u64,
        dirs: u64,
        elapsed: Duration,
        error: Option<String>,
        cancelled: bool,
    },
}
#[derive(Default)]
struct Control {
    live: Arc<AtomicBool>,
    stop: AtomicBool,
}
/// A fresh token per job prevents a delayed click from cancelling the next root.
#[derive(Debug, Default)]
pub struct Scan {
    cancelled: AtomicBool,
    paused: AtomicBool,
}
pub struct Service {
    control: Arc<Control>,
    tx: SyncSender<Action>,
}
impl Service {
    pub fn spawn(path: PathBuf) -> io::Result<(Self, Provider, async_channel::Receiver<Event>)> {
        let control = Arc::<Control>::default();
        let (tx, rx) = sync_channel(8);
        let (out, events) = async_channel::bounded(12);
        let provider = Provider {
            path: path.clone(),
            live: control.live.clone(),
        };
        let service = Self {
            tx,
            control: control.clone(),
        };
        thread::Builder::new()
            .name("anova-index".into())
            .spawn(move || {
                let mut worker = Worker {
                    control,
                    out,
                    path,
                    store: None,
                    watches: HashMap::new(),
                    health: Instant::now(),
                    retry: Instant::now(),
                };
                if let Err(e) = worker.run(rx) {
                    worker.publish(e.to_string())
                }
                worker.control.live.store(false, Ordering::Release);
            })?;
        Ok((service, provider, events))
    }
    pub fn submit(&self, action: Action) -> io::Result<()> {
        self.tx
            .try_send(action)
            .map_err(|_| io::Error::other("Index queue full or unavailable"))
    }
}
impl Scan {
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release)
    }
    pub fn pause(&self, value: bool) {
        self.paused.store(value, Ordering::Release)
    }
}
impl Drop for Service {
    fn drop(&mut self) {
        self.control.stop.store(true, Ordering::Release)
    }
}
struct Worker {
    control: Arc<Control>,
    path: PathBuf,
    store: Option<Store>,
    watches: HashMap<i64, Subtree>,
    health: Instant,
    retry: Instant,
    // Rust drops fields in declaration order. Event-stream closure signals
    // that the database lease and watch handles are available for reuse.
    out: async_channel::Sender<Event>,
}
impl Worker {
    fn emit(&self, mut e: Event) {
        while !self.stopping() {
            match self.out.try_send(e) {
                Ok(()) | Err(async_channel::TrySendError::Closed(_)) => return,
                Err(async_channel::TrySendError::Full(value)) => {
                    e = value;
                    thread::sleep(Duration::from_millis(10))
                }
            }
        }
    }
    fn stopping(&self) -> bool {
        self.control.stop.load(Ordering::Acquire) || self.out.is_closed()
    }
    fn publish(&self, mut message: String) {
        let mut bytes = 0;
        for suffix in ["", "-wal", "-shm"] {
            let mut p = self.path.as_os_str().to_owned();
            p.push(suffix);
            bytes += fs::metadata(p).map_or(0, |m| m.len());
        }
        let items = match &self.store {
            Some(store) => roots(&store.db).unwrap_or_else(|e| {
                message = e.to_string();
                vec![]
            }),
            None => vec![],
        };
        self.emit(Event::State(Snapshot {
            path: self.path.clone(),
            bytes,
            roots: items,
            message,
        }))
    }
    fn run(&mut self, rx: Receiver<Action>) -> Result<()> {
        if self.path.try_exists()? {
            self.store = Some(Store::open(&self.path)?);
            self.control.live.store(true, Ordering::Release);
        }
        self.publish(String::new());
        while !self.stopping() {
            let wait = if self.store.is_none() { 1000 } else { 160 };
            match rx.recv_timeout(Duration::from_millis(wait)) {
                Ok(action) => {
                    let status = self.command(action);
                    self.publish(status.err().map(|e| e.to_string()).unwrap_or_default());
                }
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {}
            }
            if self.store.is_some()
                && let Err(e) = self.tick()
            {
                self.control.live.store(false, Ordering::Release);
                return Err(e);
            }
        }
        Ok(())
    }
    fn command(&mut self, action: Action) -> Result<()> {
        if self.store.is_none() && matches!(action, Action::Add(_)) {
            self.store = Some(Store::open(&self.path)?);
            self.control.live.store(true, Ordering::Release);
        }
        let Some(store) = &self.store else {
            return Err("Add an indexed folder first".into());
        };
        match action {
            Action::Add(p) => {
                store.add(&p)?;
            }
            Action::Remove(id) => {
                store.db.execute("DELETE FROM roots WHERE id=?", [id])?;
                self.watches.remove(&id);
                store.reclaim(|| self.stopping())?;
            }
            Action::Clear => {
                store.db.execute("DELETE FROM roots", [])?;
                self.watches.clear();
                store.reclaim(|| self.stopping())?;
                store
                    .db
                    .execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);")?;
            }
            Action::Enable(id, enabled) => {
                store.db.execute("UPDATE roots SET enabled=?,state=CASE WHEN ? THEN 'pending' ELSE 'disabled' END WHERE id=?",params![enabled,enabled,id])?;
                self.watches.remove(&id);
            }
            Action::Refresh(id, scan) => {
                store.db.execute(
                    "UPDATE roots SET state='pending' WHERE id=? AND enabled",
                    [id],
                )?;
                let target = roots(&store.db)?
                    .into_iter()
                    .find(|r| r.id == id && r.enabled)
                    .ok_or("Folder is disabled or no longer indexed")?;
                self.scan(&target, scan)?;
            }
        }
        Ok(())
    }
    fn tick(&mut self) -> Result<()> {
        let Some(store) = &mut self.store else {
            return Ok(());
        };
        let health = self.health.elapsed() >= Duration::from_secs(5);
        if health {
            self.health = Instant::now()
        }
        let retry = self.retry.elapsed() >= Duration::from_secs(30);
        if retry {
            self.retry = Instant::now()
        }
        let mut changed = false;
        let mut pending = None;
        for root in roots(&store.db)?.into_iter().filter(|r| r.enabled) {
            if root.state == "pending"
                || (root.state == "unavailable" && health)
                || (root.state == "incomplete" && retry)
            {
                if pending.is_none() {
                    pending = Some(root)
                }
                continue;
            }
            if root.state != "ready" {
                continue;
            }
            if health && directory(&root.path).ok() != Some(root.object) {
                self.watches.remove(&root.id);
                store.set_state(root.id, "unavailable", "Root offline or replaced")?;
                changed = true;
                continue;
            }
            let paths = self
                .watches
                .get_mut(&root.id)
                .and_then(|w| w.poll().ok().flatten());
            if let Some(mut paths) = paths {
                paths.retain(|p| {
                    !self
                        .path
                        .parent()
                        .is_some_and(|d| root.path.join(p).starts_with(d))
                });
                if paths.is_empty() {
                    continue;
                }
                if store.reconcile(&root, paths).unwrap_or(false) {
                    changed = true;
                    continue;
                }
            }
            store.set_state(root.id, "pending", "Rechecking directory changes")?;
            changed = true;
        }
        if changed {
            self.publish(String::new())
        }
        if let Some(root) = pending {
            self.scan(&root, Arc::default())?
        }
        Ok(())
    }
    fn scan(&mut self, root: &Root, scan: Arc<Scan>) -> Result<()> {
        self.watches.remove(&root.id);
        if directory(&root.path).ok() != Some(root.object) {
            if let Some(store) = &self.store {
                store.set_state(root.id, "unavailable", "Root offline or replaced")?
            }
            self.publish(String::new());
            return Ok(());
        }
        let mut watch = match Subtree::open(&root.path) {
            Ok(w) => w,
            Err(e) => {
                if let Some(store) = &self.store {
                    store.set_state(root.id, "incomplete", &e.to_string())?
                }
                self.publish("Cannot monitor this folder".into());
                return Ok(());
            }
        };
        self.emit(Event::Started(root.path.clone(), scan.clone()));
        let Some(store) = &mut self.store else {
            return Ok(());
        };
        let start = Instant::now();
        let mut last = start;
        let mut counts = (0, 0);
        let control = &self.control;
        let stop = || {
            control.stop.load(Ordering::Acquire)
                || scan.cancelled.load(Ordering::Acquire)
                || self.out.is_closed()
        };
        let result = store.scan(root, true, |files, dirs| {
            counts = (files, dirs);
            if last.elapsed() >= Duration::from_millis(100) {
                let _ = self.out.try_send(Event::Progress(files, dirs));
                last = Instant::now();
            }
            while scan.paused.load(Ordering::Acquire) && !stop() {
                thread::sleep(Duration::from_millis(25))
            }
            !stop()
        });
        if result.is_ok() {
            let latest = roots(&store.db)?
                .into_iter()
                .find(|r| r.id == root.id)
                .ok_or("Unknown root")?;
            // Drain changes accumulated during a scan before accepting steady state.
            let clean = match watch.poll() {
                Ok(Some(mut paths)) => {
                    paths.retain(|p| {
                        !self
                            .path
                            .parent()
                            .is_some_and(|d| root.path.join(p).starts_with(d))
                    });
                    paths.is_empty() || store.reconcile(&latest, paths).unwrap_or(false)
                }
                _ => false,
            };
            if clean {
                store.set_state(root.id, "ready", "")?;
                self.watches.insert(root.id, watch);
            } else {
                store.set_state(root.id, "pending", "Changed during scan")?
            }
        }
        let cancelled = result.as_ref().is_err_and(|e| super::cancelled(e.as_ref()));
        let error = result.err().map(|e| e.to_string());
        self.emit(Event::Finished {
            files: counts.0,
            dirs: counts.1,
            elapsed: start.elapsed(),
            error,
            cancelled,
        });
        self.publish(String::new());
        if let Some(store) = &self.store {
            store.reclaim(|| self.stopping())?
        }
        Ok(())
    }
}
