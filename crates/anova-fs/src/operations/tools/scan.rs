use super::*;
use std::{sync::mpsc, thread};

const MAX_ENTRIES: usize = 1_000_000;
const READ_AHEAD: usize = 512;
const LANES: usize = 4;

// The inspection handle has already closed. Pin and recheck the same
// directory before read_dir, including a file that became a directory.
fn pin_directory(path: &Path, expected: FileStamp) -> io::Result<Vec<File>> {
    let chain = native::tool_parents(path)?;
    let current = stamp(chain.last().ok_or_else(|| invalid("Missing directory"))?)?;
    if !current.directory || current.id != expected.id {
        return Err(invalid("Directory changed during scan"));
    }
    Ok(chain)
}

// The directory chain has already passed tool_parents. Only the final
// component is new. The native lookup validates it and refuses reparse points.
fn inspect_child(parent: &File, path: &Path) -> io::Result<native::Inspection> {
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| invalid("Unsupported name"))?;
    if name.eq_ignore_ascii_case("$Recycle.Bin")
        || name.eq_ignore_ascii_case("System Volume Information")
    {
        return Err(invalid("Unsafe operation path"));
    }
    native::inspect_child(parent, name)
}

type Batch = Vec<io::Result<native::Inspection>>;
type Request = (Arc<Vec<File>>, Vec<PathBuf>);

// Lanes live for one walk and start only when a directory has enough files.
// A lane can have at most one request outstanding. Its reply has exactly one
// slot per input, including lookup failures. No open leaf crosses a channel.
struct Lane {
    send: mpsc::SyncSender<Request>,
    reply: mpsc::Receiver<Batch>,
}

