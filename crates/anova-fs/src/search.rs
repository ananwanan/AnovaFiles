use anova_core::search::*;
use async_channel::{Receiver, Sender, TrySendError, bounded};
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
type Flag = Arc<AtomicBool>;
struct Job(SearchId, SearchQuery, Flag);
pub type Update = (SearchId, SearchEvent);
pub struct Lane {
    tx: Sender<Job>,
    active: Flag,
    id: SearchId,
}
impl Lane {
    pub fn spawn(provider: impl SearchProvider) -> io::Result<(Self, Receiver<Update>)> {
        let (tx, rx) = bounded(1);
        let (out, events) = bounded(4);
        thread::Builder::new()
            .name("anova-search".into())
            .spawn(move || {
                while let Ok(Job(id, q, flag)) = rx.recv_blocking() {
                    if flag.load(Ordering::Relaxed) {
                        continue;
                    }
                    let mut sink = Collector {
                        id,
                        flag,
                        out: &out,
                        batch: vec![],
                        summary: Default::default(),
                        last: Instant::now(),
                    };
                    let result = provider.run(&q, &mut sink);
                    if !sink.batch.is_empty() && !sink.flush() {
                        continue;
                    }
                    let summary = std::mem::take(&mut sink.summary);
                    sink.send(SearchEvent::Finished(result.map(|_| summary)));
                }
            })?;
        Ok((
            Self {
                tx,
                active: Flag::default(),
                id: SearchId::default(),
            },
            events,
        ))
    }
    pub fn cancel(&mut self) {
        self.active.store(true, Ordering::Relaxed);
    }
    pub fn submit(&mut self, q: SearchQuery) -> io::Result<SearchId> {
        self.cancel();
        self.id.0 = self.id.0.wrapping_add(1);
        self.active = Flag::default();
        self.tx
            .force_send(Job(self.id, q, self.active.clone()))
            .map_err(|_| io::ErrorKind::BrokenPipe)?;
        Ok(self.id)
    }
    pub fn accepts(&self, id: SearchId) -> bool {
        self.id == id && !self.active.load(Ordering::Relaxed)
    }
}
impl Drop for Lane {
    fn drop(&mut self) {
        self.cancel()
    }
}
struct Collector<'a> {
    id: SearchId,
    flag: Flag,
    out: &'a Sender<Update>,
    batch: Vec<SearchHit>,
    summary: SearchSummary,
    last: Instant,
}
pub const MAX_HITS: usize = 50_000;
pub const MAX_BYTES: usize = 32 << 20;
impl Collector<'_> {
    fn send(&self, event: SearchEvent) -> bool {
        let mut item = (self.id, event);
        while !self.cancelled() {
            match self.out.try_send(item) {
                Ok(()) => return true,
                Err(TrySendError::Full(v)) => {
                    item = v;
                    thread::sleep(Duration::from_millis(2))
                }
                Err(_) => break,
            }
        }
        false
    }
    fn flush(&mut self) -> bool {
        self.last = Instant::now();
        let batch = std::mem::take(&mut self.batch);
        self.send(SearchEvent::Batch(batch, self.summary.progress))
    }
}
impl SearchSink for Collector<'_> {
    fn source(&mut self, source: String) {
        self.summary.source = source;
    }
    fn cancellation(&self) -> Option<Flag> {
        Some(self.flag.clone())
    }
    fn cancelled(&self) -> bool {
        self.flag.load(Ordering::Relaxed) || self.out.is_closed()
    }
    fn visit(&mut self, item: Result<Option<anova_core::FileEntry>, SearchError>) -> bool {
        if self.cancelled() {
            return false;
        }
        let p = &mut self.summary.progress;
        if item.is_ok() {
            p.scanned += 1;
        }
        match item {
            Ok(Some(hit)) => {
                p.matched += 1;
                let bytes =
                    hit.name.capacity() + hit.id.0.capacity() + std::mem::size_of_val(&hit) + 64;
                if p.stored >= MAX_HITS || bytes > MAX_BYTES - p.bytes {
                    self.summary.truncated = true;
                    return false;
                }
                p.bytes += bytes;
                p.stored += 1;
                self.batch.push(Arc::new(hit));
            }
            Err(e) => {
                p.errors += 1;
                self.summary.first_error.get_or_insert(e);
            }
            Ok(None) => {}
        }
        if self.batch.len() == 512
            || p.matched == 1 && !self.batch.is_empty()
            || self.last.elapsed() >= Duration::from_millis(60)
        {
            return self.flush();
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anova_core::*;
    struct Flood;
    impl SearchProvider for Flood {
        fn capabilities(&self) -> SearchCapabilities {
            SearchCapabilities {
                recursive: true,
                indexed: false,
            }
        }
        fn run(&self, q: &SearchQuery, s: &mut dyn SearchSink) -> Result<(), SearchError> {
            for i in 0..100000 {
                let name = format!("{}{i}", q.pattern);
                if !s.visit(Ok(Some(FileEntry {
                    identity: None,
                    id: EntryId(name.clone().into()),
                    name: name.into(),
                    kind: EntryKind::File,
                    size: None,
                    modified: None,
                    hidden: false,
                }))) {
                    break;
                }
            }
            Ok(())
        }
    }
    fn query(n: usize) -> SearchQuery {
        SearchQuery {
            pattern: "x".repeat(n),
            scope: SearchScope::Tree(Default::default()),
            options: Default::default(),
        }
    }
    #[test]
    fn saturation_replacement_and_limits() {
        let (mut lane, rx) = Lane::spawn(Flood).unwrap();
        let old = lane.submit(query(1)).unwrap();
        let start = Instant::now();
        while !rx.is_full() {
            assert!(start.elapsed() < Duration::from_secs(5));
            thread::yield_now()
        }
        for _ in 0..500 {
            lane.submit(query(1)).unwrap();
        }
        assert!(!lane.accepts(old));
        for n in [1, 1024] {
            let id = lane.submit(query(n)).unwrap();
            let mut count = 0;
            loop {
                let (key, event) = rx.recv_blocking().unwrap();
                if !lane.accepts(key) {
                    continue;
                }
                assert_eq!(key, id);
                match event {
                    SearchEvent::Batch(v, _) => {
                        assert!(v.len() <= 512);
                        count += v.len()
                    }
                    SearchEvent::Finished(r) => {
                        let r = r.unwrap();
                        assert!(r.truncated);
                        assert_eq!(r.progress.stored, count);
                        assert_eq!(count == MAX_HITS, n == 1);
                        assert!(r.progress.bytes <= MAX_BYTES);
                        break;
                    }
                }
            }
        }
        let id = lane.submit(query(2)).unwrap();
        lane.cancel();
        assert!(!lane.accepts(id));
        drop(lane);
        while rx.recv_blocking().is_ok() {}
    }
}
