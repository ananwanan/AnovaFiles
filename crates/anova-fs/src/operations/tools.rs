use super::{
    guard, invalid,
    native::{self, Mode, stamp},
};
use anova_core::{FileStamp, tools::*};
use sha2::Digest;
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
#[derive(Clone, Debug)]
pub struct Row {
    pub path: PathBuf,
    pub info: Option<FileStamp>,
    pub size: u64,
    pub allocated: Option<u64>,
    pub links: u32,
    pub detail: String,
    pub digest: String,
    pub group: usize,
    pub marked: bool,
    pub files: u64,
    pub dirs: u64,
}
impl Row {
    fn error(path: PathBuf, e: impl std::fmt::Display) -> Self {
        Self {
            path,
            info: None,
            size: 0,
            allocated: None,
            links: 0,
            detail: format!("Error: {e}"),
            digest: String::new(),
            group: 0,
            marked: false,
            files: 0,
            dirs: 0,
        }
    }
    pub fn directory(&self) -> bool {
        self.info.is_some_and(|s| s.directory)
    }
}
#[derive(Default, Clone)]
pub struct Job {
    pub cancel: Arc<AtomicBool>,
    pub progress: Option<async_channel::Sender<String>>,
    pub shallow: bool,
    pub hidden: bool,
    pub system: bool,
    pub algorithms: [bool; 6],
    pub argument: String,
}
impl Job {
    fn check(&self) -> io::Result<()> {
        if self.cancel.load(Ordering::Relaxed) {
            Err(io::Error::other("Cancelled"))
        } else {
            Ok(())
        }
    }
    fn report(&self, msg: String) {
        if let Some(tx) = &self.progress {
            let _ = tx.try_send(msg);
        }
    }
    pub fn scan(&self, roots: Vec<PathBuf>) -> io::Result<Vec<Row>> {
        let mut pending: BTreeSet<_> = roots.into_iter().collect();
        let mut seen = HashSet::new();
        let mut bytes = 0u64;
        let mut files = 0usize;
        let mut rows = vec![];
        while let Some(p) = pending.pop_first() {
            self.check()?;
            if rows.len() % 128 == 0 {
                self.report(format!(
                    "Partial • {files} files • {} folders • {bytes} logical B • {}",
                    seen.len(),
                    p.display()
                ))
            }
            let result = (|| {
                let f = open(&p, Mode::Inspect)?;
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
                    bytes = bytes.saturating_add(info.length);
                    files += 1;
                }
                rows.push(Row {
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
                    let _pins = native::batch_parents(&p)?;
                    for entry in fs::read_dir(&p)? {
                        self.check()?;
                        match entry {
                            Ok(e) => {
                                if !self.shallow || !e.file_type()?.is_dir() {
                                    pending.insert(e.path());
                                }
                            }
                            Err(e) => rows.push(Row::error(p.clone(), e)),
                        }
                    }
                }
                Ok::<_, io::Error>(())
            })();
            if let Err(e) = result {
                rows.push(Row::error(p, e))
            }
        }
        self.check()?;
        Ok(rows)
    }
}
fn open(p: &Path, mode: Mode) -> io::Result<File> {
    if p.parent().is_none() {
        return native::batch_parents(p)?
            .pop()
            .ok_or_else(|| invalid("Missing root"));
    }
    guard(p)?;
    let chain = native::batch_parents(p.parent().ok_or_else(|| invalid("Missing parent"))?)?;
    native::relative(
        chain.last().ok_or_else(|| invalid("Missing parent"))?,
        p.file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| invalid("Unsupported name"))?,
        mode,
    )
}

