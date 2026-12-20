use super::*;
use std::{borrow::Cow, io, path::PathBuf};

pub(super) struct Scope {
    pub label: &'static str,
    pub roots: Vec<PathBuf>,
    argument: String,
    algorithms: [bool; 6],
    shallow: bool,
    hidden: bool,
    system: bool,
}

impl Scope {
    fn new(label: &'static str, job: &Job, roots: &[PathBuf]) -> Self {
        Self {
            label,
            roots: roots.to_vec(),
            argument: job.argument.clone(),
            algorithms: job.algorithms,
            shallow: job.shallow,
            hidden: job.hidden,
            system: job.system,
        }
    }
    pub fn restore(&self, job: &mut Job) {
        job.argument.clone_from(&self.argument);
        job.algorithms = self.algorithms;
        job.shallow = self.shallow;
        job.hidden = self.hidden;
        job.system = self.system;
    }
}

fn visible_rows<'a>(
    job: &Job,
    rows: &'a [Row],
    view: Option<&Vec<usize>>,
) -> io::Result<Cow<'a, [Row]>> {
    let Some(view) = view else {
        return Ok(Cow::Borrowed(rows));
    };
    let mut output = Vec::with_capacity(view.len());
    for &i in view {
        if job.cancel.load(Ordering::Relaxed) {
            return Err(io::Error::other("Cancelled"));
        }
        output.push(
            rows.get(i)
                .ok_or_else(|| io::Error::other("View changed"))?
                .clone(),
        );
    }
    Ok(Cow::Owned(output))
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum StorageView {
    #[default]
    Children,
    All,
    Summary(&'static str),
}

pub(super) struct Request {
    pub view: StorageView,
    pub label: &'static str,
    pub job: Job,
    pub old: Arc<Vec<Row>>,
    pub index: usize,
    pub scope: Option<Arc<Scope>>,
    pub filter: Option<Arc<Vec<usize>>>,
    pub all: Arc<Vec<Row>>,
    pub tree: Arc<Vec<usize>>,
    pub location: Option<PathBuf>,
    pub allocated: bool,
    pub overwrite: Option<(String, anova_core::FileStamp)>,
}

pub(super) struct Finished {
    pub result: io::Result<Option<Vec<Row>>>,
    pub all: Arc<Vec<Row>>,
    pub tree: Arc<Vec<usize>>,
    pub location: Option<PathBuf>,
    pub allocated: bool,
    pub map: anova_fs::tools::MapData,
    pub problems: usize,
    pub count: usize,
    pub copy: Option<String>,
    pub prompt: Option<(String, anova_core::FileStamp)>,
    pub scope: Option<Arc<Scope>>,
    pub visible: Option<Vec<usize>>,
    pub estimate: Option<u128>,
}

impl Request {
    pub fn run(self, roots: Vec<PathBuf>, scan: bool) -> Finished {
        let Self {
            label,
            view,
            mut job,
            old,
            index,
            mut scope,
            filter,
            mut all,
            mut tree,
            mut location,
            allocated,
            overwrite,
        } = self;
        let disk = !all.is_empty();
        let mut count = 0;
        let mut copy = None;
        let mut estimate = None;
        let mut prompt = None;
        let mut visible = None;
        let previous_scope = scope.clone();
        let refresh = move |job: &Job| -> std::io::Result<Option<Vec<Row>>> {
            let mut repeat = job.clone();
            let Some(spec) = previous_scope.as_ref() else {
                return Ok(Some(Vec::new()));
            };
            spec.restore(&mut repeat);
            repeat.duplicates(spec.roots.clone()).map(Some)
        };
        let mut result = (|| {
            if scan {
                scope = Some(Arc::new(Scope::new(label, &job, &roots)));
            }
            match label {
                "Recycle one" => {
                    job.review_one(&old, index)?;
                    count = 1;
                    Ok(None)
                }
                "Review marked" | "Confirm marked" => {
                    let execute = label == "Confirm marked";
                    count = job.recycle_marked(&old, execute)?;
                    estimate = old
                        .iter()
                        .filter(|r| r.marked)
                        .try_fold(0u128, |sum, r| Some(sum + u128::from(r.allocated?)));
                    if execute { refresh(&job) } else { Ok(None) }
                }
                "Keep first" | "Keep newest" | "Keep oldest" | "Toggle" | "Clear" | "Invert" => {
                    job.mark(&old, label, index).map(Some)
                }
                "Reverse" | "By name" | "By size" | "By date" | "By path" | "By group"
                | "Members" | "Duplicate bytes" | "Reclaimable" => {
                    let sort = if disk && label == "By size" && allocated {
                        "By allocation"
                    } else {
                        label
                    };
                    job.sorted(&old, sort).map(Some)
                }
                "Copy selection" => {
                    let rows = visible_rows(&job, &old, filter.as_deref())?;
                    let mut text = String::new();
                    for row in rows.iter() {
                        if job.cancel.load(Ordering::Relaxed) {
                            return Err(io::Error::other("Cancelled"));
                        }
                        let path = row
                            .path
                            .to_str()
                            .ok_or_else(|| io::Error::other("Unsupported native name"))?;
                        text.push_str(&format!(
                            "{path}\t{}\t{}\t{}\r\n",
                            row.size, row.detail, row.digest
                        ));
                        if text.len() > 8388608 {
                            return Err(io::Error::other("Clipboard limit 8 MiB. Export instead."));
                        }
                    }
                    count = rows.len();
                    copy = Some(text);
                    Ok(None)
                }
                "Copy all" => {
                    let rows = visible_rows(&job, &old, filter.as_deref())?;
                    count = rows.iter().filter(|r| !r.digest.is_empty()).count();
                    copy = Some(job.copy_lines(&rows)?);
                    Ok(None)
                }
                "Files" | "Folders" | "Extensions" => job.summary(&all, label, allocated).map(Some),
                "Disk Usage" => {
                    let roots = if job.argument.is_empty() {
                        roots
                    } else {
                        vec![job.argument.clone().into()]
                    };
                    let rows = job.usage(roots)?;
                    location = if rows.first().is_some_and(|r| {
                        r.directory() && rows.iter().all(|x| x.path.starts_with(&r.path))
                    }) {
                        Some(rows[0].path.clone())
                    } else {
                        None
                    };
                    tree = Arc::new(
                        rows.iter()
                            .enumerate()
                            .filter_map(|(i, r)| r.directory().then_some(i))
                            .collect(),
                    );
                    all = Arc::new(rows);
                    if location.is_none() {
                        job.summary(&all, "Roots", allocated).map(Some)
                    } else {
                        job.view(&all, location.as_deref(), allocated, "").map(Some)
                    }
                }
                "Allocated" if let StorageView::Summary(mode) = view => {
                    job.summary(&all, mode, allocated).map(Some)
                }
                "Parent" | "Allocated" if location.is_none() && view == StorageView::Children => {
                    job.summary(&all, "Roots", allocated).map(Some)
                }
                "Navigate" | "Drill" | "Parent" | "Allocated" | "Filter" | "All sizes" => job
                    .view(
                        &all,
                        location.as_deref(),
                        allocated,
                        if label == "Filter" { &job.argument } else { "" },
                    )
                    .map(Some),
                "Open" | "Show folder" => {
                    let row = old
                        .get(index)
                        .ok_or_else(|| std::io::Error::other("Select a result"))?;
                    job.launch(row, label == "Show folder")?;
                    count = 1;
                    Ok(None)
                }
                "Find Duplicates" => job.duplicates(roots).map(Some),
                "Collapse" | "Match rows" => {
                    let group = if label == "Collapse" {
                        old.get(index).map(|r| r.group)
                    } else {
                        None
                    };
                    visible = Some(job.visible(&old, group)?);
                    count = visible.as_ref().map_or(0, Vec::len);
                    Ok(None)
                }
                "Confirm recycle" => {
                    job.recycle_one(&old, index)?;
                    job.metrics.recycled.store(1, Ordering::Relaxed);
                    count = 1;
                    refresh(&job)
                }
                "Export" | "Replace output" => {
                    let approved = if label == "Replace output" {
                        Some(
                            overwrite
                                .filter(|(path, _)| path == &job.argument)
                                .ok_or_else(|| {
                                    std::io::Error::other("Destination changed. Export again.")
                                })?
                                .1,
                        )
                    } else if let Some(stamp) = job.existing_output()? {
                        prompt = Some((job.argument.clone(), stamp));
                        return Ok(None);
                    } else {
                        None
                    };
                    let rows = visible_rows(&job, &old, filter.as_deref())?;
                    job.export_checked(&rows, approved)?;
                    count = rows.len();
                    Ok(None)
                }
                "Calculate" | "Verify" | "Manifest" => {
                    if label == "Calculate" {
                        job.argument.clear()
                    } else if job.argument.is_empty() {
                        return Err(std::io::Error::other(
                            "Enter expected digest or absolute manifest path",
                        ));
                    }
                    job.checksum_rows(roots, label == "Manifest").map(Some)
                }
                _ => Err(std::io::Error::other("Unknown tool")),
            }
        })();
        let mut map = anova_fs::tools::MapData::default();
        let mut problems = 0;
        if let Ok(Some(rows)) = &result {
            let reports = if label == "Disk Usage" {
                all.as_slice()
            } else {
                rows.as_slice()
            };
            problems = reports.iter().filter(|r| r.state.problem()).count();
            if view == StorageView::Children && (label == "Disk Usage" || disk && !scan) {
                match job.map_data(rows, allocated) {
                    Ok(data) => map = data,
                    Err(error) => result = Err(error),
                }
            }
        }

        if matches!(label, "Confirm marked" | "Confirm recycle") && result.is_err() {
            count = job.metrics.recycled.load(Ordering::Relaxed) as usize;
        }
        Finished {
            result,
            all,
            location,
            allocated,
            map,
            problems,
            copy,
            count,
            prompt,
            scope,
            visible,
            tree,
            estimate,
        }
    }
}
