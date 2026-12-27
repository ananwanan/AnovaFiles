use crate::{Shell, Tokens, chrome::button};
use anova_core::*;
use anova_fs::{Cancel, Conflict, Message, Operations, TaskEvent};
use gpui::{
    AppContext, Context, Entity, FocusHandle, Focusable, Pixels, Point, Window, div, prelude::*, px,
};
use gpui_component::input::{Input, InputEvent, InputState};
use std::{collections::VecDeque, path::PathBuf};

#[cfg(not(windows))]
pub const TOOLS: [&str; 7] = [
    "New",
    "Cut",
    "Copy",
    "Paste",
    "Rename",
    "Delete",
    "Batch Rename",
];
#[cfg(windows)]
pub const TOOLS: [&str; 8] = [
    "New",
    "Cut",
    "Copy",
    "Paste",
    "Rename",
    "Delete",
    "Batch Rename",
    "Tools",
];
enum Prompt {
    Menu(Point<Pixels>),
    Name(Option<(std::sync::Arc<FileEntry>, bool)>, PathBuf),
    Delete(DeleteMode, SelectionSnapshot, usize),
}
pub struct Writes {
    pub(super) center: bool,
    recovery: anova_fs::RecoveryView,
    reviewing: Option<u64>,
    saving_review: bool,
    selected: Option<TaskId>,
    snapshots: std::collections::HashMap<TaskId, TaskProgress>,
    details: VecDeque<String>,
    retries: VecDeque<RetryCopy>,
    conflict_id: Option<TaskId>,
    pub(super) worker: Option<Operations>,
    owner: Option<isize>,
    pub zones: anova_fs::drops::Zones,
    native_busy: bool,
    menus: anova_fs::interaction::MenuLane,
    pending: VecDeque<(TaskId, &'static str, Cancel, PaneId)>,
    pub clipboard: Option<ClipboardState>,
    pub clipboard_version: u32,

    notice: String,
    prompt: Option<Prompt>,
    pub(super) prompt_choice: Option<&'static str>,
    conflict: Option<Conflict>,
    all: bool,
    input: Entity<InputState>,
    focus: FocusHandle,
}
impl Writes {
    pub fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Name"));
        cx.subscribe_in(&input, window, |this, input, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. })
                && matches!(this.writes.prompt, Some(Prompt::Name(..)))
            {
                let name = input.read(cx).value().to_string();
                this.accept_name(name, false, window, cx)
            }
        })
        .detach();
        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| {
            weak.update(cx, |this, cx| this.prepare_close(cx))
                .unwrap_or(true)
        });
        let mut notice = String::new();
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let owner = window.window_handle().ok().and_then(|h| match h.as_raw() {
            RawWindowHandle::Win32(v) => Some(v.hwnd.get()),
            _ => None,
        });
        let zones = anova_fs::drops::Zones::default();
        if let Some(hwnd) = owner {
            match anova_fs::drops::install(hwnd, zones.clone()) {
                Ok(incoming) => cx
                    .spawn_in(window, async move |shell, cx| {
                        while let Ok(job) = incoming.recv().await {
                            let result = cx
                                .background_executor()
                                .spawn(async move { job.decode() })
                                .await;
                            if !matches!(
                                cx.update(|_, cx| shell.update(cx, |s, cx| match result {
                                    Ok((board, dest)) =>
                                        s.submit("Drop", FileOperation::Paste(board, dest), cx),
                                    Err(e) => {
                                        s.writes.notice = format!("Rejected file drop: {e}");
                                        cx.notify()
                                    }
                                })),
                                Ok(Ok(()))
                            ) {
                                break;
                            }
                        }
                    })
                    .detach(),
                Err(e) => notice = format!("Drop unavailable: {e}. Use Paste."),
            }
        }
        let worker = match Operations::with_owner(owner) {
            Ok((worker, events)) => {
                let updates = worker.review.clone();
                cx.spawn(async move |shell, cx| {
                    while let Ok(view) = updates.recv().await {
                        if shell
                            .update(cx, |s, cx| {
                                if view.first.as_ref().map(|record| record.id) != s.writes.reviewing
                                {
                                    s.writes.reviewing = None;
                                }
                                s.writes.recovery = view;
                                cx.notify()
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                })
                .detach();
                cx.spawn_in(window, async move |shell, cx| {
                    while let Ok(event) = events.recv().await {
                        if !matches!(
                            cx.update(|window, cx| shell
                                .update(cx, |this, cx| this.receive(event, window, cx))),
                            Ok(Ok(()))
                        ) {
                            break;
                        }
                    }
                })
                .detach();
                Some(worker)
            }
            Err(e) => {
                notice = e.to_string();
                None
            }
        };
        Self {
            center: false,
            recovery: Default::default(),
            reviewing: None,
            saving_review: false,
            selected: None,
            snapshots: Default::default(),
            details: Default::default(),
            retries: Default::default(),
            conflict_id: None,
            worker,
            zones,
            owner,
            native_busy: false,
            menus: Default::default(),
            notice,
            input,
            focus: cx.focus_handle(),
            pending: Default::default(),
            clipboard: None,
            clipboard_version: 0,

            prompt: None,
            prompt_choice: None,
            conflict: None,
            all: false,
        }
    }
}
pub fn command_button(
    label: &'static str,
    t: Tokens,
    cx: &mut Context<Shell>,
) -> impl IntoElement + use<> {
    button(label, label, t)
        .on_click(cx.listener(move |this, _, window, cx| this.command(label, window, cx)))
}
fn progress(p: &TaskProgress, running: bool) -> String {
    let percent = match p.size {
        Some(total) if total > 0 => format!(
            "{:.0}% · {} / {} B",
            p.bytes as f64 * 100. / total as f64,
            p.bytes,
            total
        ),
        _ if p.total > 0 && p.items == p.total => format!("{} B", p.bytes),
        _ => format!("{} B · …", p.bytes),
    };
    let rate = p
        .speed()
        .map(|v| format!(" | {:.1} MiB/s", v / 1048576.))
        .unwrap_or_default();
    let eta = p
        .eta()
        .filter(|_| running)
        .map(|v| format!(" | ETA {v:.0}s"))
        .unwrap_or_default();
    let name = p
        .current
        .as_deref()
        .and_then(|path| path.file_name())
        .unwrap_or_default()
        .to_string_lossy();
    let recovery = if p.restored > 0 {
        format!(" | {} restored", p.restored)
    } else {
        String::new()
    };
    format!(
        "{}/{} | {} OK | {} skipped | {} failed{recovery} | {percent}{rate}{eta} | {:.1}s {name}",
        p.items,
        p.total,
        p.succeeded(),
        p.skipped,
        p.failed,
        p.elapsed.as_secs_f64()
    )
}
impl Shell {
    pub(crate) fn prepare_close(&mut self, cx: &mut Context<Self>) -> bool {
        if self.writes.native_busy {
            return false;
        }
        #[cfg(windows)]
        if self.cancel_index_on_close() {
            self.writes.notice = "Cancelling index. Close again after completion.".into();
            cx.notify();
            return false;
        }
        #[cfg(windows)]
        if self.tools.stop_for_close() {
            self.writes.notice = "Cancelling tools. Close again after completion.".into();
            cx.notify();
            return false;
        }
        if self.writes.pending.is_empty() {
            if self.ready {
                self.persist()
            }
            return true;
        }
        for (_, _, token, _) in &self.writes.pending {
            token.request()
        }
        self.writes.notice = "Cancelling tasks. Close again after completion.".into();
        cx.notify();
        false
    }

    pub fn conflict(&self) -> bool {
        self.writes.conflict.is_some()
    }
    pub(super) fn dialog_description(&self) -> Option<(&'static str, &'static str)> {
        if self.conflict() {
            return Some((
                "File conflict",
                "Alt+S skips. Alt+K keeps both. Alt+R replaces. Escape cancels.",
            ));
        }
        match self.writes.prompt.as_ref()? {
            Prompt::Name(None, _) => Some(("New item", "Enter a name. Escape cancels.")),
            Prompt::Name(Some(_), _) => Some(("Rename", "Enter a name. Escape cancels.")),
            Prompt::Menu(_) => Some(("File commands", "Escape returns to the list.")),
            Prompt::Delete(DeleteMode::PermanentConfirmed, _, _) => {
                Some(("Permanently delete", "Cannot be undone. Escape cancels."))
            }
            Prompt::Delete(_, _, _) => Some(("Move to Recycle Bin", "Escape cancels.")),
        }
    }

    pub(super) fn task_description(&self) -> String {
        let w = &self.writes;
        format!(
            "{} pending, {} recovery records. {}",
            w.pending.len(),
            w.recovery.pending,
            w.notice
        )
    }
    pub fn modal(&self) -> bool {
        self.archive.active()
            || self.batch.active()
            || self.writes.prompt.is_some()
            || self.writes.conflict.is_some()
    }
    pub fn submit(&mut self, label: &'static str, op: FileOperation, cx: &mut Context<Self>) {
        if self.zip.active && !matches!(op, FileOperation::Archive(_)) {
            return;
        }

        match self
            .writes
            .worker
            .as_mut()
            .ok_or_else(|| std::io::Error::other("Worker unavailable"))
            .and_then(|w| w.submit(op))
        {
            Ok((id, cancel)) => {
                if self.writes.pending.is_empty() {
                    self.writes.notice = "Pending".into()
                }
                let pane = self.id;
                self.writes.pending.push_back((id, label, cancel, pane))
            }
            Err(e) => self.writes.notice = e.to_string(),
        }
        cx.notify()
    }
    fn receive(
        &mut self,
        TaskEvent(id, event): TaskEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((_, label, _, origin)) = self.writes.pending.iter().find(|j| j.0 == id) else {
            return;
        };
        let label = *label;
        let origin = *origin;
        match event {
            Message::Progress(p) => {
                self.writes.snapshots.insert(id, p.clone());
                self.writes.notice = if p.total == 0 {
                    "Running…".into()
                } else {
                    format!("Running · {}", progress(&p, true))
                }
            }
            Message::Conflict(c) => {
                self.batch.close(cx);
                if self.archive.active() {
                    self.archive.close(window, cx);
                }
                self.writes.prompt = None;
                self.writes.prompt_choice = None;
                self.writes.notice = "Waiting for a conflict decision".into();
                self.writes.conflict_id = Some(id);
                self.writes.conflict = Some(c);
                self.writes.all = false;
                self.writes.focus.focus(window);
            }
            Message::Finished(mut r) => {
                if r.undo_batch.is_some()
                    || (label == "Undo batch" && r.state == TaskState::Completed)
                {
                    let previous = std::mem::replace(&mut self.batch.undo, r.undo_batch.take());
                    cx.background_executor()
                        .spawn(async move { drop(previous) })
                        .detach();
                }
                self.writes.pending.retain(|j| j.0 != id);
                self.writes.snapshots.remove(&id);
                if self.writes.selected == Some(id) {
                    self.writes.selected = None;
                }
                for e in r.errors.iter().take(8) {
                    self.writes
                        .details
                        .push_front(format!("#{} {label} | {e}", id.0))
                }
                for path in r.skipped_paths.iter().take(4) {
                    self.writes.details.push_front(format!(
                        "#{} Skipped | {}",
                        id.0,
                        path.display()
                    ))
                }
                self.writes.details.truncate(32);
                self.writes.retries.extend(r.retries.drain(..));
                self.writes.retries.truncate(32);
                if self.writes.conflict_id == Some(id) && self.writes.conflict.take().is_some() {
                    self.writes.conflict_id = None;
                    self.files_focus.focus(window)
                }
                self.writes.notice = format!(
                    "{label} · {:?} · {}",
                    r.state,
                    r.errors
                        .first()
                        .map(|e| format!(
                            "{} errors · {} changes · {e}",
                            r.errors.len(),
                            r.effects.len()
                        ))
                        .unwrap_or_else(|| progress(&r.progress, false))
                );
                if label == "Test archive" {
                    let p = &r.progress;
                    let unsupported = r
                        .errors
                        .iter()
                        .filter(|e| e.source.kind() == std::io::ErrorKind::Unsupported)
                        .count();
                    let status = if r.state == TaskState::Completed {
                        "Complete"
                    } else {
                        "Incomplete"
                    };
                    self.writes.details.push_front(format!(
                        "#{} {status} · {} verified · {} failed · {} unsupported · {} skipped · {} unchecked",
                        id.0, p.succeeded(), p.failed.saturating_sub(unsupported), unsupported,
                        p.skipped, p.total.saturating_sub(p.items)
                    ));
                    self.writes.details.truncate(32);
                }
                if matches!(
                    label,
                    "Create 7z" | "Create RAR" | "Extract archive" | "Test archive"
                ) && self.id == origin
                    && !self.modal()
                    && let Some(error) = r.errors.first()
                {
                    self.archive.operation_error(error, window, cx);
                }
                if let Some(b) = r.clipboard.take() {
                    self.writes.clipboard_version = r.clipboard_version;
                    let previous = self.writes.clipboard.take();
                    self.writes.clipboard = (!b.paths.is_empty()).then_some(b);
                    cx.background_executor()
                        .spawn(async move { drop(previous) })
                        .detach();
                }
                for (index, tab) in self.workspace.tabs.iter_mut().enumerate() {
                    for (side, p) in tab.panes.iter_mut().enumerate() {
                        let here = r.affects(p.history.current());
                        let target =
                            r.affects(p.pending.as_ref().and_then(|n| p.history.target(n)));
                        // Scan only a bounded number of affected parents on the UI thread.
                        let invalidated = if let Some(results) = &p.results {
                            r.affected.len() > 128
                                || r.affected.iter().any(|path| {
                                    path.starts_with(&results.root)
                                        || results.root.starts_with(path)
                                })
                        } else {
                            here || target
                        };
                        if !invalidated {
                            continue;
                        }
                        if here
                            && p.id == origin
                            && let Some(path) = &r.select
                        {
                            p.select = Some(path.clone())
                        }
                        if index != self.workspace.active || p.pending.is_some() {
                            p.refresh = true
                        } else {
                            p.navigate(Navigation::Refresh, &mut self.lanes[side], cx)
                        }
                    }
                }
                cx.background_executor()
                    .spawn(async move {
                        drop((r.effects, r.errors, r.affected, r.skipped_paths, r.outcomes))
                    })
                    .detach()
            }
        }
        cx.notify()
    }
    pub fn native_menu(
        &mut self,
        point: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(owner) = self.writes.owner else {
            return self.menu(point, window, cx);
        };
        if self.writes.native_busy || self.modal() || self.zip.active {
            return;
        }
        if self.selection.count() > 2048 {
            return self.menu(point, window, cx);
        }
        let selection = self.selection.snapshot().checked(self.results.is_some());
        let menu_selection = selection.clone();
        let count = self.selection.count();
        let background = if count == 0 {
            let Some(location) = self.history.current() else {
                return self.menu(point, window, cx);
            };
            if self.pending.is_some() || self.source.is_none() || self.results.is_some() {
                return self.menu(point, window, cx);
            }
            Some(location.0.clone())
        } else {
            None
        };
        let origin = (self.id, self.generation);
        let scale = window.scale_factor();
        let (x, y) = (
            (f32::from(point.x) * scale).round() as i32,
            (f32::from(point.y) * scale).round() as i32,
        );
        let Ok(rx) = self
            .writes
            .menus
            .request(owner, x, y, menu_selection, background)
        else {
            return self.menu(point, window, cx);
        };
        self.writes.native_busy = true;
        cx.spawn_in(window, async move |shell, cx| {
            let result = rx.recv().await;
            let _ = cx.update(|w, cx| {
                shell.update(cx, |this, cx| {
                    this.writes.native_busy = false;
                    use anova_fs::interaction::MenuOutcome;
                    if matches!(result, Ok(Ok(MenuOutcome::Finished | MenuOutcome::Changed))) {
                        // Refresh only the original generation, even if focus
                        // moved to the other side during native tracking.
                        if let Some(side) = this.workspace.current().panes.iter().position(|p| {
                            (p.id, p.generation) == origin && !p.zip.active && p.pending.is_none()
                        }) {
                            if matches!(result, Ok(Ok(MenuOutcome::Changed))) {
                                this.writes.notice = "Selection changed. Command cancelled.".into();
                            }
                            this.open(side, Navigation::Refresh, cx);
                        }
                        return;
                    }
                    if (this.id, this.generation) != origin || this.modal() || this.zip.active {
                        return;
                    }
                    match result {
                        Ok(Ok(MenuOutcome::Dismissed)) => {}
                        Ok(Ok(MenuOutcome::ConfirmRecycle)) => {
                            if this.pending.is_some() || this.source.is_none() {
                                this.writes.notice = "Wait for the folder to load".into();
                                cx.notify();
                                return;
                            }
                            this.writes.prompt_choice = None;
                            this.writes.prompt =
                                Some(Prompt::Delete(DeleteMode::Recycle, selection, count));
                            this.writes.focus.focus(w);
                            cx.notify();
                        }
                        _ => this.menu(point, w, cx),
                    }
                })
            });
        })
        .detach();
    }
    pub fn menu(&mut self, point: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.writes.prompt_choice = None;
        let size = window.viewport_size();
        self.writes.prompt = Some(Prompt::Menu(Point {
            x: point.x.min(size.width - px(188.)).max(px(0.)),
            y: point.y.min(size.height - px(370.)).max(px(0.)),
        }));
        self.writes.focus.focus(window);
        cx.notify()
    }
    fn accept_name(
        &mut self,
        name: String,
        directory: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(Prompt::Name(src, parent)) = self.writes.prompt.take() {
            if let Some((entry, checked)) = src {
                self.submit(
                    "Rename",
                    if checked {
                        FileOperation::RenameHit(entry, name)
                    } else {
                        FileOperation::Rename(entry.id.0.clone(), name)
                    },
                    cx,
                )
            } else {
                self.submit(
                    "Create",
                    FileOperation::Create {
                        parent,
                        name,
                        directory,
                    },
                    cx,
                )
            }
        }
        self.files_focus.focus(window);
        cx.notify()
    }
    pub fn command(&mut self, label: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.writes.prompt_choice = None;
        if let Some(c) = self.writes.conflict.as_ref() {
            use ConflictResolution::*;
            let resolution = match label {
                "Apply to all" | "✓ Apply to all" => {
                    self.writes.all = !self.writes.all;
                    cx.notify();
                    return;
                }
                "Replace" => Replace,
                "Keep both" => KeepBoth,
                "Skip" => Skip,
                _ => Cancel,
            };
            let _ = c.reply.try_send(ConflictPolicy {
                resolution,
                all: self.writes.all,
            });
            self.writes.conflict_id = None;
            self.writes.conflict = None;
            self.files_focus.focus(window);
            cx.notify();
            return;
        }
        let task_control = matches!(
            label,
            "Tasks"
                | "Next"
                | "Previous"
                | "Pause"
                | "Resume"
                | "Stop"
                | "Remove"
                | "Clear history"
                | "Review"
                | "Mark reviewed"
                | "Copy details"
                | "Cancel task"
                | "Cancel scan"
        );
        let Some(label) = crate::batch::local_command(
            label,
            self.zip.active && !task_control,
            self.selection.count(),
        ) else {
            return;
        };
        if matches!(label, "Create file" | "Create folder" | "Save") {
            let name = self.writes.input.read(cx).value().to_string();
            self.accept_name(name, label == "Create folder", window, cx);
            return;
        }
        let prompt = self.writes.prompt.take();
        self.files_focus.focus(window);
        match label {
            #[cfg(windows)]
            "Cancel scan" => self.tool(label, window, cx),
            #[cfg(windows)]
            "Tools" if self.pending.is_none() && self.history.current().is_some_and(|p|matches!(p.0.components().next(),Some(std::path::Component::Prefix(prefix)) if matches!(prefix.kind(),std::path::Prefix::Disk(_))))=>self.tool(label,window,cx),
            #[cfg(windows)]
            "Tools" => self.writes.notice="Wait for a local drive folder to load".into(),
            "Batch Rename" if self.selection.count() == 0 => {
                self.writes.notice = "Select files or folders first".into()
            }
            "Batch Rename" if self.pending.is_some() || self.source.is_none() => {
                self.writes.notice = "Wait for the folder to load".into()
            }
            "Batch Rename" => self.batch.open(
                self.selection.snapshot().checked(self.results.is_some()),
                window,
                cx,
            ),
            "Undo batch" => {
                if self
                    .writes
                    .pending
                    .iter()
                    .any(|j| matches!(j.1, "Batch Rename" | "Undo batch"))
                {
                    self.writes.notice = "Wait for the current rename to finish".into();
                } else if let Some(plan) = self.batch.undo.clone() {
                    self.writes.center = true;
                    self.submit(label, FileOperation::BatchRename(plan), cx)
                } else {
                    self.writes.notice = "No batch rename to undo in this session".into();
                }
            }
            "Tasks" => {
                self.writes.reviewing = None;
                self.writes.center = !self.writes.center;
            }
            "Next" | "Previous" | "Pause" | "Resume" | "Stop" | "Remove" | "Retry"
            | "Clear history" | "Review" | "Mark reviewed" | "Copy details" => {
                return self.task_control(label, window, cx);
            }
            #[cfg(windows)]
            "Cancel task" if self.writes.pending.is_empty() && self.tools.running => {
                self.tool("Cancel scan", window, cx)
            }
            "Cancel task" => {
                if let Some((_, _, c, _)) = self.writes.pending.front() {
                    c.request();
                    self.writes.notice = "Cancelling…".into()
                }
            }
            "Cancel" => {}
            "Recycle" | "Permanently delete" => {
                if let Some(Prompt::Delete(mode, snapshot, _)) = prompt
                    && matches!(
                        (label, mode),
                        ("Recycle", DeleteMode::Recycle)
                            | ("Permanently delete", DeleteMode::PermanentConfirmed)
                    )
                {
                    self.submit(label, FileOperation::Delete(snapshot, mode), cx)
                }
            }
            "Archives" => self.create_archive(window, cx),
            "Create ZIP" | "Extract ZIP" => {
                if self
                    .selection
                    .snapshot()
                    .entries()
                    .take(257)
                    .any(|entry| entry.kind.is_directory())
                {
                    self.writes.notice = "ZIP operations require regular files".into();
                } else if self.pending.is_some()
                    || self.results.is_some()
                    || self.source.is_none()
                    || self.selection.count() == 0
                    || self.selection.count() > 256
                    || (label == "Extract ZIP" && self.selection.count() != 1)
                {
                    self.writes.notice =
                        "Select one ZIP to extract or 1-256 files to pack in a loaded folder"
                            .into();
                } else {
                    let snap = self.selection.snapshot();
                    self.submit(
                        label,
                        if label == "Create ZIP" {
                            FileOperation::PackZip(snap)
                        } else {
                            FileOperation::UnpackZip(snap)
                        },
                        cx,
                    );
                }
            }
            "Paste" | "New" | "Rename" | "Delete" | "Permanent" | "Move across" | "Copy across"
                if self.pending.is_some()
                    || (self.source.is_none() && self.selection.count() > 0) =>
            {
                self.writes.notice = "Wait for the folder to load".into()
            }
            "Paste" => {
                if self
                    .writes
                    .pending
                    .iter()
                    .any(|j| matches!(j.1, "Cut" | "Copy" | "Paste"))
                {
                    self.writes.notice = "Wait for clipboard task".into()
                } else if let Some(l) = self.history.current() {
                    self.submit(
                        label,
                        FileOperation::PasteSystem(l.0.clone(), anova_fs::sequence()),
                        cx,
                    )
                } else {
                    self.writes.notice = "Clipboard empty".into()
                }
            }
            "New" | "Rename" => {
                let mut src = None;
                let mut name = String::new();
                if label == "Rename" {
                    let Some(entry) = self.selection.single() else {
                        self.writes.notice = "Select one item".into();
                        cx.notify();
                        return;
                    };
                    src = Some((entry.clone(), self.results.is_some()));
                    name = entry.name.to_str().unwrap_or_default().into()
                }
                let Some(parent) = self.history.current().map(|l| l.0.clone()) else {
                    return;
                };
                self.writes.prompt = Some(Prompt::Name(src, parent));
                self.writes.input.update(cx, |input, cx| {
                    input.set_value(name, window, cx);
                    input.focus(window, cx)
                })
            }
            _ if self.selection.count() == 0 => self.writes.notice = "Select files first".into(),
            "Copy across" | "Move across" => {
                let tab = self.workspace.current();
                if let Some(other) = tab.panes.get(1 - tab.side)
                    && !other.zip.active
                    && other.pending.is_none()
                    && !matches!(other.load, LoadState::Failed(_))
                    && let Some(dest) = other.history.current()
                    && self.history.current() != Some(dest)
                    && self.pending.is_none()
                {
                    let mode = if label == "Copy across" {
                        ClipboardMode::Copy
                    } else {
                        ClipboardMode::Cut
                    };
                    self.submit(
                        label,
                        FileOperation::Transfer(
                            self.selection.snapshot().checked(self.results.is_some()),
                            mode,
                            dest.0.clone(),
                        ),
                        cx,
                    )
                } else {
                    self.writes.notice = "Choose two different, accessible folders first".into()
                }
            }
            "Copy" | "Cut" => self.submit(
                label,
                FileOperation::Clipboard(
                    self.selection.snapshot().checked(self.results.is_some()),
                    if label == "Copy" {
                        ClipboardMode::Copy
                    } else {
                        ClipboardMode::Cut
                    },
                ),
                cx,
            ),
            "Delete" | "Permanent" => {
                self.writes.prompt = Some(Prompt::Delete(
                    if label == "Delete" {
                        DeleteMode::Recycle
                    } else {
                        DeleteMode::PermanentConfirmed
                    },
                    self.selection.snapshot().checked(self.results.is_some()),
                    self.selection.count(),
                ));
                self.writes.focus.focus(window)
            }
            _ => {}
        }
        cx.notify()
    }
    fn selected_task(&self) -> usize {
        self.writes
            .pending
            .iter()
            .position(|x| Some(x.0) == self.writes.selected)
            .unwrap_or_default()
    }
    pub(crate) fn task_control(
        &mut self,
        label: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.writes.center || self.modal() {
            return;
        }
        if matches!(label, "Review" | "Mark reviewed" | "Copy details") {
            self.review_record(label, cx);
            return;
        }
        let i = self.selected_task();
        let n = self.writes.pending.len();
        #[cfg(windows)]
        if n == 0 && self.tools.running && matches!(label, "Stop" | "Remove") {
            self.tool("Cancel scan", _window, cx);
            return;
        }
        if label == "Clear history" && n == 0 {
            if let Some(w) = &self.writes.worker {
                w.clear_history()
            }
            self.writes.details.clear();
            self.writes.retries.clear();
            let previous = self.batch.undo.take();
            cx.background_executor()
                .spawn(async move { drop(previous) })
                .detach();
            self.writes.notice.clear();
            self.writes.center = false;
        } else if label == "Retry" && n == 0 {
            if let Some(spec) = self.writes.retries.pop_front() {
                self.submit("Retry", FileOperation::Retry(spec), cx)
            }
        } else if let Some((id, _, token, _)) = self.writes.pending.get(i) {
            match label {
                "Next" | "Previous" => {
                    self.writes.selected = Some(
                        self.writes.pending[if label == "Next" {
                            (i + 1) % n
                        } else {
                            (i + n - 1) % n
                        }]
                        .0,
                    )
                }
                "Pause" | "Resume" => {
                    if token.state() == TaskState::Paused {
                        token.resume()
                    } else {
                        token.pause()
                    }
                }
                "Stop" | "Remove"
                    if !self.writes.worker.as_ref().is_some_and(|w| w.remove(*id)) =>
                {
                    token.request()
                }
                _ => {}
            }
        }
        cx.notify()
    }
    fn review_record(&mut self, label: &str, cx: &mut Context<Self>) {
        let w = &mut self.writes;
        let (Some(record), Some(worker)) = (&w.recovery.first, &w.worker) else {
            return;
        };
        let id = record.id;
        if label == "Copy details" {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(format!(
                "{}\n{}",
                record.details, record.guidance
            )));
            w.notice = "Copied recovery details".into();
        } else if w.saving_review {
            return;
        } else if w.reviewing != Some(id) {
            w.reviewing = Some(id);
        } else {
            let recovery = worker.recovery.clone();
            w.reviewing = None;
            w.saving_review = true;
            cx.spawn(async move |shell, cx| {
                let result = cx
                    .background_executor()
                    .spawn(async move { recovery.acknowledge(id) })
                    .await;
                let _ = shell.update(cx, |s, cx| {
                    s.writes.saving_review = false;
                    s.writes.notice = match result {
                        Ok(()) => "Marked reviewed. No data files changed.".into(),
                        Err(error) => format!("Review was not saved. {error}"),
                    };
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify()
    }

    pub(crate) fn task_center(
        &self,
        t: Tokens,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        if !self.writes.center {
            return None;
        }
        let w = &self.writes;
        let i = self.selected_task();
        let mut head = div()
            .flex()
            .items_center()
            .gap(Tokens::GAP)
            .child("Tasks | Ctrl+J");
        let mut list = div()
            .id("task-history")
            .overflow_y_scroll()
            .h(px(144.))
            .px(Tokens::GUTTER);
        if let Some(error) = &w.recovery.error {
            list = list.child(div().text_color(t.error).child(error.clone()));
        }
        if let Some(record) = &w.recovery.first {
            let confirming = w.reviewing == Some(record.id);
            let mut card = div()
                .flex()
                .flex_col()
                .bg(t.panel)
                .px(Tokens::GAP)
                .rounded(Tokens::RADIUS)
                .border_1()
                .border_color(t.border)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(Tokens::GAP)
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .text_color(t.accent)
                                .child(format!(
                                    "Recovery • {} to review • {}",
                                    w.recovery.pending, record.title
                                )),
                        )
                        .child(command_button("Copy details", t, cx))
                        .when(!w.saving_review, |d| {
                            d.child(command_button(
                                if confirming {
                                    "Mark reviewed"
                                } else {
                                    "Review"
                                },
                                t,
                                cx,
                            ))
                        }),
                )
                .child(if confirming {
                    "Dismiss this record only after checking the files. No data files will change."
                } else {
                    record.guidance
                });
            for line in record.details.lines().skip(1) {
                card = card.child(
                    div()
                        .truncate()
                        .child(line.chars().take(180).collect::<String>()),
                );
            }
            list = list.child(card.child(
                div().text_color(t.muted).text_size(Tokens::SMALL).child(
                    "Alt+Shift+D copies details • Alt+Shift+R reviews • Ctrl+J closes Tasks",
                ),
            ));
        }
        #[cfg(windows)]
        if let Some(row) = self.index_task(t, cx) {
            list = list.child(row);
        }
        #[cfg(windows)]
        if !self.tools.status.is_empty() {
            list = list.child(
                div()
                    .child(self.tools.status.clone())
                    .child(command_button("Tools", t, cx))
                    .when(self.tools.running, |d| {
                        d.child(command_button("Cancel scan", t, cx))
                    }),
            )
        }
        if let Some((_, _, token, _)) = w.pending.get(i) {
            head = head
                .child(command_button("Previous", t, cx))
                .child(command_button("Next", t, cx));
            if token.pausable() && matches!(token.state(), TaskState::Running | TaskState::Paused) {
                head = head.child(command_button(
                    if token.state() == TaskState::Paused {
                        "Resume"
                    } else {
                        "Pause"
                    },
                    t,
                    cx,
                ))
            }
            head = head.child(command_button(
                if token.state() == TaskState::Pending {
                    "Remove"
                } else {
                    "Stop"
                },
                t,
                cx,
            ));
        } else {
            head = head.child(command_button("Clear history", t, cx));
            if self.batch.undo.is_some() && !self.zip.active {
                head = head.child(command_button("Undo batch", t, cx));
            }
            if let Some(spec) = w.retries.front()
                && !self.zip.active
            {
                head = head.child(command_button("Retry", t, cx)).child(
                    div().flex_1().truncate().child(format!(
                        "Copy {} -> {}",
                        spec.source.display(),
                        spec.parent.display()
                    )),
                )
            }
        }
        for (index, (id, label, token, _)) in w.pending.iter().enumerate() {
            let detail = w
                .snapshots
                .get(id)
                .map(|p| progress(p, token.state() == TaskState::Running))
                .unwrap_or_default();
            list = list.child(div().when(index == i, |d| d.bg(t.hover)).child(format!(
                "#{} {label} | {:?} | {detail}",
                id.0,
                token.state()
            )))
        }
        for detail in &w.details {
            list = list.child(div().child(detail.clone()))
        }
        if let Some(worker) = &w.worker {
            let (history, failed) = worker.history();
            list = list.child(if failed {
                "History unavailable | clear to reset"
            } else {
                "Recent tasks"
            });
            for row in history {
                list = list.child(div().child(row))
            }
        }
        Some(
            div()
                .bg(t.surface)
                .flex_shrink_0()
                .child(head.px(Tokens::GUTTER))
                .child(list),
        )
    }
    pub fn task_panel(&self, t: Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let active = self.writes.pending.front();
        let notice = match active {
            Some((id, _, token, _)) if token.state() == TaskState::Paused => format!(
                "Paused | {}",
                self.writes
                    .snapshots
                    .get(id)
                    .map(|p| progress(p, false))
                    .unwrap_or_default()
            ),
            Some((_, _, token, _)) if token.state() == TaskState::Cancelling => {
                "Cancelling...".into()
            }
            _ => self.writes.notice.clone(),
        };
        div()
            .flex()
            .items_center()
            .bg(t.surface)
            .px(Tokens::GUTTER)
            .gap(Tokens::GAP)
            .child(command_button("Tasks", t, cx))
            .when(
                self.writes.recovery.first.is_some() || self.writes.recovery.error.is_some(),
                |d| d.child(div().text_color(t.error).child("Recovery • Ctrl+J")),
            )
            .map(|d| d.h(Tokens::TOOL).flex_shrink_0())
            .when_some(active, |d, (id, label, _, _)| {
                d.child(format!(
                    "#{} {label} · {} queued",
                    id.0,
                    self.writes.pending.len() - 1
                ))
            })
            .child(div().flex_1().truncate().child(notice))
            .when(active.is_some(), |d| {
                d.child(command_button("Cancel task", t, cx))
            })
    }
    fn prompt_commands(&self) -> &'static [&'static str] {
        if self.conflict() {
            return &["Cancel", "Skip", "Keep both", "Replace"];
        }
        match self.writes.prompt {
            Some(Prompt::Delete(DeleteMode::PermanentConfirmed, _, _)) => {
                &["Cancel", "Permanently delete"]
            }
            Some(Prompt::Delete(_, _, _)) => &["Cancel", "Recycle"],
            Some(Prompt::Name(None, _)) => &["", "Create file", "Create folder", "Cancel"],
            Some(Prompt::Name(Some(_), _)) => &["", "Save", "Cancel"],
            Some(Prompt::Menu(_)) => &TOOLS,
            None => &[],
        }
    }

    pub(super) fn prompt_key(
        &mut self,
        key: &str,
        back: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let items = self.prompt_commands();
        let input = self.writes.input.read(cx).focus_handle(cx).is_focused(w);
        if items.is_empty() || (input && key != "tab") {
            return;
        }
        let current = self
            .writes
            .prompt_choice
            .and_then(|value| items.iter().position(|&s| value == s));
        match key {
            "tab" | "up" | "down" | "left" | "right" => {
                let reverse = back || matches!(key, "up" | "left");
                let i = if reverse {
                    (current.unwrap_or(0) + items.len() - 1) % items.len()
                } else {
                    current.map_or(usize::from(input), |i| (i + 1) % items.len())
                };
                if items[i].is_empty() {
                    self.writes.prompt_choice = None;
                    self.writes.input.update(cx, |s, cx| s.focus(w, cx));
                } else {
                    self.writes.prompt_choice = Some(items[i]);
                    self.writes.focus.focus(w);
                }
            }
            "enter" | "space" if !input => {
                if let Some(i) = current {
                    self.command(items[i], w, cx)
                }
            }
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }

    pub fn overlay(&self, t: Tokens, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let choice = self.writes.prompt_choice;
        let action = |label: &'static str, cx: &mut Context<Shell>| {
            button(label, label, t)
                .when(choice == Some(label), |d| {
                    d.bg(t.selection).border_1().border_color(t.focus)
                })
                .on_click(cx.listener(move |s, _, w, cx| s.command(label, w, cx)))
        };
        let mut card = div()
            .id("prompt")
            .flex()
            .flex_col()
            .gap(Tokens::GAP)
            .rounded(Tokens::RADIUS)
            .p_4()
            .bg(t.panel)
            .border_1()
            .border_color(t.border)
            .w(px(540.))
            .max_h(px(390.))
            .overflow_y_scroll()
            .occlude();
        let buttons: &[&'static str];
        if let Some(c) = &self.writes.conflict {
            let describe = |item: &ConflictItem| {
                let time: chrono::DateTime<chrono::Local> = item.modified.into();
                let kind = if item.directory {
                    "Folder".to_string()
                } else {
                    format!("File · {} B", item.size)
                };
                format!("{kind} · {}", time.format("%Y-%m-%d %H:%M:%S"))
            };
            card = card
                .child(format!(
                    "Task #{} | Destination already exists",
                    self.writes.conflict_id.map_or(0, |v| v.0)
                ))
                .child(format!("From  {}", c.source.display()))
                .child(describe(&c.details[0]))
                .child(format!("To  {}", c.target.display()))
                .child(describe(&c.details[1]))
                .when(c.details.iter().all(|i| i.directory), |d| {
                    d.child("Replace merges these folders.")
                })
                .child(command_button(
                    if self.writes.all {
                        "✓ Apply to all"
                    } else {
                        "Apply to all"
                    },
                    t,
                    cx,
                ));
            buttons = &["Replace", "Skip", "Keep both", "Cancel"];
        } else {
            match self.writes.prompt.as_ref()? {
                Prompt::Menu(point) => {
                    card = card
                        .w(px(180.))
                        .absolute()
                        .left(point.x)
                        .top(point.y)
                        .children(TOOLS.map(|label| action(label, cx)));
                    buttons = &["Cancel"];
                }
                Prompt::Name(path, _) => {
                    card = card
                        .child(if path.is_some() { "Rename" } else { "New item" })
                        .child(Input::new(&self.writes.input));
                    buttons = if path.is_some() {
                        &["Save", "Cancel"]
                    } else {
                        &["Create file", "Create folder", "Cancel"]
                    };
                }
                Prompt::Delete(mode, _, count) => {
                    let permanent = *mode == DeleteMode::PermanentConfirmed;
                    let noun = if *count == 1 { "item" } else { "items" };
                    let message = if permanent {
                        format!(
                            "Permanently delete {count} selected {noun} and all contents? This cannot be undone."
                        )
                    } else {
                        format!("Move {count} selected {noun} to the Recycle Bin?")
                    };
                    card = card.child(message);
                    buttons = if permanent {
                        &["Cancel", "Permanently delete"]
                    } else {
                        &["Cancel", "Recycle"]
                    };
                }
            }
        }
        Some(
            div()
                .id("modal")
                .absolute()
                .inset_0()
                .occlude()
                .track_focus(&self.writes.focus)
                .flex()
                .items_center()
                .justify_center()
                .bg(gpui::rgba(0x00000055))
                .child(
                    card.child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(Tokens::GAP)
                            .children(buttons.iter().map(|label| action(label, cx))),
                    ),
                ),
        )
    }
}

pub struct Drag(pub SelectionSnapshot);
pub struct DragLabel;
impl gpui::Render for DragLabel {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .bg(gpui::rgb(0x204265))
            .text_color(gpui::white())
            .p_2()
            .child("Copy · Shift to move")
    }
}
impl Shell {
    fn drop_folder(&self, id: PaneId) -> Option<PathBuf> {
        if self.modal() {
            return None;
        }
        self.workspace
            .tabs
            .iter()
            .flat_map(|t| &t.panes)
            .find(|p| p.id == id && !p.zip.active && p.pending.is_none())?
            .history
            .current()
            .map(|l| l.0.clone())
    }
    pub fn transfer_drop(&mut self, id: PaneId, drag: &Drag, w: &Window, cx: &mut Context<Self>) {
        let keys = w.modifiers();
        if keys.alt || keys.control && keys.shift {
            return;
        }
        if let Some(dest) = self.drop_folder(id) {
            let mode = if keys.shift {
                ClipboardMode::Cut
            } else {
                ClipboardMode::Copy
            };
            self.submit(
                "Drop",
                FileOperation::Transfer(drag.0.clone(), mode, dest),
                cx,
            )
        }
    }
    pub fn drop_zone(&self, id: PaneId) -> impl IntoElement + use<> {
        let folder = self.drop_folder(id);
        let zones = self.writes.zones.clone();
        gpui::canvas(
            move |bounds, w, _| {
                if let Some(folder) = folder {
                    let scale = w.scale_factor();
                    zones.add(
                        [bounds.left(), bounds.top(), bounds.right(), bounds.bottom()]
                            .map(|p| (f32::from(p) * scale).round() as i32),
                        folder,
                    );
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }
    pub fn export(&mut self, selection: SelectionSnapshot, w: &mut Window, cx: &mut Context<Self>) {
        let Some(owner) = self.writes.owner else {
            return;
        };
        if self.writes.native_busy || self.modal() {
            return;
        }
        let (tx, rx) = async_channel::bounded(1);
        self.writes.native_busy = true;
        if std::thread::Builder::new()
            .name("anova-export".into())
            .spawn(move || {
                let _ = tx.send_blocking(anova_fs::interaction::prepare_drag(selection).ok());
            })
            .is_err()
        {
            self.writes.native_busy = false;
            return;
        }
        cx.spawn_in(w, async move |shell, cx| {
            let (finish, complete) = async_channel::bounded(1);
            let success = match rx.recv().await {
                Ok(Some(ids)) => {
                    anova_fs::interaction::schedule_drag(owner, ids, finish)
                        && complete.recv().await == Ok(true)
                }
                _ => false,
            };
            let _ = cx.update(|_, cx| {
                shell.update(cx, |this, cx| {
                    this.writes.native_busy = false;
                    if !success {
                        this.writes.notice = "Shell drag failed".into()
                    }
                    cx.notify()
                })
            });
        })
        .detach();
    }
}
