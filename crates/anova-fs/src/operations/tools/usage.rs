use super::*;
impl Job {
    pub fn usage(&self, roots: Vec<PathBuf>) -> io::Result<Vec<Row>> {
        self.aggregate(self.walk(roots, false, true)?)
    }

    fn aggregate(&self, mut rows: Vec<Row>) -> io::Result<Vec<Row>> {
        let aggregation_start = std::time::Instant::now();
        let mut dirs = std::collections::HashMap::new();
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
        // A failed directory listing can leave both the directory and an
        // error row at the same path. Attribute the error to that directory.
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
            if child.directory() && child.incomplete > 0 {
                child
                    .detail
                    .push_str(&format!(" • partial: {} unavailable", child.incomplete));
                child.allocated = None;
            }
            let own = child
                .info
                .is_none()
                .then(|| dirs.get(&child.path))
                .flatten();
            if let Some(&parent) = own.or_else(|| child.path.parent().and_then(|p| dirs.get(p))) {
                let Some(r) = before.get_mut(parent) else {
                    continue;
                };
                if !child.directory() {
                    r.direct = r.direct.saturating_add(child.size)
                }
                r.incomplete = r.incomplete.saturating_add(child.incomplete);
                if let Some(size) = r.size.checked_add(child.size) {
                    r.size = size;
                } else {
                    r.size = u64::MAX;
                    r.incomplete = r.incomplete.saturating_add(1);
                }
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
            self.check()?;
            if row.directory()
                && row.path.parent().is_none()
                && let Ok((total, free)) = crate::windows::capacity(&row.path)
            {
                let used = total.saturating_sub(free);
                row.detail.push_str(&format!(
                    " • drive {total} B • free {free} B • used {used} B"
                ));
                row.detail
                    .push_str(&format!(" • scanned {} logical B", row.size));
                if let Some(bytes) = row.allocated {
                    row.detail.push_str(&format!(
                        " • scanned {bytes} allocated B • unaccounted {} B",
                        used.saturating_sub(bytes)
                    ))
                } else {
                    row.detail
                        .push_str(" • allocation and unaccounted space unknown")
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
            if folder
                .is_none_or(|p| r.path.parent() == Some(p) || (r.info.is_none() && r.path == p))
                && (filter.is_empty() || r.path.to_string_lossy().to_lowercase().contains(&filter))
            {
                view.push(r.clone())
            }
        }
        self.report("Building storage view".into());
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
    pub fn summary(&self, rows: &[Row], mode: &str, allocated: bool) -> io::Result<Vec<Row>> {
        let mut groups = BTreeMap::new();
        let mut result = Vec::new();
        for r in rows {
            self.check()?;
            if mode == "Roots" {
                if r.depth == 0 {
                    result.push(r.clone())
                }
                continue;
            }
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
                item.incomplete = 0;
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

#[test]
fn unavailable_allocation_overflow_and_denied_descendants() -> io::Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    fs::write(root.join("a"), b"a")?;
    fs::write(root.join("b"), b"b")?;
    let job = Job::default();
    let mut data = job.scan(vec![root.into()])?;
    data[1].size = u64::MAX;
    data[1].allocated = None;
    data.push(Row::error(root.join("missing"), "denied"));
    let rows = job.aggregate(data)?;
    assert_eq!(rows[0].size, u64::MAX);
    assert_eq!(rows[0].incomplete, 2);
    assert_eq!(rows[0].allocated, None);
    Ok(())
}

#[derive(Default)]
pub struct MapData {
    pub top: Vec<(usize, u128)>,
    pub total: u128,
    pub unknown: usize,
}

impl Job {
    pub fn map_data(&self, rows: &[Row], allocated: bool) -> io::Result<MapData> {
        use std::{cmp::Reverse, collections::BinaryHeap};
        let mut largest = BinaryHeap::new();
        let mut data = MapData::default();
        for (i, row) in rows.iter().enumerate() {
            self.check()?;
            let size = if allocated {
                row.allocated
            } else {
                row.info.map(|_| row.size)
            };
            let Some(n) = size else {
                data.unknown += 1;
                continue;
            };
            if n > 0 {
                data.total += u128::from(n);
                largest.push(Reverse((n, Reverse(i))));
                if largest.len() > 48 {
                    largest.pop();
                }
            }
        }
        data.top = largest
            .into_sorted_vec()
            .into_iter()
            .map(|Reverse((n, Reverse(i)))| (i, u128::from(n)))
            .collect();
        Ok(data)
    }
}
