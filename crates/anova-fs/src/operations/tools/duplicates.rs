use super::*;
impl Job {
    fn equal(&self, a: &File, b: &File, len: u64) -> io::Result<bool> {
        let (mut x, mut y) = (vec![0; 131072], vec![0; 131072]);
        let mut left = len;
        let (mut a, mut b) = (a, b);
        while left > 0 {
            self.check()?;
            let n = left.min(x.len() as u64) as usize;
            a.read_exact(&mut x[..n])?;
            b.read_exact(&mut y[..n])?;
            self.metrics
                .compared_bytes
                .fetch_add(2 * n as u64, Ordering::Relaxed);
            if x[..n] != y[..n] {
                return Ok(false);
            }
            left -= n as u64
        }
        Ok(true)
    }
    pub(super) fn partition(
        &self,
        parts: &mut Vec<Vec<Row>>,
        r: &Row,
        size: u64,
    ) -> io::Result<()> {
        for part in parts.iter_mut() {
            let a = source(&part[0])?;
            let b = source(r)?;
            if self.equal(&a, &b, size)? {
                check_stamp(&a, &part[0])?;
                check_stamp(&b, r)?;
                part.push(r.clone());
                return Ok::<_, io::Error>(());
            }
        }
        parts.push(vec![r.clone()]);
        Ok(())
    }
    pub fn duplicates(&self, roots: Vec<PathBuf>) -> io::Result<Vec<Row>> {
        let filter = DuplicateFilter::parse(&self.argument).map_err(invalid)?;
        let mut sizes = BTreeMap::<_, Vec<Row>>::new();
        let mut ids = HashSet::new();
        let mut out = vec![];
        let candidates = self.scan(roots)?;
        self.report("Grouping independent files by size".into());
        let group_start = std::time::Instant::now();
        for mut r in candidates {
            self.check()?;
            let Some(info) = r.info else {
                out.push(r);
                continue;
            };
            if r.directory() {
                continue;
            }
            if !filter.accepts(&r.path, r.size) {
                continue;
            }
            if !ids.insert(info.id) {
                r.detail = "Hard link alias • excluded".into();
                out.push(r);
                continue;
            }
            sizes.entry(r.size).or_default().push(r)
        }
        self.metrics
            .grouping_us
            .store(elapsed(group_start), Ordering::Relaxed);
        let mut group = 0;
        for (size, rows) in sizes {
            self.check()?;
            if rows.len() < 2 {
                continue;
            }
            self.report(format!("Hashing {} candidates of {size} B", rows.len()));
            let mut buckets = BTreeMap::<String, Vec<Vec<Row>>>::new();
            for (i, mut r) in rows.into_iter().enumerate() {
                self.check()?;
                if i.is_multiple_of(32) {
                    self.batch(
                        format!(
                            "Hashing candidates • {} hashed • {group} groups • {}",
                            self.metrics.hashed.load(Ordering::Relaxed),
                            r.path.display()
                        ),
                        &out,
                    )
                }
                let result = (|| {
                    let digest = self
                        .hash(&r, [true, false, false, false, false, false], true)?
                        .remove(0)
                        .1;
                    r.digest = digest.clone();
                    let parts = buckets.entry(digest).or_default();
                    let start = std::time::Instant::now();
                    if !parts.is_empty() && i.is_multiple_of(32) {
                        self.report(format!("Comparing contents • {}", r.path.display()));
                    }
                    let compared = self.partition(parts, &r, size);
                    self.metrics
                        .comparison_us
                        .fetch_add(elapsed(start), Ordering::Relaxed);
                    compared?;
                    Ok(())
                })();
                if let Err(e) = result {
                    out.push(Row::failure(r.path, e))
                }
            }
            for mut part in buckets.into_values().flatten().filter(|p| p.len() > 1) {
                self.check()?;
                group += 1;
                self.metrics.groups.fetch_add(1, Ordering::Relaxed);
                let count = part.len();
                let estimate = part.iter().skip(1).try_fold(0u64, |sum, r| {
                    sum.checked_add(if r.links == 1 {
                        r.allocated?
                    } else if r.links > 1 {
                        0
                    } else {
                        return None;
                    })
                });
                for r in &mut part {
                    self.check()?;
                    r.group = group;
                    r.members = count;
                    r.savings = estimate;
                    r.detail = format!(
                        "#{group} • {count} verified • {} duplicate B • {} links • ~{} B reclaimable",
                        r.duplicate_bytes(),
                        r.links,
                        estimate.map_or("?".into(), |x| x.to_string())
                    )
                }
                out.extend(part)
            }
        }
        self.check()?;
        Ok(out)
    }
    pub fn recycle_one(&self, rows: &[Row], index: usize) -> io::Result<()> {
        self.single(rows, index, true)
    }
    pub fn review_one(&self, rows: &[Row], index: usize) -> io::Result<()> {
        self.single(rows, index, false)
    }
    fn single(&self, rows: &[Row], index: usize, execute: bool) -> io::Result<()> {
        self.check()?;
        let target = rows
            .get(index)
            .ok_or_else(|| invalid("Select a duplicate"))?;
        let info = target
            .info
            .filter(|_| target.group != 0 && target.links == 1)
            .ok_or_else(|| invalid("Requires independent duplicate"))?;
        let keep = rows
            .iter()
            .find(|r| {
                r.group == target.group
                    && r.info
                        .is_some_and(|x| x.id != info.id && x.length == info.length)
            })
            .ok_or_else(|| invalid("No retained copy"))?;
        shell_job(|| self.recycle_pair(target, keep, execute))
    }
    fn recycle_pair(&self, target: &Row, keep: &Row, execute: bool) -> io::Result<()> {
        let info = target.info.ok_or_else(|| invalid("Missing metadata"))?;
        self.check()?;
        if target.group == 0
            || keep.group != target.group
            || target.digest.is_empty()
            || target.digest != keep.digest
            || keep.state != ResultState::Completed
            || target.state != ResultState::Completed
            || target.links != 1
            || keep
                .info
                .is_none_or(|s| s.id == info.id || s.length != info.length)
        {
            return Err(invalid("Independent copy required"));
        }
        let _pins = native::tool_parents(
            keep.path
                .parent()
                .ok_or_else(|| invalid("Missing parent"))?,
        )?;
        let target_chain = native::tool_parents(
            target
                .path
                .parent()
                .ok_or_else(|| invalid("Missing parent"))?,
        )?;
        let a = source(keep)?;
        let b = open(&target.path, Mode::VerifiedMove)?;
        check_stamp(&b, target)?;
        if native::allocation(&b)?.1 != 1 {
            return Err(invalid("Target link count changed"));
        }
        if native::allocation(&a)?.1 != keep.links {
            return Err(invalid("Retained link count changed"));
        }
        if !self.equal(&a, &b, info.length)? {
            return Err(invalid("Contents changed"));
        }
        check_stamp(&a, keep)?;
        check_stamp(&b, target)?;
        native::require_unnamed(&a)?;
        native::require_unnamed(&b)?;
        self.check()?;
        if execute {
            let root = target_chain
                .last()
                .ok_or_else(|| invalid("Missing target parent"))?;
            staged_recycle(root, target, b, &self.recovery, &keep.path, |path| {
                crate::windows::shell(path, true)
            })
        } else {
            Ok(())
        }
    }
}
impl Job {
    pub fn mark(&self, rows: &[Row], mode: &str, index: usize) -> io::Result<Vec<Row>> {
        let mut result = Vec::with_capacity(rows.len());
        let mut keep = BTreeMap::<usize, usize>::new();
        for (i, r) in rows.iter().enumerate() {
            self.check()?;
            if r.group == 0 {
                continue;
            }
            let first = keep.entry(r.group).or_insert(i);
            let date = |j: usize| rows[j].info.map(|s| s.modified);
            if (mode == "Keep newest" && date(i) > date(*first))
                || (mode == "Keep oldest" && date(i) < date(*first))
            {
                *first = i
            }
        }
        let mut retained = HashSet::new();
        for (i, r) in rows.iter().enumerate() {
            self.check()?;
            let mut item = r.clone();
            item.marked = r.group != 0
                && r.links == 1
                && match mode {
                    "Clear" => false,
                    "Invert" => !r.marked,
                    "Toggle" => r.marked ^ (i == index),
                    _ => keep.get(&r.group) != Some(&i),
                };
            if !item.marked {
                retained.insert(r.group);
            }
            result.push(item)
        }
        for (group, i) in keep {
            self.check()?;
            if !retained.contains(&group) {
                result[i].marked = false
            }
        }
        Ok(result)
    }
    pub fn recycle_marked(&self, rows: &[Row], execute: bool) -> io::Result<usize> {
        shell_job(|| self.process_marked(rows, execute))
    }
    fn process_marked(&self, rows: &[Row], execute: bool) -> io::Result<usize> {
        let mut retained = BTreeMap::new();
        for r in rows {
            self.check()?;
            if r.group != 0 && !r.marked {
                retained.entry(r.group).or_insert(r);
            }
        }
        // Check the entire plan again after confirmation, before making
        // changes. The live pass also pins and compares each pair in turn.
        if execute {
            self.process_marked(rows, false)?;
        }
        let mut done = 0;
        for r in rows.iter().filter(|r| r.marked) {
            let keep = retained
                .get(&r.group)
                .ok_or_else(|| invalid("No retained copy"))?;
            self.report(format!("Checking {}", r.path.display()));
            self.recycle_pair(r, keep, execute).map_err(|e| {
                io::Error::other(format!("{done} processed; {}: {e}", r.path.display()))
            })?;
            done += 1;
            if execute {
                self.metrics.recycled.fetch_add(1, Ordering::Relaxed);
            }
        }
        if done == 0 {
            return Err(invalid("Mark independent copies first"));
        }
        Ok(done)
    }
}

