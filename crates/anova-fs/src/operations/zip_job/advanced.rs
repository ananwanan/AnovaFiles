//! M5 archive operations. All output paths are resolved relative to pinned
//! directories. The codec can only provide data for a pre-approved ordinal.
use super::*;
use crate::archive::{Input, ProbeError};
use std::collections::HashSet;

const OUTPUTS: usize = 4096;

pub(super) fn archive_error(e: ProbeError) -> io::Error {
    match e {
        ProbeError::Read(e) | ProbeError::SourceUnavailable(e) => e,
        ProbeError::Cancelled => io::ErrorKind::Interrupted.into(),
        ProbeError::Unsupported(reason) => io::Error::new(io::ErrorKind::Unsupported, reason),
        other => io::Error::new(io::ErrorKind::InvalidData, format!("Archive: {other:?}")),
    }
}

impl Task<'_> {
    pub(in crate::operations) fn archive_job(
        &mut self,
        job: ArchiveJob,
    ) -> Result<(), OperationError> {
        let (action, path, result) = match job {
            ArchiveJob::Create {
                sources,
                destination,
                options,
                password,
            } => {
                let paths = self.prepare(&sources)?;
                let r = create::pack(
                    self,
                    paths,
                    &checked_entries(&sources),
                    &destination,
                    &options,
                    password.as_deref(),
                );
                ("Create archive", destination, r)
            }
            ArchiveJob::Test {
                source,
                guard,
                password,
            } => {
                let r = self.read_archive(&source, &guard, password.as_deref(), None);
                ("Test archive", source, r)
            }
            ArchiveJob::Extract {
                source,
                guard,
                destination,
                selected,
                password,
            } => {
                let r = self.read_archive(
                    &source,
                    &guard,
                    password.as_deref(),
                    Some((&destination, selected.as_deref())),
                );
                ("Extract archive", source, r)
            }
        };
        if let Err(e) = result
            && !self.cancelled()
        {
            self.result.progress.failed += 1;
            self.result.progress.items += 1;
            self.result.errors.push(context(action, &path, e));
        }
        self.publish(false);
        Ok(())
    }

    fn read_archive(
        &mut self,
        source: &Path,
        guard: &ArchiveGuard,
        password: Option<&str>,
        extract: Option<(&Path, Option<&HashSet<usize>>)>,
    ) -> io::Result<()> {
        let parent = source
            .parent()
            .ok_or_else(|| invalid("Missing archive parent"))?;
        let chain = native::tool_parents(parent)?;
        let root = chain
            .last()
            .ok_or_else(|| invalid("Missing archive directory"))?;
        let mut input = Input::open(
            source,
            password,
            |path| {
                if path.parent() != Some(parent) {
                    return Err(invalid("Volume moved"));
                }
                relative(root, leaf(path)?, Mode::Source)
            },
            || self.check().is_err(),
        )
        .map_err(archive_error)?;
        guard()?;
        self.result.progress.size = input
            .details
            .iter()
            .try_fold(0u64, |n, m| n.checked_add(m.expanded));
        self.result.progress.current = Some(source.into());
        if let Some((target, selection)) = extract {
            let plan = plan(&input, selection, || self.check().is_err())?;
            self.result.progress.total = plan.files.len().max(1);
            self.result.progress.size = plan.files.iter().try_fold(0u64, |n, (_, _, ordinal)| {
                n.checked_add(input.details[*ordinal].expanded)
            });
            let mut tree = OutputTree::new(target)?;
            let work = tree.extract(self, &mut input, &plan, guard, source);
            tree.cleanup(self, work.is_err());
            work?;
            if plan.files.is_empty() {
                self.result.progress.items = 1;
            }
            self.result.select = Some(target.into());
        } else {
            self.result.progress.total = input.details.len();
            input
                .visit(None, |_, data| {
                    self.check()?;
                    if data.is_empty() {
                        self.result.progress.items += 1;
                    }
                    self.result.progress.bytes += data.len() as u64;
                    self.publish(false);
                    Ok(())
                })
                .map_err(archive_error)?;
            guard()?;
        }
        Ok(())
    }
}
fn plan(
    input: &Input,
    selection: Option<&HashSet<usize>>,
    stop: impl FnMut() -> bool,
) -> io::Result<Layout> {
    let nodes = input.nodes(stop).map_err(archive_error)?;
    let rows = || {
        input.details.iter().enumerate().map(|(i, m)| {
            (
                i,
                input
                    .members
                    .get(i)
                    .map_or(m.name.as_bytes(), |z| z.raw_name.as_ref()),
            )
        })
    };
    // Reject ambiguity across the complete archive even for a partial extraction.
    let all = layout_paths(rows(), OUTPUTS)?;
    let plan = if let Some(selected) = selection {
        if selected.is_empty() || selected.iter().any(|i| *i == 0 || *i >= nodes.len()) {
            return Err(invalid("Invalid member selection"));
        }
        let mut included = vec![false; nodes.len()];
        let mut keep = vec![false; input.details.len()];
        for (i, node) in nodes.iter().enumerate().skip(1) {
            included[i] = selected.contains(&i) || included[node.parent];
            if let Some(index) = node.ordinal {
                keep[index] = included[i];
            }
        }
        layout_paths(rows().filter(|(i, _)| keep[*i]), OUTPUTS)?
    } else {
        all
    };
    if plan.files.len() > OUTPUTS {
        return Err(invalid("Archive output count exceeded"));
    }
    Ok(plan)
}