impl Lane {
    fn start<'s>(scope: &'s thread::Scope<'s, '_>, cancel: Arc<AtomicBool>) -> io::Result<Self> {
        let (send, work) = mpsc::sync_channel::<Request>(1);
        let (done, reply) = mpsc::sync_channel(1);
        thread::Builder::new()
            .name("anova-inspect".into())
            .spawn_scoped(scope, move || {
                for (pins, paths) in work {
                    let mut results = Vec::with_capacity(paths.len());
                    for path in paths {
                        if cancel.load(Ordering::Relaxed) {
                            // The caller discards a cancelled batch in its entirety.
                            results.clear();
                            break;
                        }
                        results.push(
                            pins.last()
                                .ok_or_else(|| invalid("Missing parent"))
                                .and_then(|dir| inspect_child(dir, &path)),
                        );
                    }
                    drop(pins);
                    if done.send(results).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self { send, reply })
    }
}

impl Job {
    // Entries stay in the ordered map until consumed. Reconcile the replies
    // in submission order and invalidate them before any traversal change.
    fn siblings<'s>(
        &self,
        scope: &'s thread::Scope<'s, '_>,
        lanes: &mut Vec<Lane>,
        parent: &Path,
        pins: &Arc<Vec<File>>,
        pending: &BTreeMap<PathBuf, bool>,
        limit: usize,
    ) -> io::Result<Batch> {
        let paths: Vec<_> = pending
            .iter()
            .take(limit)
            .take_while(|(p, file)| **file && p.parent() == Some(parent))
            .map(|(p, _)| p)
            .collect();
        let mut results = Vec::with_capacity(paths.len());
        if paths.len() < 64 {
            let dir = pins.last().ok_or_else(|| invalid("Missing parent"))?;
            for p in paths {
                if self.cancel.load(Ordering::Relaxed) {
                    break;
                }
                results.push(inspect_child(dir, p));
            }
            return Ok(results);
        }
        while lanes.len() < LANES {
            lanes.push(Lane::start(scope, self.cancel.clone())?);
        }
        let chunks = paths.chunks(paths.len().div_ceil(LANES));
        let active = &lanes[..chunks.len()];
        for (lane, chunk) in active.iter().zip(chunks) {
            let paths = chunk.iter().copied().cloned().collect();
            lane.send
                .send((pins.clone(), paths))
                .map_err(|_| io::Error::other("Inspection worker stopped"))?;
        }
        for lane in active {
            results.extend(
                lane.reply
                    .recv()
                    .map_err(|_| io::Error::other("Missing inspection reply"))?,
            );
        }
        if results.len() != paths.len() {
            results.clear();
        }
        Ok(results)
    }

    pub fn scan(&self, roots: Vec<PathBuf>) -> io::Result<Vec<Row>> {
        self.walk(roots, false, false)
    }

    pub(super) fn walk(
        &self,
        roots: Vec<PathBuf>,
        checksum: bool,
        usage: bool,
    ) -> io::Result<Vec<Row>> {
        thread::scope(|scope| self.walk_scoped(scope, roots, checksum, usage))
    }

    fn walk_scoped<'s>(
        &self,
        scope: &'s thread::Scope<'s, '_>,
        roots: Vec<PathBuf>,
        checksum: bool,
        usage: bool,
    ) -> io::Result<Vec<Row>> {
        let start = std::time::Instant::now();
        let mut lanes = Vec::new();
        let mut pending = BTreeMap::new();
        let mut ready = Vec::new().into_iter();
        for root in roots {
            self.check()?;
            if pending.len() >= MAX_ENTRIES {
                return Err(invalid("Too many roots"));
            }
            pending.insert(root, false);
        }
        let mut seen = HashSet::new();
        let mut single_link_ids = HashSet::new();
        let multiple_roots = pending.len() > 1;
        let mut files = 0u64;
        let mut bytes = 0u64;
        let mut rows: Vec<Row> = vec![];
        let mut parents: Option<(PathBuf, Arc<Vec<File>>)> = None;
        let mut active: Vec<(usize, u64, u64)> = vec![];
        let mut abort_scan = false;
        let mut errors = 0;
        let mut skips = 0;
        while let Some((p, file_hint)) = pending.pop_first() {
            if checksum && self.cancel.load(Ordering::Relaxed) {
                break;
            }
            self.check()?;
            if rows.len() >= MAX_ENTRIES {
                return Err(invalid(
                    "Scope exceeds one million entries. Select a smaller subtree.",
                ));
            }
            if usage {
                while active
                    .last()
                    .is_some_and(|&(i, _, _)| !p.starts_with(&rows[i].path))
                {
                    active.pop();
                }
            }
            if rows.len().is_multiple_of(128) {
                let msg = format!(
                    "Scanning • {files} files • {} folders • {bytes} B • {skips} skipped • {errors} failed • {}",
                    seen.len(),
                    p.display()
                );
                if usage && self.progress.as_ref().is_some_and(|tx| !tx.is_full()) {
                    // Path order is depth first. Each open ancestor owns the
                    // difference between current totals and its entry snapshot.
                    let mut live = Vec::new();
                    for &(i, b, n) in active.iter().take(32) {
                        let mut row = rows[i].clone();
                        row.size = bytes.saturating_sub(b);
                        row.files = files.saturating_sub(n);
                        row.allocated = None;
                        row.state = ResultState::Calculating;
                        live.push(row);
                    }
                    live.extend_from_slice(&rows[rows.len().saturating_sub(32)..]);
                    self.batch(msg, &live);
                } else {
                    self.batch(msg, &rows);
                }
            }
            let result = (|| {
                let inspection = if let Some(cached) = ready.next() {
                    cached?
                } else if let Some(parent) = p.parent() {
                    if parents.as_ref().is_none_or(|(path, _)| path != parent) {
                        parents =
                            Some((parent.to_owned(), Arc::new(native::tool_parents(parent)?)));
                    }
                    let pins = parents
                        .as_ref()
                        .map(|(_, c)| c)
                        .ok_or_else(|| invalid("Missing parent"))?;
                    if file_hint {
                        let limit = if rows.len() < 128 { 128 } else { READ_AHEAD };
                        // A broken worker channel invalidates the entire batch.
                        // Never reuse an unread reply for the next set of paths.
                        ready = self
                            .siblings(scope, &mut lanes, parent, pins, &pending, limit)
                            .inspect_err(|_| abort_scan = true)?
                            .into_iter();
                        self.check()?;
                    } else {
                        validate_components(&p)?;
                    }
                    let dir = pins.last().ok_or_else(|| invalid("Missing parent"))?;
                    inspect_child(dir, &p)?
                } else {
                    native::inspect(&open(&p, Mode::Inspect)?)?
                };
                let attr = inspection.attrs;
                if (!self.hidden && attr & 2 != 0) || (!self.system && attr & 4 != 0) {
                    return Err(invalid("Skipped by attribute policy"));
                }
                let info = inspection.stamp;
                let (allocated, links) = inspection
                    .allocation
                    .map_or((None, 0), |(n, l)| (Some(n), l));
                let dir = info.directory;
                if dir && file_hint && self.shallow {
                    return Ok(());
                }
                if dir && !seen.insert(info.id) {
                    return Ok(());
                }
                if !dir {
                    // Two different spellings of a single-link file are
                    // duplicate inputs. True link names retain logical weight.
                    if multiple_roots && links == 1 && !single_link_ids.insert(info.id) {
                        return Ok(());
                    }
                    bytes = bytes.saturating_add(info.length);
                    files += 1;
                }
                if usage && dir {
                    active.push((rows.len(), bytes, files));
                }
                rows.push(Row {
                    state: if checksum && !dir {
                        ResultState::Pending
                    } else {
                        ResultState::Completed
                    },
                    incomplete: 0,
                    direct: 0,
                    depth: active.len().saturating_sub(usize::from(dir)),
                    members: 0,
                    savings: None,
                    path: p.clone(),
                    info: Some(info),
                    size: if dir { 0 } else { info.length },
                    allocated: if dir { Some(0) } else { allocated },
                    links,
                    detail: String::new(),
                    digest: String::new(),
                    group: 0,
                    marked: false,
                    files: u64::from(!dir),
                    dirs: 0,
                });
                if dir {
                    // A file may have become a directory since enumeration.
                    // Inserting children changes the next pending path.
                    ready = Vec::new().into_iter();
                    let _pins = pin_directory(&p, info)?;
                    for entry in fs::read_dir(&p)? {
                        self.check()?;
                        match entry {
                            Ok(e) => {
                                if self.shallow {
                                    match e.file_type() {
                                        Ok(kind) if kind.is_dir() => continue,
                                        Err(err) => {
                                            rows.push(Row::failure(e.path(), err));
                                            errors += 1;
                                            continue;
                                        }
                                        _ => {}
                                    }
                                }
                                if pending.len() + rows.len() >= MAX_ENTRIES {
                                    abort_scan = true;
                                    return Err(invalid(
                                        "Scope exceeds one million entries. Select a smaller subtree.",
                                    ));
                                }
                                pending.insert(e.path(), e.file_type().is_ok_and(|t| t.is_file()));
                            }
                            Err(e) => {
                                errors += 1;
                                rows.push(Row::failure(p.clone(), e))
                            }
                        }
                    }
                }
                Ok::<_, io::Error>(())
            })();
            if let Err(e) = result {
                if abort_scan {
                    return Err(e);
                }
                let failure = Row::failure(p, e);
                if failure.state == ResultState::Skipped {
                    skips += 1
                } else if failure.state != ResultState::Cancelled {
                    errors += 1
                }
                rows.push(failure)
            }
        }
        if !checksum {
            self.check()?;
        }
        self.metrics
            .discovered_files
            .store(files, Ordering::Relaxed);
        self.metrics
            .discovered_dirs
            .store(seen.len() as u64, Ordering::Relaxed);
        self.metrics.skipped.store(skips, Ordering::Relaxed);
        self.metrics.failed.store(errors, Ordering::Relaxed);
        self.metrics.logical_bytes.store(bytes, Ordering::Relaxed);
        self.metrics
            .enumeration_us
            .store(elapsed(start), Ordering::Relaxed);
        Ok(rows)
    }
}
pub(super) fn open(p: &Path, mode: Mode) -> io::Result<File> {
    if p.parent().is_none() {
        return native::tool_parents(p)?
            .pop()
            .ok_or_else(|| invalid("Missing root"));
    }
    let chain = native::tool_parents(p.parent().ok_or_else(|| invalid("Missing parent"))?)?;
    leaf(
        chain.last().ok_or_else(|| invalid("Missing parent"))?,
        p,
        mode,
    )
}

fn leaf(parent: &File, p: &Path, mode: Mode) -> io::Result<File> {
    validate_components(p)?;
    native::relative(
        parent,
        p.file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| invalid("Unsupported name"))?,
        mode,
    )
}

#[test]
fn refuse_directory_replaced_after_inspection() -> io::Result<()> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("scanned");
    fs::create_dir(&path)?;
    let info = stamp(&open(&path, Mode::Inspect)?)?;
    drop(pin_directory(&path, info)?);
    fs::rename(&path, root.path().join("original"))?;
    fs::create_dir(&path)?;
    fs::write(path.join("sentinel"), b"untouched")?;
    assert!(pin_directory(&path, info).is_err());
    assert_eq!(fs::read(path.join("sentinel"))?, b"untouched");
    Ok(())
}
