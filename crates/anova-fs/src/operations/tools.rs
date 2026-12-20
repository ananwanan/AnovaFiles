use super::{
    invalid,
    native::{self, Mode, stamp},
    validate_components,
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
            _ if e.to_string().starts_with("Skipped")
                || e.to_string().to_ascii_lowercase().contains("reparse") =>
            {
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
    pub discovered_files: AtomicU64,
    pub discovered_dirs: AtomicU64,
    pub skipped: AtomicU64,
    pub failed: AtomicU64,
    pub logical_bytes: AtomicU64,
    pub enumeration_us: AtomicU64,
    pub grouping_us: AtomicU64,
    pub hashing_us: AtomicU64,
    pub comparison_us: AtomicU64,
    pub aggregation_us: AtomicU64,
    pub hashed: AtomicU64,
    pub hashed_bytes: AtomicU64,
    pub compared_bytes: AtomicU64,
    pub groups: AtomicU64,
    pub recycled: AtomicU64,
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
}

mod scan;
use scan::open;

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
mod checksums;
mod duplicates;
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
#[cfg(test)]
mod safety_tests {
    use super::duplicates::staged_recycle;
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
            let parent = native::tool_parents(root.path())?;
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