// Snapshot conflicts before decoding. A later "Replace all" decision can
// only apply to those objects, never to new arrivals during a long job.
pub(super) enum Target {
    Volume,
    File(Option<FileStamp>),
}

impl Target {
    pub(super) fn inspect(parent: &File, name: &str) -> io::Result<Self> {
        let expected = match relative(parent, name, Mode::Inspect) {
            Ok(f) => {
                native::exact_name(&f, name)?;
                let stamp = native::stamp(&f)?;
                if stamp.directory {
                    return Err(invalid("Cannot replace directory"));
                }
                Some(stamp)
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        Ok(Self::File(expected))
    }
}

pub(super) struct Stage {
    name: String,
    file: Option<File>,
}
impl Stage {
    pub(super) fn new(parent: &File) -> io::Result<Self> {
        let name = mutation::temporary_name()?;
        let file = relative(parent, &name, Mode::Stage)?;
        Ok(Self {
            name,
            file: Some(file),
        })
    }
    pub(super) fn file(&self) -> io::Result<&File> {
        self.file.as_ref().ok_or_else(|| invalid("Missing stage"))
    }
    pub(super) fn cleanup(mut self, task: &mut Task<'_>, base: &Path) {
        if let Some(file) = self.file.take()
            && let Err(e) = native::discard(&file)
        {
            let path = base.join(self.name);
            task.result
                .errors
                .push(context("Clean archive stage", &path, e));
            task.result.effects.push(path);
        }
    }
    pub(super) fn publish(
        &mut self,
        task: &mut Task<'_>,
        parent: &File,
        target: &Path,
        source: &Path,
        expected: Target,
    ) -> io::Result<()> {
        task.check()?;
        let stage = self.file()?;
        stage.sync_all()?;
        let mut dest = target.to_owned();
        let name = leaf(target)?;
        let inspected = match relative(parent, name, Mode::Inspect) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            other => Some(other?),
        };
        let mut replace = None;
        match (expected, inspected) {
            (Target::File(None) | Target::Volume, None) => {}
            (Target::Volume, Some(_)) => {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "Volume already exists",
                ));
            }
            (Target::File(Some(old)), Some(handle)) if native::stamp(&handle)? == old => {
                native::exact_name(&handle, name)?;
                let describe = |file: &File| -> io::Result<_> {
                    let meta = file.metadata()?;
                    Ok(ConflictItem {
                        directory: false,
                        size: meta.len(),
                        modified: meta.modified()?,
                    })
                };
                match task.resolve(
                    source.to_owned(),
                    dest.clone(),
                    [describe(stage)?, describe(&handle)?],
                )? {
                    ConflictResolution::KeepBoth => {
                        dest = alternate(target)?;
                    }
                    ConflictResolution::Skip => {
                        task.result.progress.skipped += 1;
                        task.result.skipped_paths.push(dest);
                        return Ok(());
                    }
                    ConflictResolution::Replace => {
                        let existing = relative(parent, name, Mode::VerifiedMove)?;
                        if native::stamp(&existing)? != old {
                            return Err(invalid("Destination changed"));
                        }
                        replace = Some(existing);
                    }
                    ConflictResolution::Cancel => return Err(io::ErrorKind::Interrupted.into()),
                }
            }
            _ => return Err(invalid("Destination changed during archive preparation")),
        }
        task.check()?;
        let name = leaf(&dest)?;
        if let Some(old) = replace {
            task.publish_replacement(parent, target, &old, || {
                native::publish(stage, parent, name)
            })?;
        } else {
            native::publish(stage, parent, name)?;
        }
        self.file.take();
        task.result.effects.push(dest);
        Ok(())
    }
}

