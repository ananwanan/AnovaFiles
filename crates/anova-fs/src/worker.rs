use std::{
    io,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use anova_core::{
    Bookmark, DirectoryView, FileEntry, Filesystem, FilesystemError, Location, PaneId, RequestId,
    ViewOptions,
};
use async_channel::{Receiver, Sender};

use crate::LocalFilesystem;

pub const BATCH_SIZE: usize = 512;
pub type DirectoryEntries = Arc<Vec<Arc<FileEntry>>>;

pub enum Work {
    /// Stream every included entry to a consumer that needs all batches.
    Open(Location, ViewOptions),
    /// Keep the initial interactive preview small until the sorted view arrives.
    Browse {
        location: Location,
        options: ViewOptions,
        refreshing: bool,
    },
    Project(DirectoryEntries, ViewOptions),
    SearchView(DirectoryEntries, ViewOptions),
}

pub struct Update {
    pub pane: PaneId,
    pub id: RequestId,
    pub event: Event,
}

impl Update {
    pub fn matches(&self, pane: PaneId, current: RequestId) -> bool {
        self.pane == pane && self.id == current
    }
    pub fn for_request(self, current: RequestId) -> Option<Event> {
        (self.id == current).then_some(self.event)
    }
}

pub enum Event {
    Bookmarks(Vec<Result<Bookmark, FilesystemError>>),
    Opened,
    Changed,
    WatchFailed(String),
    Batch(Vec<Arc<FileEntry>>),
    Failed(FilesystemError),
    Complete {
        entries: DirectoryEntries,
        view: DirectoryView,
        warnings: EnumerationWarnings,
        options: ViewOptions,
    },
    Projected(DirectoryView),
}

#[derive(Default)]
pub struct EnumerationWarnings {
    pub count: usize,
    pub first: Option<FilesystemError>,
}

struct Request {
    pane: PaneId,
    id: RequestId,
    work: Work,
    cancelled: Arc<AtomicBool>,
}

#[derive(Default)]
struct Queue {
    pending: Option<Request>,
    closed: bool,
}

#[derive(Default)]
struct Mailbox {
    queue: Mutex<Queue>,
    ready: Condvar,
}

pub struct Worker {
    mailbox: Arc<Mailbox>,
    events: Receiver<Update>,
    active: Arc<AtomicBool>,
}

impl Worker {
    pub fn spawn() -> io::Result<(Self, Receiver<Update>)> {
        Self::lane(true)
    }

    pub fn lane(discover: bool) -> io::Result<(Self, Receiver<Update>)> {
        let mailbox = Arc::new(Mailbox::default());
        let (output, events) = async_channel::bounded(4);
        let inbox = mailbox.clone();
        thread::Builder::new()
            .name("anova-filesystem".into())
            .spawn(move || {
                let fs = LocalFilesystem;
                if discover
                    && output
                        .send_blocking(Update {
                            pane: PaneId::default(),
                            id: RequestId::default(),
                            event: Event::Bookmarks(fs.bookmarks()),
                        })
                        .is_err()
                {
                    return;
                }
                #[cfg(windows)]
                let mut watch = crate::windows::watch::Monitor::default();
                while let Some(request) = inbox.take(|| {
                    #[cfg(windows)]
                    watch.poll(&output);
                }) {
                    process(
                        &fs,
                        request,
                        &output,
                        #[cfg(windows)]
                        &mut watch,
                    );
                }
            })?;
        Ok((
            Self {
                mailbox,
                events: events.clone(),
                active: Arc::default(),
            },
            events,
        ))
    }

    pub fn submit(&mut self, id: RequestId, work: Work) {
        self.schedule(PaneId::default(), id, work)
    }
    pub fn cancel(&mut self) {
        self.active.store(true, Ordering::Relaxed);
    }
    pub fn schedule(&mut self, pane: PaneId, id: RequestId, work: Work) {
        self.active.store(true, Ordering::Relaxed);
        self.active = Arc::default();
        let mut queue = self
            .mailbox
            .queue
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        queue.pending = Some(Request {
            pane,
            id,
            work,
            cancelled: self.active.clone(),
        });
        self.mailbox.ready.notify_one();
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.active.store(true, Ordering::Relaxed);
        self.events.close();
        let mut queue = self
            .mailbox
            .queue
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        queue.closed = true;
        queue.pending = None;
        self.mailbox.ready.notify_one();
    }
}

impl Mailbox {
    fn take(&self, mut tick: impl FnMut()) -> Option<Request> {
        loop {
            let queue = self.queue.lock().unwrap_or_else(|error| error.into_inner());
            let (mut queue, _) = self
                .ready
                .wait_timeout_while(queue, std::time::Duration::from_millis(160), |queue| {
                    !queue.closed && queue.pending.is_none()
                })
                .unwrap_or_else(|error| error.into_inner());
            if queue.closed || queue.pending.is_some() {
                return queue.pending.take();
            }
            drop(queue);
            tick();
        }
    }
}

fn process(
    fs: &impl Filesystem,
    request: Request,
    output: &Sender<Update>,
    #[cfg(windows)] watch: &mut crate::windows::watch::Monitor,
) {
    let Request {
        pane,
        id,
        work,
        cancelled,
    } = request;
    #[cfg(windows)]
    let token = cancelled.clone();
    let cancelled = || cancelled.load(Ordering::Relaxed) || output.is_closed();
    let send = |event| !cancelled() && output.send_blocking(Update { pane, id, event }).is_ok();
    if cancelled() {
        return;
    }
    #[cfg(windows)]
    if matches!(work, Work::SearchView(..)) {
        *watch = Default::default()
    } else {
        watch.retarget(pane, id, token)
    }
    let (location, options, mut preview_left) = match work {
        Work::SearchView(entries, options) | Work::Project(entries, options) => {
            if let Some(view) = options.project(&entries, cancelled) {
                send(Event::Projected(view));
            }
            return;
        }
        Work::Open(location, options) => (location, options, usize::MAX),
        Work::Browse {
            location,
            options,
            refreshing,
        } => (
            location,
            options,
            if refreshing { 0 } else { 4 * BATCH_SIZE },
        ),
    };
    // Arm before read_dir captures its first batch. A failed navigation
    // retains the previous directory and its signal.
    #[cfg(windows)]
    let candidate = watch.candidate(&location.0);
    let listing = match fs.open(&location) {
        Ok(listing) => listing,
        Err(error) => {
            send(Event::Failed(error));
            return;
        }
    };
    #[cfg(windows)]
    {
        *watch = candidate;
    }
    if !send(Event::Opened) {
        return;
    }
    let mut entries = Vec::new();
    let mut batch = Vec::with_capacity(BATCH_SIZE);
    let mut warnings = EnumerationWarnings::default();
    for item in listing {
        if cancelled() {
            return;
        }
        match item {
            Ok(entry) => {
                let entry = Arc::new(entry);
                if preview_left != 0 && options.includes(&entry) {
                    preview_left -= 1;
                    batch.push(entry.clone());
                }
                entries.push(entry);
                if batch.len() == BATCH_SIZE {
                    let full = std::mem::replace(&mut batch, Vec::with_capacity(BATCH_SIZE));
                    if !send(Event::Batch(full)) {
                        return;
                    }
                }
            }
            Err(error) => {
                warnings.count += 1;
                warnings.first.get_or_insert(error);
            }
        }
    }
    if !batch.is_empty() && !send(Event::Batch(batch)) {
        return;
    }
    if let Some(view) = options.project(&entries, cancelled) {
        send(Event::Complete {
            entries: Arc::new(entries),
            view,
            warnings,
            options,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_every_event_from_an_old_request() {
        let mut current = RequestId::default();
        let id = current.advance();
        current.advance();
        for event in [
            Event::Opened,
            Event::Batch(Vec::new()),
            Event::Failed(FilesystemError::new(
                "Open",
                None,
                io::ErrorKind::PermissionDenied.into(),
            )),
            Event::Complete {
                entries: Arc::default(),
                view: DirectoryView::default(),
                warnings: EnumerationWarnings::default(),
                options: ViewOptions::default(),
            },
            Event::Projected(DirectoryView::default()),
        ] {
            assert!(
                Update {
                    pane: PaneId(1),
                    id,
                    event
                }
                .for_request(current)
                .is_none()
            );
        }
        assert!(matches!(
            Update {
                pane: PaneId(1),
                id: current,
                event: Event::Opened
            }
            .for_request(current),
            Some(Event::Opened)
        ));
    }
}