impl Row {
    pub fn duplicate_bytes(&self) -> u128 {
        u128::from(self.size) * self.members.saturating_sub(1) as u128
    }
}

// Never pass the original, replaceable path to the Shell. Move the verified
// handle into a fresh sibling directory and retain the original leaf name.
// Restoration is exclusive. Never recursively remove a staging directory.
pub(super) fn staged_recycle(
    root: &File,
    row: &Row,
    file: File,
    recovery: &crate::Recovery,
    keeper: &Path,
    recycle: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    let original = row.info.ok_or_else(|| invalid("Missing identity"))?;
    let name = row
        .path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| invalid("Invalid name"))?;
    let parent = row.path.parent().ok_or_else(|| invalid("Missing parent"))?;
    let id = windows_core::GUID::new()?.to_u128();
    let leaf = format!(".anova-recycle-{id:032x}");
    let dir = parent.join(&leaf);
    let path = dir.join(name);
    if path.as_os_str().encode_wide().count() >= 260 {
        return Err(invalid("Staged path exceeds Shell limit"));
    }
    let stage = &native::relative(root, &leaf, Mode::Folder)?;
    let result = (|| {
        let ticket = recovery.begin(
            crate::RecoveryAction::RecycleDuplicate,
            Some(keeper),
            Some(&row.path),
            Some(&path),
        )?;
        native::publish(&file, stage, name)?;
        drop(file);
        let attempt = (|| {
            let held = native::relative(stage, name, Mode::RecycleRead)?;
            let snapshot = stamp(&held)?;
            if native::allocation(&held)?.1 != 1
                || snapshot.id != original.id
                || snapshot.modified != original.modified
                || snapshot.length != original.length
            {
                return Err(invalid("Staged object changed"));
            }
            native::require_unnamed(&held)?;
            recycle(&path)
        })();
        if let Err(error) = attempt {
            let restore = (|| {
                let retry = native::relative(stage, name, Mode::Rename)?;
                if stamp(&retry)?.id != original.id {
                    return Err(invalid("Staged identity changed"));
                }
                native::publish(&retry, root, name)
            })();
            if let Err(reason) = restore {
                ticket.retain();
                return Err(io::Error::other(format!(
                    "{error}. Restore failed: {reason}. Check {} and the Recycle Bin",
                    path.display()
                )));
            }
            return Err(error);
        }
        Ok(())
    })();
    let cleanup = native::discard(stage);
    result?;
    cleanup.map_err(|e| io::Error::other(format!("Recycled, inspect {}: {e}", dir.display())))
}
