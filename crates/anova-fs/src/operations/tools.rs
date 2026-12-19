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
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};
#[derive(Clone, Debug)]
pub struct Row {
    pub state: ResultState,
    pub direct: u64,
    pub depth: usize,
    pub members: usize,
    pub savings: Option<u64>,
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
            state: ResultState::Failed,
            direct: 0,
            depth: 0,
            members: 0,
            savings: None,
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
    fn failure(path: PathBuf, e: io::Error) -> Self {
        let state = match e.kind() {
            io::ErrorKind::NotFound => ResultState::Missing,
            _ if e.to_string().starts_with("Changed") => ResultState::Changed,
            _ if e.to_string().starts_with("Skipped") || e.to_string().contains("reparse") => {
                ResultState::Skipped
            }
            _ if e.to_string() == "Cancelled" => ResultState::Cancelled,
            _ => ResultState::Failed,
        };
        let mut r = Self::error(path, e);
        r.state = state;
        r.detail = format!("{state:?} • {}", r.detail);
        r
    }
    pub fn directory(&self) -> bool {
        self.info.is_some_and(|s| s.directory)
    }
}
#[derive(Default, Debug)]
pub struct Measurements {
    pub enumeration_us: AtomicU64,
    pub grouping_us: AtomicU64,
    pub hashing_us: AtomicU64,
    pub comparison_us: AtomicU64,
    pub aggregation_us: AtomicU64,
    pub hashed: AtomicU64,
    pub hashed_bytes: AtomicU64,
    pub compared_bytes: AtomicU64,
    pub groups: AtomicU64,
}
fn elapsed(start: std::time::Instant) -> u64 {
    start.elapsed().as_micros().try_into().unwrap_or(u64::MAX)
}
#[derive(Default, Clone)]
pub struct Job {
    pub metrics: Arc<Measurements>,
    pub cancel: Arc<AtomicBool>,
    pub progress: Option<async_channel::Sender<(String, Vec<Row>)>>,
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
            let _ = tx.try_send((msg, vec![]));
        }
    }
    fn batch(&self, stage: String, rows: &[Row]) {
        if let Some(tx) = &self.progress
            && !tx.is_full()
        {
            let recent = &rows[rows.len().saturating_sub(64)..];
            let _ = tx.try_send((stage, recent.to_vec()));
        }
    }
    pub fn scan(&self, roots: Vec<PathBuf>) -> io::Result<Vec<Row>> {
        let start = std::time::Instant::now();
        let mut pending: BTreeSet<_> = roots.into_iter().collect();
        let mut seen = HashSet::new();
        let mut bytes = 0u64;
        let mut files = 0usize;
        let mut rows = vec![];
        while let Some(p) = pending.pop_first() {
            self.check()?;
            if rows.len() % 128 == 0 {
                self.batch(
                    format!(
                        "Partial • {files} files • {} folders • {bytes} logical B • {}",
                        seen.len(),
                        p.display()
                    ),
                    &rows,
                )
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
                    state: ResultState::Completed,
                    direct: 0,
                    depth: 0,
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
                rows.push(Row::failure(p, e))
            }
        }
        self.check()?;
        self.metrics
            .enumeration_us
            .store(elapsed(start), Ordering::Relaxed);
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
        let start = std::time::Instant::now();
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
            self.metrics
                .hashed_bytes
                .fetch_add(n as u64, Ordering::Relaxed);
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
        self.metrics.hashed.fetch_add(1, Ordering::Relaxed);
        self.metrics
            .hashing_us
            .fetch_add(elapsed(start), Ordering::Relaxed);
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
                        r.state = ResultState::Pending;
                        r.info = Some(s);
                        r.size = s.length;
                        v.push(r)
                    }
                    Ok(_) => out.push(Row::error(p, "Directory")),
                    Err(e) => out.push(Row::failure(p, e)),
                }
            }
            v
        } else {
            self.scan(roots)?
        };
        for (i, mut r) in rows.into_iter().enumerate() {
            self.check()?;
            if r.directory() {
                continue;
            }
            if r.info.is_none() {
                out.push(r);
                continue;
            }
            if i % 64 == 0 {
                self.batch(format!("Checksums {i} • {}", r.path.display()), &out)
            }
            let mut a = self.algorithms;
            let entries = expectations.get(&r.path);
            if let Some(map) = entries {
                a = std::array::from_fn(|i| map.contains_key(&i))
            }
            r.state = ResultState::Calculating;
            match self.hash(&r, a) {
                Ok(values) => {
                    for (index, digest) in values {
                        let expected = entries
                            .and_then(|m| m.get(&index))
                            .unwrap_or(&self.argument);
                        let mut row = r.clone();
                        row.state = if !verify {
                            ResultState::Completed
                        } else if digest.eq_ignore_ascii_case(expected) {
                            ResultState::Matched
                        } else {
                            ResultState::Mismatched
                        };
                        row.detail = format!("{} {:?}", ALGORITHMS[index].0, row.state);
                        row.digest = digest;
                        out.push(row)
                    }
                }
                Err(e) => out.push(Row::failure(r.path, e)),
            }
        }
        self.check()?;
        Ok(out)
    }
    pub fn export(&self, rows: &[Row]) -> io::Result<()> {
        self.export_checked(rows, None)
    }
    pub fn existing_output(&self) -> io::Result<Option<FileStamp>> {
        let path = Path::new(&self.argument);
        guard(path)?;
        match open(path, Mode::Inspect).and_then(|f| stamp(&f)) {
            Ok(info) if info.directory => Err(invalid("Choose a file, not a directory")),
            Ok(info) => Ok(Some(info)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
    pub fn export_checked(&self, rows: &[Row], approved: Option<FileStamp>) -> io::Result<()> {
        if rows.is_empty() {
            return Err(invalid("No rows to export"));
        }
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
                        &serde_json::json!({"path":path,"logical":r.size,"allocated":r.allocated,"state":format!("{:?}",r.state),"direct":r.direct,"files":r.files,"folders":r.dirs,"links":r.links,"modified":r.info.map(|s|s.modified),"savings":r.savings,"status":r.detail,"digest":r.digest,"group":r.group}),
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
        f.as_file().sync_all()?;
        self.check()?;
        if let Some(expected) = approved {
            let original = open(p, Mode::Rename)?;
            if stamp(&original)? != expected || expected.directory {
                return Err(invalid("Destination changed since confirmation"));
            }
            let root = _pins.last().ok_or_else(|| invalid("Missing parent"))?;
            let name = p
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or_else(|| invalid("Unsupported name"))?;
            let backup = tempfile::Builder::new()
                .prefix(".anova-export-")
                .tempdir_in(parent)?
                .keep();
            let result = (|| {
                let chain = native::batch_parents(&backup)?;
                let dir = chain.last().ok_or_else(|| invalid("Missing backup"))?;
                self.check()?;
                native::publish(&original, dir, name)?;
                if let Err(e) = f.persist_noclobber(p) {
                    native::publish(&original, root, name).map_err(|err| {
                        io::Error::other(format!(
                            "{e}. Restore failed: {err}. Original in {}",
                            backup.display()
                        ))
                    })?;
                    return Err(e.error);
                }
                native::discard(&original).map_err(|e| {
                    io::Error::other(format!(
                        "Published. Previous file in {}: {e}",
                        backup.display()
                    ))
                })
            })();
            drop(original);
            let cleanup = fs::remove_dir(&backup);
            result?;
            cleanup?;
        } else {
            f.persist_noclobber(p)?;
        }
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
    fn partition(&self, parts: &mut Vec<Vec<Row>>, r: &Row, size: u64) -> io::Result<()> {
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
            for mut r in rows {
                let result = (|| {
                    let digest = self
                        .hash(&r, [true, false, false, false, false, false])?
                        .remove(0)
                        .1;
                    r.digest = digest.clone();
                    let parts = buckets.entry(digest).or_default();
                    let start = std::time::Instant::now();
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
        let target_chain = native::batch_parents(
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
        if !self.equal(&a, &b, info.length)? {
            return Err(invalid("Contents changed"));
        }
        check_stamp(&a, keep)?;
        check_stamp(&b, target)?;
        self.check()?;
        if execute {
            let root = target_chain
                .last()
                .ok_or_else(|| invalid("Missing target parent"))?;
            staged_recycle(root, target, b, |path| crate::windows::shell(path, true))
        } else {
            Ok(())
        }
    }
}
impl Job {
    pub fn usage(&self, roots: Vec<PathBuf>) -> io::Result<Vec<Row>> {
        let mut rows = self.scan(roots)?;
        let aggregation_start = std::time::Instant::now();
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
                child.detail = format!(
                    "{} files • {} folders • {} direct B",
                    child.files, child.dirs, child.direct
                )
            }
            if let Some(&parent) = child.path.parent().and_then(|p| dirs.get(p)) {
                let Some(r) = before.get_mut(parent) else {
                    continue;
                };
                if !child.directory() {
                    r.direct = r.direct.saturating_add(child.size)
                }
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
        let total = rows
            .iter()
            .filter(|r| !r.directory())
            .map(|r| u128::from(r.size))
            .sum::<u128>();
        for i in 0..rows.len() {
            self.check()?;
            let parent = rows[i].path.parent().and_then(|p| dirs.get(p)).copied();
            let parent_size = parent.map_or(total, |j| u128::from(rows[j].size));
            rows[i].depth = parent.map_or(0, |j| rows[j].depth + 1);
            let row = &mut rows[i];
            if row.info.is_some() && total > 0 && parent_size > 0 {
                row.detail.push_str(&format!(
                    " • {:.2}% parent • {:.2}% scanned (logical)",
                    row.size as f64 * 100. / parent_size as f64,
                    row.size as f64 * 100. / total as f64
                ));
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
        self.metrics
            .aggregation_us
            .store(elapsed(aggregation_start), Ordering::Relaxed);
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
        self.order(view, |a, b| {
            if allocated {
                b.allocated.cmp(&a.allocated)
            } else {
                b.size.cmp(&a.size)
            }
        })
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
                item.state = ResultState::Completed;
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
        self.order(result, |a, b| {
            if allocated {
                b.allocated.cmp(&a.allocated)
            } else {
                b.size.cmp(&a.size)
            }
        })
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
        if mode == "Reverse" {
            result.reverse();
            return Ok(result);
        }
        self.order(result, |a, b| match mode {
            "By name" => a.path.file_name().cmp(&b.path.file_name()),
            "By size" => b.size.cmp(&a.size),
            "By date" => b.info.map(|x| x.modified).cmp(&a.info.map(|x| x.modified)),
            "By group" => a.group.cmp(&b.group),
            "Members" => b.members.cmp(&a.members).then(a.group.cmp(&b.group)),
            "Duplicate bytes" => b
                .duplicate_bytes()
                .cmp(&a.duplicate_bytes())
                .then(a.group.cmp(&b.group)),
            "Reclaimable" => b.savings.cmp(&a.savings).then(a.group.cmp(&b.group)),
            _ => a.path.cmp(&b.path),
        })
    }
    fn order(
        &self,
        mut rows: Vec<Row>,
        compare: impl Fn(&Row, &Row) -> std::cmp::Ordering,
    ) -> io::Result<Vec<Row>> {
        // Sort bounded runs and merge stably. Cancellation never waits for a full large sort.
        for chunk in rows.chunks_mut(1024) {
            self.check()?;
            chunk.sort_by(&compare)
        }
        let mut width = 1024;
        while width < rows.len() {
            let mut next = Vec::with_capacity(rows.len());
            let mut source = rows.into_iter();
            while source.len() > 0 {
                self.check()?;
                let mut left = source
                    .by_ref()
                    .take(width)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .peekable();
                let mut right = source.by_ref().take(width).peekable();
                while let (Some(a), Some(b)) = (left.peek(), right.peek()) {
                    self.check()?;
                    next.extend(if compare(a, b).is_gt() {
                        right.next()
                    } else {
                        left.next()
                    })
                }
                for item in left.chain(right) {
                    self.check()?;
                    next.push(item)
                }
            }
            rows = next;
            width = width.saturating_mul(2)
        }
        self.check()?;
        Ok(rows)
    }
    pub fn visible(&self, rows: &[Row], collapse: Option<usize>) -> io::Result<Vec<usize>> {
        let mut visible = Vec::new();
        let mut first = true;
        let term = self.argument.to_lowercase();
        for (i, row) in rows.iter().enumerate() {
            self.check()?;
            if let Some(group) = collapse {
                if row.group == group {
                    if !first {
                        continue;
                    }
                    first = false
                }
            } else if !row.path.to_string_lossy().to_lowercase().contains(&term)
                && !row.detail.to_lowercase().contains(&term)
            {
                continue;
            }
            visible.push(i)
        }
        Ok(visible)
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
fn staged_recycle(
    root: &File,
    row: &Row,
    file: File,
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
    let dir = tempfile::Builder::new()
        .prefix(".anova-recycle-")
        .rand_bytes(16)
        .tempdir_in(parent)?
        .keep();
    let path = dir.join(name);
    let result = (|| {
        if path.as_os_str().encode_wide().count() >= 260 {
            return Err(invalid("Staged path exceeds Shell limit"));
        }
        let chain = native::batch_parents(&dir)?;
        let stage = chain.last().ok_or_else(|| invalid("Missing stage"))?;
        native::publish(&file, stage, name)?;
        drop(file);
        let attempt = (|| {
            let held = native::relative(stage, name, Mode::RecycleRead)?;
            let snapshot = stamp(&held)?;
            if snapshot.id != original.id
                || snapshot.modified != original.modified
                || snapshot.length != original.length
            {
                return Err(invalid("Staged object changed"));
            }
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
                return Err(io::Error::other(format!(
                    "{error}. Restore failed: {reason}. Check {} and the Recycle Bin",
                    path.display()
                )));
            }
            return Err(error);
        }
        Ok(())
    })();
    let cleanup = fs::remove_dir(&dir);
    result?;
    cleanup.map_err(|e| io::Error::other(format!("Recycled, inspect {}: {e}", dir.display())))
}

#[cfg(test)]
mod safety_tests {
    use super::*;
    #[test]
    fn partition_with_forced_hash_collisions() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let mut bucket = Vec::new();
        let job = Job::default();
        for index in 0..6 {
            let path = dir.path().join(index.to_string());
            let mut data = vec![0u8; 512 * 1024];
            data[260000] = index % 3;
            fs::write(&path, &data)?;
            let rows = job.scan(vec![path])?;
            job.partition(&mut bucket, &rows[0], data.len() as u64)?;
        }
        assert_eq!(bucket.len(), 3);
        assert!(bucket.iter().all(|v| v.len() == 2));
        Ok(())
    }
    #[test]
    fn staged_failure_restores_without_replacing_competitor() -> io::Result<()> {
        for competitor in [false, true] {
            let root = tempfile::tempdir()?;
            let path = root.path().join("test");
            fs::write(&path, b"original")?;
            let rows = Job::default().scan(vec![path.clone()])?;
            let parent = native::batch_parents(root.path())?;
            let file = open(&path, Mode::VerifiedMove)?;
            let mut recovery = PathBuf::new();
            let result = staged_recycle(parent.last().unwrap(), &rows[0], file, |stage| {
                recovery = stage.to_owned();
                if competitor {
                    fs::write(&path, b"external")?
                }
                Err(invalid("Injected failure"))
            });
            assert!(result.is_err());
            if competitor {
                assert_eq!(fs::read(&path)?, b"external");
                assert_eq!(fs::read(recovery)?, b"original")
            } else {
                assert_eq!(fs::read(&path)?, b"original")
            }
        }
        Ok(())
    }
    #[test]
    fn confirmed_export_is_identity_bound() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let file = root.path().join("data");
        let report = root.path().join("out.json");
        fs::write(&file, b"input")?;
        fs::write(&report, b"previous")?;
        let job = Job {
            argument: report.to_str().unwrap().to_owned(),
            ..Default::default()
        };
        let rows = job.scan(vec![file])?;
        let old = job.existing_output()?;
        fs::write(&report, b"another")?;
        assert!(job.export_checked(&rows, old).is_err());
        assert_eq!(fs::read(&report)?, b"another");
        job.export_checked(&rows, job.existing_output()?)?;
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&fs::read(report)?)?[0]["logical"],
            5
        );
        Ok(())
    }
}
