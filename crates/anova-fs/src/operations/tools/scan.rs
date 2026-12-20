use super::*;

const MAX_ENTRIES: usize = 1_000_000;

impl Job {
    pub fn scan(&self, roots: Vec<PathBuf>) -> io::Result<Vec<Row>> {
        self.walk(roots, false, false)
    }

    pub(super) fn walk(
        &self,
        roots: Vec<PathBuf>,
        checksum: bool,
        usage: bool,
    ) -> io::Result<Vec<Row>> {
        let start = std::time::Instant::now();
        let mut pending = BTreeSet::new();
        for root in roots {
            self.check()?;
            if pending.len() >= MAX_ENTRIES {
                return Err(invalid("Too many roots"));
            }
            pending.insert(root);
        }
        let mut seen = HashSet::new();
        let mut single_link_ids = HashSet::new();
        let multiple_roots = pending.len() > 1;
        let mut files = 0u64;
        let mut bytes = 0u64;
        let mut rows: Vec<Row> = vec![];
        let mut parents: Option<(PathBuf, Vec<File>)> = None;
        let mut active: Vec<(usize, u64, u64)> = vec![];
        let mut overflow = false;
        let mut errors = 0;
        let mut skips = 0;
        while let Some(p) = pending.pop_first() {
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
                let f = if let Some(parent) = p.parent() {
                    if parents.as_ref().is_none_or(|(path, _)| path != parent) {
                        parents = Some((parent.to_owned(), native::tool_parents(parent)?));
                    }
                    let dir = parents
                        .as_ref()
                        .and_then(|(_, c)| c.last())
                        .ok_or_else(|| invalid("Missing parent"))?;
                    leaf(dir, &p, Mode::Inspect)?
                } else {
                    open(&p, Mode::Inspect)?
                };
                let meta = f.metadata()?;
                use std::os::windows::fs::MetadataExt;
                let attr = meta.file_attributes();
                if (!self.hidden && attr & 2 != 0) || (!self.system && attr & 4 != 0) {
                    return Err(invalid("Skipped by attribute policy"));
                }
                let info = stamp(&f)?;
                let (allocated, links) =
                    native::allocation(&f).map_or((None, 0), |(n, l)| (Some(n), l));
                let dir = info.directory;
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
                    let _pins = native::tool_parents(&p)?;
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
                                    overflow = true;
                                    return Err(invalid(
                                        "Scope exceeds one million entries. Select a smaller subtree.",
                                    ));
                                }
                                pending.insert(e.path());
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
                if overflow {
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