struct Directory {
    path: PathBuf,
    handle: File,
    created: bool,
}
impl Directory {
    fn open(parent: &File, path: PathBuf) -> io::Result<Self> {
        let name = leaf(&path)?;
        let (handle, created) = match relative(parent, name, Mode::Parent) {
            Ok(handle) => {
                native::exact_name(&handle, name)?;
                native::check_case(&handle)?;
                (handle, false)
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                (relative(parent, name, Mode::Folder)?, true)
            }
            Err(e) => return Err(e),
        };
        Ok(Self {
            path,
            handle,
            created,
        })
    }
}
struct OutputTree {
    _chain: Vec<File>,
    dirs: Vec<Directory>,
    stages: Vec<Stage>,
}
impl OutputTree {
    fn new(base: &Path) -> io::Result<Self> {
        validate_components(base)?;
        let chain = native::tool_parents(
            base.parent()
                .ok_or_else(|| invalid("Specify a folder below a drive root"))?,
        )?;
        let root = chain
            .last()
            .ok_or_else(|| invalid("No destination parent"))?;
        native::check_case(root)?;
        let dir = Directory::open(root, base.to_owned())?;
        Ok(Self {
            _chain: chain,
            dirs: vec![dir],
            stages: Vec::new(),
        })
    }
    fn extract(
        &mut self,
        task: &mut Task<'_>,
        input: &mut Input,
        plan: &Layout,
        guard: &ArchiveGuard,
        source: &Path,
    ) -> io::Result<()> {
        for (id, name) in &plan.directories {
            task.check()?;
            let p = &self.dirs[*id];
            self.dirs
                .push(Directory::open(&p.handle, p.path.join(name))?);
        }
        let mut by_ordinal = vec![None; input.details.len()];
        let mut targets = Vec::with_capacity(plan.files.len());
        for (id, (parent, name, ordinal)) in plan.files.iter().enumerate() {
            task.check()?;
            targets.push(Target::inspect(&self.dirs[*parent].handle, name)?);
            by_ordinal[*ordinal] = Some(id);
            self.stages.push(Stage::new(&self.dirs[0].handle)?);
        }
        input
            .visit(None, |i, bytes| {
                task.check()?;
                if let Some(n) = by_ordinal[i] {
                    self.stages[n].file()?.write_all(bytes)?;
                    task.result.progress.bytes += bytes.len() as u64;
                }
                task.publish(false);
                Ok(())
            })
            .map_err(archive_error)?;
        for stage in &self.stages {
            task.check()?;
            stage.file()?.sync_all()?;
        }
        guard()?;
        for ((stage, (id, name, _)), expected) in
            self.stages.iter_mut().zip(&plan.files).zip(targets)
        {
            let parent = &self.dirs[*id];
            let path = parent.path.join(name);
            stage.publish(task, &parent.handle, &path, source, expected)?;
            task.result.progress.items += 1;
            task.publish(false);
        }
        Ok(())
    }
    fn cleanup(self, task: &mut Task<'_>, failed: bool) {
        for stage in self.stages {
            stage.cleanup(task, &self.dirs[0].path);
        }
        let rollback = failed && task.result.effects.is_empty();
        for d in self.dirs.into_iter().rev().filter(|d| d.created) {
            if rollback {
                if let Err(e) = native::discard(&d.handle) {
                    task.result
                        .errors
                        .push(context("Clean archive folder", &d.path, e));
                    task.result.effects.push(d.path);
                }
            } else {
                task.result.effects.push(d.path);
            }
        }
    }
}
