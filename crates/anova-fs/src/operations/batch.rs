use super::*;
use anova_core::rename::*;
use native::{Mode, relative, stamp};
use serde_json::json;
use std::collections::{HashMap, HashSet};

fn protected_names(parent: &Path) -> io::Result<HashSet<String>> {
    let parent = fs::canonicalize(parent)?;
    let mut names = HashSet::from([
        "$RECYCLE.BIN".to_owned(),
        "SYSTEM VOLUME INFORMATION".to_owned(),
    ]);
    for key in [
        "SystemRoot",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramData",
        "USERPROFILE",
    ] {
        if let Some(root) = std::env::var_os(key)
            && let Ok(root) = fs::canonicalize(root)
        {
            if key == "SystemRoot" && parent.starts_with(&root) {
                return Err(invalid("Protected system tree"));
            }
            if let Ok(tail) = root.strip_prefix(&parent)
                && let Some(Component::Normal(name)) = tail.components().next()
                && let Some(name) = name.to_str()
            {
                names.insert(name.to_uppercase());
            }
        }
    }
    Ok(names)
}
fn parents(parent: &Path) -> io::Result<Vec<File>> {
    native::local(parent)?;
    let handles = native::batch_parents(parent)?;
    native::check_case(root(&handles)?)?;
    Ok(handles)
}
fn root(handles: &[File]) -> io::Result<&File> {
    handles
        .last()
        .ok_or_else(|| invalid("Missing parent handle"))
}

pub fn preview_batch(
    selection: SelectionSnapshot,
    rules: Vec<RenameRule>,
    cancel: impl Fn() -> bool,
) -> Result<BatchPlan, String> {
    let mut inputs = Vec::new();
    let mut kinds = HashMap::new();
    let parent = selection
        .iter_paths()
        .next()
        .and_then(Path::parent)
        .ok_or("Select local items")?
        .to_owned();
    for entry in selection.entries() {
        if cancel() {
            return Err("Cancelled".into());
        }
        let path = &entry.id.0;
        if path.parent() != Some(&parent)
            || !matches!(entry.kind, EntryKind::File | EntryKind::Directory)
        {
            return Err("Select regular files or directories in one physical folder".into());
        }
        if selection.requires_validation() {
            check_hit(entry).map_err(|e| e.to_string())?;
        }
        kinds.insert(path, entry.kind == EntryKind::Directory);
        inputs.push(RenameCandidate {
            path: path.clone(),
            is_dir: entry.kind == EntryKind::Directory,
        });
    }
    let plan = build_plan(inputs, &rules, &cancel)?;
    let hits = checked_entries(&selection);
    let batch = snapshot(parent, plan, &cancel, &hits).map_err(|e| e.to_string())?;
    if batch
        .plan
        .entries
        .iter()
        .zip(&batch.stamps)
        .any(|(e, s)| kinds.get(&e.path) != Some(&s.directory))
    {
        return Err("Source type changed".into());
    }
    Ok(batch)
}

fn snapshot(
    parent: PathBuf,
    mut plan: RenamePlan,
    cancel: &impl Fn() -> bool,
    hits: &HashMap<&Path, &FileEntry>,
) -> io::Result<BatchPlan> {
    let handles = parents(&parent)?;
    let root = root(&handles)?;
    let protected = protected_names(&parent)?;
    let mut stamps = Vec::with_capacity(plan.entries.len());
    let mut ids = HashSet::new();
    for e in &plan.entries {
        if cancel() {
            return Err(invalid("Cancelled"));
        }
        if e.path != parent.join(&e.original) {
            return Err(invalid("Mismatched source path"));
        }
        if protected.contains(&e.original.to_uppercase()) {
            return Err(invalid("Protected system or profile path"));
        }
        let file = relative(root, &e.original, Mode::Inspect)?;
        native::exact_name(&file, &e.original)?;
        if let Some(hit) = hits.get(e.path.as_path()) {
            validate_hit(hit, &Stamp::from_file(&file)?)?;
        }
        let value = stamp(&file)?;
        if !ids.insert(value.id) {
            return Err(invalid("Multiple names for one object"));
        }
        stamps.push(value);
    }
    for i in 0..plan.entries.len() {
        if cancel() {
            return Err(invalid("Cancelled"));
        }
        if protected.contains(&plan.entries[i].new_name.to_uppercase()) {
            plan.entries[i].conflict = Some(RenameConflict::Invalid("Protected name".into()));
        } else if plan.entries[i].conflict.is_none() && !available(root, &plan, &stamps, i)? {
            plan.entries[i].conflict = Some(RenameConflict::Existing);
        }
    }
    Ok(BatchPlan {
        plan,
        parent,
        root: stamp(root)?.id,
        stamps,
        undo: false,
    })
}