fn source(r: &Row) -> io::Result<File> {
    let f = open(&r.path, Mode::Source)?;
    check_stamp(&f, r)?;
    Ok(f)
}
fn check_stamp(f: &File, r: &Row) -> io::Result<()> {
    if Some(stamp(f)?) != r.info {
        return Err(invalid("Changed"));
    }
    Ok(())
}
impl Job {
    fn hash(&self, r: &Row, a: [bool; 6]) -> io::Result<Vec<(usize, String)>> {
        let mut f = source(r)?;
        let mut sha = sha2::Sha256::new();
        let mut crc = crc32fast::Hasher::new();
        let mut md = md5::Md5::new();
        let mut one = sha1::Sha1::new();
        let mut big = sha2::Sha512::new();
        let mut b = blake3::Hasher::new();
        let mut buf = vec![0; 262144];
        let mut total = 0u64;
        loop {
            self.check()?;
            let n = f.read(&mut buf)?;
            if n == 0 {
                break;
            }
            let bytes = &buf[..n];
            total = total.saturating_add(n as u64);
            if total.is_multiple_of(8388608) {
                self.report(format!("Hashing {} bytes • {}", total, r.path.display()))
            }
            if a[0] {
                sha.update(bytes)
            }
            if a[1] {
                crc.update(bytes)
            }
            if a[2] {
                md.update(bytes)
            }
            if a[3] {
                one.update(bytes)
            }
            if a[4] {
                big.update(bytes)
            }
            if a[5] {
                b.update(bytes);
            }
        }
        check_stamp(&f, r)?;
        check_stamp(&open(&r.path, Mode::Inspect)?, r)?;
        if total != r.size {
            return Err(invalid("Changed length"));
        }
        let mut out = vec![];
        if a[0] {
            out.push((0, format!("{:x}", sha.finalize())))
        }
        if a[1] {
            out.push((1, format!("{:08x}", crc.finalize())))
        }
        if a[2] {
            out.push((2, format!("{:x}", md.finalize())))
        }
        if a[3] {
            out.push((3, format!("{:x}", one.finalize())))
        }
        if a[4] {
            out.push((4, format!("{:x}", big.finalize())))
        }
        if a[5] {
            out.push((5, b.finalize().to_hex().to_string()))
        }
        Ok(out)
    }
    pub fn checksums(&self, roots: Vec<PathBuf>, manifest: bool) -> io::Result<Vec<Row>> {
        let mut out = vec![];
        let mut expectations = BTreeMap::new();
        let selected = self
            .algorithms
            .iter()
            .position(|x| *x)
            .ok_or_else(|| invalid("Select an algorithm"))?;
        let verify = manifest || !self.argument.is_empty();
        if verify && self.algorithms.iter().filter(|x| **x).count() != 1 {
            return Err(invalid("Choose one verification algorithm"));
        }
        let roots = if manifest {
            let p = Path::new(&self.argument);
            let parent = p
                .parent()
                .ok_or_else(|| invalid("Use absolute manifest path"))?;
            let mut text = String::new();
            let n = open(p, Mode::Source)?
                .take(8388609)
                .read_to_string(&mut text)?;
            if n > 8388608 {
                return Err(invalid("Manifest exceeds 8 MiB"));
            }
            for (i, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
                self.check()?;
                let Some((name, alg, hex)) = parse_line(line, selected) else {
                    out.push(Row::error(p.into(), format!("Malformed line {}", i + 1)));
                    continue;
                };
                let path = parent.join(name);
                if expectations
                    .entry(path)
                    .or_insert_with(BTreeMap::new)
                    .insert(alg, hex)
                    .is_some()
                {
                    return Err(invalid("Duplicate manifest entry"));
                }
            }
            expectations.keys().cloned().collect()
        } else {
            if verify && !valid(&self.argument, selected) {
                return Err(invalid("Invalid expected checksum"));
            }
            roots
        };
        let rows = if manifest {
            let mut v = vec![];
            for p in roots {
                self.check()?;
                match open(&p, Mode::Inspect).and_then(|f| stamp(&f)) {
                    Ok(s) if !s.directory => {
                        let mut r = Row::error(p, "");
                        r.info = Some(s);
                        r.size = s.length;
                        v.push(r)
                    }
                    Ok(_) => out.push(Row::error(p, "Directory")),
                    Err(e) => out.push(Row::error(p, e)),
                }
            }
            v
        } else {
            self.scan(roots)?
        };
        for (i, r) in rows.into_iter().enumerate() {
            self.check()?;
            if r.directory() {
                continue;
            }
            if r.info.is_none() {
                out.push(r);
                continue;
            }
            if i % 64 == 0 {
                self.report(format!("Checksums {i} • {}", r.path.display()))
            }
            let mut a = self.algorithms;
            let entries = expectations.get(&r.path);
            if let Some(map) = entries {
                a = std::array::from_fn(|i| map.contains_key(&i))
            }
            match self.hash(&r, a) {
                Ok(values) => {
                    for (index, digest) in values {
                        let expected = entries
                            .and_then(|m| m.get(&index))
                            .unwrap_or(&self.argument);
                        let mut row = r.clone();
                        row.detail = format!(
                            "{} {}",
                            ALGORITHMS[index].0,
                            if !verify {
                                "Completed"
                            } else if digest.eq_ignore_ascii_case(expected) {
                                "Matched"
                            } else {
                                "Mismatched"
                            }
                        );
                        row.digest = digest;
                        out.push(row)
                    }
                }
                Err(e) => out.push(Row::error(r.path, e)),
            }
        }
        self.check()?;
        Ok(out)
    }
    pub fn export(&self, rows: &[Row]) -> io::Result<()> {
        let p = Path::new(&self.argument);
        guard(p)?;
        let parent = p.parent().ok_or_else(|| invalid("Missing parent"))?;
        let _pins = native::batch_parents(parent)?;
        let mut f = tempfile::NamedTempFile::new_in(parent)?;
        let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("");
        if ext == "csv" {
            writeln!(f, "Path,Logical,Allocated,Status,Digest,Group")?
        }
        if ext == "json" {
            write!(f, "[")?
        }
        for (i, r) in rows.iter().enumerate() {
            self.check()?;
            let path = r.path.to_str().ok_or_else(|| invalid("Non Unicode path"))?;
            match ext {
                "csv" => writeln!(
                    f,
                    "\"{}\",{},{},\"'{}\",\"'{}\",{}",
                    path.replace('"', "\"\""),
                    r.size,
                    r.allocated.map(|x| x.to_string()).unwrap_or_default(),
                    r.detail.replace('"', "\"\""),
                    r.digest,
                    r.group
                )?,
                "json" => {
                    if i > 0 {
                        write!(f, ",")?
                    }
                    serde_json::to_writer(
                        &mut f,
                        &serde_json::json!({"path":path,"logical":r.size,"allocated":r.allocated,"status":r.detail,"digest":r.digest,"group":r.group}),
                    )?
                }
                _ => {
                    let name = r
                        .path
                        .strip_prefix(parent)
                        .ok()
                        .and_then(|x| x.to_str())
                        .ok_or_else(|| invalid("Save manifest above input files"))?;
                    if r.digest.is_empty() || r.group != 0 || name.contains(['\r', '\n']) {
                        return Err(invalid("Requires successful checksums"));
                    }
                    writeln!(
                        f,
                        "{} ({}) = {}",
                        r.detail.split_whitespace().next().unwrap_or_default(),
                        name,
                        r.digest
                    )?
                }
            }
        }
        if ext == "json" {
            write!(f, "]")?
        }
        f.flush()?;
        self.check()?;
        f.persist_noclobber(p)?;
        Ok(())
    }
}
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
            if x[..n] != y[..n] {
                return Ok(false);
            }
            left -= n as u64
        }
        Ok(true)
    }
    pub fn duplicates(&self, roots: Vec<PathBuf>) -> io::Result<Vec<Row>> {
        let filter = DuplicateFilter::parse(&self.argument).map_err(invalid)?;
        let mut sizes = BTreeMap::<_, Vec<Row>>::new();
        let mut ids = HashSet::new();
        let mut out = vec![];
        for mut r in self.scan(roots)? {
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
        let mut group = 0;
        for (size, rows) in sizes {
            self.check()?;
            if rows.len() < 2 {
                continue;
            }
            self.report(format!("Hashing {} candidates of {size} B", rows.len()));
            let mut buckets = BTreeMap::<String, Vec<Vec<Row>>>::new();
            for mut r in rows {
                let result = (|| {
                    let digest = self
                        .hash(&r, [true, false, false, false, false, false])?
                        .remove(0)
                        .1;
                    r.digest = digest.clone();
                    let parts = buckets.entry(digest).or_default();
                    for part in parts.iter_mut() {
                        let a = source(&part[0])?;
                        let b = source(&r)?;
                        if self.equal(&a, &b, size)? {
                            check_stamp(&a, &part[0])?;
                            check_stamp(&b, &r)?;
                            part.push(r.clone());
                            return Ok::<_, io::Error>(());
                        }
                    }
                    parts.push(vec![r.clone()]);
                    Ok(())
                })();
                if let Err(e) = result {
                    out.push(Row::error(r.path, e))
                }
            }
            for mut part in buckets.into_values().flatten().filter(|p| p.len() > 1) {
                group += 1;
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
                    r.group = group;
                    r.detail = format!(
                        "#{group} • {count} verified • {} links • keep first saves ~{} B",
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
        shell_job(|| self.recycle_pair(target, keep, true))
    }
    fn recycle_pair(&self, target: &Row, keep: &Row, execute: bool) -> io::Result<()> {
        let info = target.info.ok_or_else(|| invalid("Missing metadata"))?;
        if target.links != 1
            || keep
                .info
                .is_none_or(|s| s.id == info.id || s.length != info.length)
        {
            return Err(invalid("Independent copy required"));
        }
        let _pins = native::batch_parents(
            keep.path
                .parent()
                .ok_or_else(|| invalid("Missing parent"))?,
        )?;
        let _target = native::batch_parents(
            target
                .path
                .parent()
                .ok_or_else(|| invalid("Missing parent"))?,
        )?;
        let a = source(keep)?;
        let b = source(target)?;
        if !self.equal(&a, &b, info.length)? {
            return Err(invalid("Contents changed"));
        }
        check_stamp(&a, keep)?;
        check_stamp(&b, target)?;
        drop(b);
        self.check()?;
        if execute {
            crate::windows::shell(&target.path, true)
        } else {
            Ok(())
        }
    }
}
impl Job {
    pub fn usage(&self, roots: Vec<PathBuf>) -> io::Result<Vec<Row>> {
        let mut rows = self.scan(roots)?;
        let mut dirs = BTreeMap::new();
        let mut ids = HashSet::new();
        self.report("Aggregating storage".into());
        for (i, r) in rows.iter_mut().enumerate() {
            self.check()?;
            if r.directory() {
                dirs.insert(r.path.clone(), i);
            } else if let Some(info) = r.info
                && !ids.insert(info.id)
            {
                r.allocated = Some(0);
                r.detail = "Hard link • counted elsewhere".into()
            }
        }
        for i in (0..rows.len()).rev() {
            self.check()?;
            let (before, after) = rows.split_at_mut(i);
            let child = &mut after[0];
            if child.directory() {
                child.detail = format!("{} files • {} folders", child.files, child.dirs)
            }
            if let Some(&parent) = child.path.parent().and_then(|p| dirs.get(p)) {
                let Some(r) = before.get_mut(parent) else {
                    continue;
                };
                r.size = r.size.saturating_add(child.size);
                r.files = r.files.saturating_add(child.files);
                r.dirs = r
                    .dirs
                    .saturating_add(child.dirs)
                    .saturating_add(u64::from(child.directory()));
                r.allocated = r
                    .allocated
                    .zip(child.allocated)
                    .and_then(|(a, b)| a.checked_add(b));
            }
        }
        for row in &mut rows {
            if row.directory()
                && row.path.parent().is_none()
                && let Ok((total, free)) = crate::windows::capacity(&row.path)
            {
                let used = total.saturating_sub(free);
                row.detail.push_str(&format!(
                    " • drive {total} B • free {free} B • used {used} B"
                ));
                if let Some(bytes) = row.allocated {
                    row.detail
                        .push_str(&format!(" • unaccounted {} B", used.saturating_sub(bytes)))
                }
            }
        }
        Ok(rows)
    }
    pub fn view(
        &self,
        rows: &[Row],
        folder: Option<&Path>,
        allocated: bool,
        filter: &str,
    ) -> io::Result<Vec<Row>> {
        let mut view = vec![];
        let filter = filter.to_lowercase();
        for r in rows {
            self.check()?;
            if folder.is_none_or(|p| r.path.parent() == Some(p))
                && (filter.is_empty() || r.path.to_string_lossy().to_lowercase().contains(&filter))
            {
                view.push(r.clone())
            }
        }
        view.sort_by_key(|r| std::cmp::Reverse(if allocated { r.allocated } else { Some(r.size) }));
        self.check()?;
        Ok(view)
    }
}

impl Job {
    pub fn launch(&self, row: &Row, parent: bool) -> io::Result<()> {
        shell_job(|| self.open_result(row, parent))
    }
    fn open_result(&self, row: &Row, parent: bool) -> io::Result<()> {
        self.check()?;
        check_stamp(&open(&row.path, Mode::Inspect)?, row)?;
        crate::windows::shell(
            if parent {
                row.path.parent().ok_or_else(|| invalid("No parent"))?
            } else {
                &row.path
            },
            false,
        )
    }
}

impl Job {
    pub fn copy_lines(&self, rows: &[Row]) -> io::Result<String> {
        use std::fmt::Write;
        let mut text = String::new();
        for r in rows {
            self.check()?;
            if r.digest.is_empty() {
                continue;
            }
            writeln!(
                text,
                "{}  {}",
                r.digest,
                r.path.to_str().ok_or_else(|| invalid("Unsupported path"))?
            )
            .map_err(io::Error::other)?;
            if text.len() > 8388608 {
                return Err(invalid("Clipboard limit 8 MiB; export instead"));
            }
        }
        if text.is_empty() {
            return Err(invalid("No hashes"));
        }
        Ok(text)
    }
    pub fn summary(&self, rows: &[Row], mode: &str, allocated: bool) -> io::Result<Vec<Row>> {
        let mut groups = BTreeMap::new();
        let mut result = Vec::new();
        for r in rows {
            self.check()?;
            if r.info.is_none() {
                continue;
            }
            if mode == "Extensions" && !r.directory() {
                let ext = r.path.extension().unwrap_or_default().to_ascii_lowercase();
                let item = groups.entry(ext.clone()).or_insert_with(|| {
                    let mut row = Row::error(PathBuf::from(ext), "");
                    row.allocated = Some(0);
                    row
                });
                item.size = item.size.saturating_add(r.size);
                item.allocated = item
                    .allocated
                    .zip(r.allocated)
                    .and_then(|(a, b)| a.checked_add(b));
                item.files += 1;
            } else if (mode == "Files" && !r.directory()) || (mode == "Folders" && r.directory()) {
                result.push(r.clone())
            }
        }
        for mut row in groups.into_values() {
            row.detail = format!("Extension • {} files", row.files);
            result.push(row)
        }
        result
            .sort_by_key(|r| std::cmp::Reverse(if allocated { r.allocated } else { Some(r.size) }));
        Ok(result)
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
        let mut done = 0;
        for r in rows.iter().filter(|r| r.marked) {
            let keep = retained
                .get(&r.group)
                .ok_or_else(|| invalid("No retained copy"))?;
            self.report(format!("Checking {}", r.path.display()));
            self.recycle_pair(r, keep, execute).map_err(|e| {
                io::Error::other(format!("{done} processed; {}: {e}", r.path.display()))
            })?;
            done += 1
        }
        if done == 0 {
            return Err(invalid("Mark independent copies first"));
        }
        Ok(done)
    }
}

// GPUI pool threads may already use a multithreaded COM apartment.
// Use one fresh thread for the entire Shell job, including all marked rows.
fn shell_job<T: Send>(work: impl FnOnce() -> io::Result<T> + Send) -> io::Result<T> {
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .name("advanced-shell".into())
            .spawn_scoped(scope, work)?
            .join()
            .map_err(|_| io::Error::other("Shell worker stopped"))?
    })
}

impl Job {
    pub fn sorted(&self, rows: &[Row], mode: &str) -> io::Result<Vec<Row>> {
        let mut result = Vec::with_capacity(rows.len());
        for r in rows {
            self.check()?;
            result.push(r.clone())
        }
        match mode {
            "Reverse" => result.reverse(),
            "By name" => result.sort_by(|a, b| a.path.file_name().cmp(&b.path.file_name())),
            "By size" => result.sort_by_key(|r| std::cmp::Reverse(r.size)),
            "By date" => result.sort_by_key(|r| std::cmp::Reverse(r.info.map(|s| s.modified))),
            "By group" => result.sort_by_key(|r| r.group),
            _ => result.sort_by(|a, b| a.path.cmp(&b.path)),
        }
        self.check()?;
        Ok(result)
    }
}
