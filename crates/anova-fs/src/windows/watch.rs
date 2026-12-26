use super::wide;
use crate::{Event, Update};
use anova_core::{PaneId, RequestId};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};
use windows::{
    Win32::{
        Foundation::{HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT},
        Storage::FileSystem::*,
        System::Threading::WaitForSingleObject,
    },
    core::PCWSTR,
};

struct Signal(HANDLE);
impl Drop for Signal {
    fn drop(&mut self) {
        // SAFETY: this lane exclusively owns the change handle and has no pending waits.
        unsafe {
            let _ = FindCloseChangeNotification(self.0);
        }
    }
}
#[derive(Default)]
pub(crate) struct Monitor {
    signal: Option<Signal>,
    health: Option<(std::path::PathBuf, Instant)>,
    owner: Option<(PaneId, RequestId, Arc<AtomicBool>)>,
    error: Option<String>,
    dirty: Option<Instant>,
}
impl Monitor {
    pub fn retarget(&mut self, pane: PaneId, id: RequestId, cancel: Arc<AtomicBool>) {
        if self.owner.as_ref().is_some_and(|o| o.0 != pane) {
            *self = Self::default()
        }
        self.owner = Some((pane, id, cancel));
    }
    pub fn candidate(&self, path: &std::path::Path) -> Self {
        let mut next = Self {
            owner: self.owner.clone(),
            ..Default::default()
        };
        next.open(path);
        next
    }
    fn open(&mut self, path: &std::path::Path) {
        self.health = Some((path.into(), Instant::now()));
        self.signal = None;
        self.dirty = None;
        self.error = None;
        let name = wide(path);
        // SAFETY: the terminated buffer lives through the call. No subtree traversal.
        match unsafe {
            FindFirstChangeNotificationW(
                PCWSTR(name.as_ptr()),
                false,
                FILE_NOTIFY_CHANGE_FILE_NAME
                    | FILE_NOTIFY_CHANGE_DIR_NAME
                    | FILE_NOTIFY_CHANGE_ATTRIBUTES
                    | FILE_NOTIFY_CHANGE_SIZE
                    | FILE_NOTIFY_CHANGE_LAST_WRITE,
            )
        } {
            Ok(h) => self.signal = Some(Signal(h)),
            Err(e) => self.error = Some(e.to_string()),
        }
    }
    pub fn poll(&mut self, out: &async_channel::Sender<Update>) {
        let Some((pane, id, cancel)) = &self.owner else {
            return;
        };
        if cancel.load(Ordering::Relaxed) {
            *self = Self::default();
            return;
        }
        let send = |event| {
            out.try_send(Update {
                pane: *pane,
                id: *id,
                event,
            })
            .is_ok()
        };
        if let Some(reason) = &self.error {
            if send(Event::WatchFailed(reason.clone())) {
                self.error = None
            }
            return;
        }
        if let Some((path, last)) = &mut self.health
            && last.elapsed().as_secs() >= 5
        {
            *last = Instant::now();
            if let Err(e) = std::fs::symlink_metadata(path) {
                self.signal = None;
                self.health = None;
                self.error = Some(e.to_string());
                if !send(Event::Changed) {
                    self.dirty = Some(Instant::now())
                }
                return;
            }
        }
        let Some(signal) = &self.signal else {
            if self.dirty.is_some() && send(Event::Changed) {
                self.dirty = None;
            }
            return;
        };
        // SAFETY: same thread as creation and destruction. A signal invalidates the
        // entire snapshot, including when Windows has discarded individual records.
        unsafe {
            match WaitForSingleObject(signal.0, 0) {
                WAIT_TIMEOUT => {}
                WAIT_OBJECT_0 => {
                    if let Err(e) = FindNextChangeNotification(signal.0) {
                        self.error = Some(e.to_string());
                    }
                    let first = self.dirty.get_or_insert_with(Instant::now);
                    if first.elapsed().as_secs() < 2 && self.error.is_none() {
                        return;
                    }
                }
                _ => {
                    self.error = Some(std::io::Error::last_os_error().to_string());
                }
            }
        }
        if self.error.is_some() {
            self.signal = None;
            self.dirty = Some(Instant::now())
        }
        if self.dirty.is_some() && send(Event::Changed) {
            self.dirty = None
        }
    }
}

#[test]
fn full_channel_retries_invalidation() -> std::io::Result<()> {
    let dir = tempfile::tempdir()?;
    let (tx, rx) = async_channel::bounded(1);
    let mut monitor = Monitor::default();
    monitor.retarget(PaneId(42), RequestId::default(), Arc::default());
    monitor.open(dir.path());
    assert!(monitor.signal.is_some());
    tx.try_send(Update {
        pane: PaneId(1),
        id: RequestId::default(),
        event: Event::Opened,
    })
    .unwrap();
    std::fs::write(dir.path().join("change"), [])?;
    let deadline = Instant::now() + std::time::Duration::from_secs(5);
    while monitor.dirty.is_none() {
        monitor.poll(&tx);
        assert!(Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    monitor.poll(&tx);
    assert!(monitor.dirty.is_some());
    assert!(matches!(rx.try_recv().unwrap().event, Event::Opened));
    while rx.is_empty() {
        monitor.poll(&tx);
        assert!(Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let retry = rx.try_recv().unwrap();
    assert_eq!(retry.pane, PaneId(42));
    assert!(matches!(retry.event, Event::Changed));
    assert!(monitor.dirty.is_none());
    Ok(())
}

// Recursive index watches need individual paths. One outstanding operation
// per dedicated handle bounds the kernel queue and keeps the file-list
// invalidation lanes independent.
mod subtree;
pub(crate) use subtree::Subtree;