// Opening relative to the real parent also catches aliases missed by Unicode folding.
fn available(root: &File, plan: &RenamePlan, stamps: &[FileStamp], i: usize) -> io::Result<bool> {
    let row = &plan.entries[i];
    if row.original == row.new_name {
        return Ok(true);
    }
    name_ok(&row.new_name)?;
    match relative(root, &row.new_name, Mode::Inspect) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(_) => Ok(false),
        Ok(file) => {
            let id = stamp(&file)?.id;
            let dep = row.dependency.unwrap_or(i);
            Ok(stamps.get(dep).is_some_and(|s| s.id == id)
                && (dep == i && row.original.to_uppercase() == row.new_name.to_uppercase()
                    || plan.entries[dep].original.to_uppercase() == row.new_name.to_uppercase()
                        && plan.entries[dep].changed()))
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Position {
    Original,
    Stage,
    Final,
}
struct Item<'a> {
    row: &'a RenamePlanEntry,
    handle: File,
    temp: String,
    position: Position,
}
impl Item<'_> {
    fn name(&self, position: Position) -> &str {
        match position {
            Position::Original => &self.row.original,
            Position::Stage => &self.temp,
            Position::Final => &self.row.new_name,
        }
    }
    fn move_to(&mut self, root: &File, position: Position) -> io::Result<()> {
        native::publish(&self.handle, root, self.name(position))?;
        self.position = position;
        Ok(())
    }
}

impl Task<'_> {
    pub(super) fn batch_rename(&mut self, batch: &BatchPlan) -> Result<(), OperationError> {
        self.run_batch(batch, |_, _, _| Ok(())).map_err(|e| {
            context(
                "Batch rename",
                self.result
                    .progress
                    .current
                    .as_deref()
                    .unwrap_or(&batch.parent),
                e,
            )
        })
    }

    fn run_batch(
        &mut self,
        batch: &BatchPlan,
        mut hook: impl FnMut(Position, usize, &str) -> io::Result<()>,
    ) -> io::Result<()> {
        let plan = &batch.plan;
        self.result.progress.total = plan.entries.iter().filter(|e| e.changed()).count();
        if !plan.can_apply() || batch.stamps.len() != plan.entries.len() {
            return Err(invalid("Invalid batch plan"));
        }
        let chain = parents(&batch.parent)?;
        let root = root(&chain)?;
        if stamp(root)?.id != batch.root {
            return Err(invalid("Parent changed since preview"));
        }
        let tag = format!(
            ".anova-rename-{}-{:x}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map_err(io::Error::other)?
                .as_nanos()
        );
        let protected = protected_names(&batch.parent)?;
        // Independent targets need no temporary name. For dependencies vacate
        // every changed name first, including case-only self-dependencies.
        let staged = plan.entries.iter().any(|e| e.dependency.is_some());
        let mut items = Vec::new();
        for (i, row) in plan.entries.iter().enumerate() {
            self.check()?;
            self.result.progress.current = Some(row.path.clone());
            self.publish(false);
            if !row.changed() {
                continue;
            }
            validate_name(&row.original).map_err(|e| invalid(&e))?;
            validate_name(&row.new_name).map_err(|e| invalid(&e))?;
            if protected.contains(&row.new_name.to_uppercase()) {
                return Err(invalid("Protected target"));
            }
            if protected.contains(&row.original.to_uppercase()) {
                return Err(invalid("Protected system or profile path"));
            }
            if row.path != batch.parent.join(&row.original)
                || !available(root, plan, &batch.stamps, i)?
            {
                return Err(invalid("Destination occupied or selection changed"));
            }
            let handle = relative(root, &row.original, Mode::Rename)?;
            native::exact_name(&handle, &row.original)?;
            if stamp(&handle)? != batch.stamps[i] {
                return Err(invalid("Source changed since preview"));
            }
            items.push(Item {
                row,
                handle,
                temp: format!("{tag}-{i:x}.tmp"),
                position: Position::Original,
            });
        }
        // All locks remain live through both phases and any reverse moves.
        let journal_name = format!("{tag}.jsonl");
        let mut journal = relative(root, &journal_name, Mode::Stage)?;
        let result = (|| {
            writeln!(
                journal,
                "{}",
                json!({"version":1,"parent":batch.parent,"volume":batch.root.0,"root":batch.root.1})
            )?;
            for item in &items {
                self.check()?;
                let id = stamp(&item.handle)?.id;
                writeln!(
                    journal,
                    "{}",
                    json!({"id":id.1,"from":item.row.original,"stage":staged.then_some(&item.temp),"to":item.row.new_name})
                )?;
            }
            // The complete identity map is durable before the first mutation.
            journal.sync_all()?;
            self.record_backup(&batch.parent, &batch.parent.join(&journal_name))?;
            for next in [Position::Stage, Position::Final] {
                if !staged && next == Position::Stage {
                    continue;
                }
                for (i, item) in items.iter_mut().enumerate() {
                    self.result.progress.current = Some(item.row.path.clone());
                    hook(next, i, &item.temp)?;
                    self.check()?;
                    item.move_to(root, next)?;
                    writeln!(journal, "{}", json!({"index":i,"step":format!("{next:?}")}))?;
                    if next == Position::Final {
                        self.result.progress.items += 1
                    }
                    self.publish(false);
                }
            }
            let mut stamps = HashMap::new();
            let mut inverse = Vec::new();
            for item in &items {
                self.check()?;
                let target = batch.parent.join(&item.row.new_name);
                stamps.insert(target.clone(), stamp(&item.handle)?);
                inverse.push((target, item.row.original.clone()));
            }
            let plan = build_explicit(inverse, || self.cancelled()).map_err(|e| invalid(&e))?;
            let stamps = plan
                .entries
                .iter()
                .map(|e| {
                    stamps
                        .remove(&e.path)
                        .ok_or_else(|| invalid("Missing inverse identity"))
                })
                .collect::<io::Result<_>>()?;
            journal.sync_all()?;
            Ok(BatchPlan {
                plan,
                parent: batch.parent.clone(),
                root: batch.root,
                stamps,
                undo: !batch.undo,
            })
        })();
        let mut keep = false;
        match result {
            Ok(undo) => {
                self.result
                    .effects
                    .extend(undo.plan.entries.iter().map(|e| e.path.clone()));
                self.result.select = self.result.effects.first().cloned();
                if !batch.undo {
                    self.result.undo_batch = Some(Arc::new(undo))
                }
            }
            Err(error) => {
                let mutated = items.iter().any(|item| item.position != Position::Original);
                for (from, to) in [
                    (Position::Final, Position::Stage),
                    (Position::Stage, Position::Original),
                ] {
                    for (i, item) in items.iter_mut().enumerate().rev() {
                        if item.position != from {
                            continue;
                        }
                        let to = if staged { to } else { Position::Original };
                        if let Err(e) = item.move_to(root, to) {
                            self.result.errors.push(context(
                                "Restore batch item",
                                &batch.parent.join(item.name(from)),
                                e,
                            ));
                            keep = true;
                        } else {
                            if to == Position::Original {
                                self.result.progress.restored += 1;
                            }
                            let _ = writeln!(
                                journal,
                                "{}",
                                json!({"index":i,"restore":format!("{to:?}")})
                            );
                        }
                    }
                }
                let action = if keep {
                    "Manual recovery required; inspect journal"
                } else if mutated {
                    "Batch rename rolled back"
                } else {
                    "Batch rename"
                };
                let path = if keep {
                    batch.parent.join(&journal_name)
                } else {
                    self.result
                        .progress
                        .current
                        .clone()
                        .unwrap_or_else(|| batch.parent.clone())
                };
                let cancelled = self.cancelled() && !keep;
                if !cancelled {
                    self.result.errors.insert(0, context(action, &path, error));
                }
                for item in &items {
                    if item.position != Position::Original {
                        self.result
                            .effects
                            .push(batch.parent.join(item.name(item.position)));
                    }
                }
                self.result.progress.items = items.len();
                let remaining = items
                    .iter()
                    .filter(|i| i.position != Position::Final)
                    .count()
                    .saturating_sub(self.result.progress.restored);
                if cancelled {
                    self.result.progress.skipped = remaining;
                } else {
                    self.result.progress.failed = remaining;
                }
            }
        }
        if keep {
            self.retain_backup();
            let _ = journal.sync_all();
        } else if let Err(e) = native::discard(&journal) {
            self.retain_backup();
            self.result.errors.push(context(
                "Remove recovery journal",
                &batch.parent.join(&journal_name),
                e,
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
