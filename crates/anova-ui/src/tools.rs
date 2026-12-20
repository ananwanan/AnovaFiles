use crate::{Shell, Tokens, chrome::button};
use anova_fs::tools::{Job, Row};
use gpui::{
    AppContext, ClipboardItem, Context, Entity, FocusHandle, Window, div, prelude::*, uniform_list,
};
use gpui_component::{
    Sizable,
    input::{Input, InputState},
};
use std::sync::{Arc, atomic::Ordering};
const ALG: [&str; 6] = [
    "SHA256",
    "CRC32",
    "MD5 legacy",
    "SHA1 legacy",
    "SHA512",
    "BLAKE3",
];
pub struct Tools {
    pub active: bool,
    focus: FocusHandle,
    field: Entity<InputState>,
    job: Job,
    pub status: String,
    pub running: bool,
    partial: Vec<Row>,
    scanning: bool,
    workers: u8,
    visible: Option<Vec<usize>>,
    scope: Option<Arc<(Vec<std::path::PathBuf>, String)>>,
    rows: Arc<Vec<Row>>,
    index: usize,
    confirm: Option<usize>,
    looking: bool,
    overwrite: Option<(String, anova_core::FileStamp)>,
    bulk: bool,
    all: Arc<Vec<Row>>,
    tree: Arc<Vec<usize>>,
    jump: Option<std::path::PathBuf>,
    folder: Option<std::path::PathBuf>,
    allocated: bool,
    total: u128,
    current: bool,
}
impl Drop for Tools {
    fn drop(&mut self) {
        self.job.cancel.store(true, Ordering::Relaxed)
    }
}
impl Tools {
    pub fn stop_for_close(&mut self) -> bool {
        if self.workers == 0 {
            return false;
        }
        self.job.cancel.store(true, Ordering::Relaxed);
        self.status = "Cancelling tools before shutdown".into();
        true
    }
    pub fn new(w: &mut Window, cx: &mut Context<Shell>) -> Self {
        Self {
            active: false,
            focus: cx.focus_handle(),
            field: cx.new(|cx| InputState::new(w, cx)),
            job: Job {
                algorithms: [true, false, false, false, false, false],
                ..Default::default()
            },
            status: String::new(),
            running: false,
            partial: Vec::new(),
            scanning: false,
            workers: 0,
            visible: None,
            scope: None,
            rows: Default::default(),
            index: 0,
            confirm: None,
            looking: false,
            overwrite: None,
            bulk: false,
            all: Default::default(),
            tree: Default::default(),
            jump: None,
            folder: None,
            total: 0,
            allocated: false,
            current: false,
        }
    }
}
impl Shell {
    pub fn tool(&mut self, label: &'static str, w: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let folder = self.history.current().map(|x| x.0.clone());
        let selection = self.selection.snapshot();
        let empty = self.selection.count() == 0;
        let t = &mut self.tools;
        let overwrite = t.overwrite.take();
        let bulk = std::mem::take(&mut t.bulk);
        let confirm = t.confirm.take();
        let index = t.index;
        let scan = matches!(
            label,
            "Disk Usage" | "Calculate" | "Find Duplicates" | "Verify" | "Manifest"
        );
        match label {
            "Tools" => {
                t.active = true;
                t.focus.focus(w);
            }
            "Hide" => {
                t.active = false;
                self.files_focus.focus(w);
            }
            "Cancel scan" => {
                if t.running {
                    t.job.cancel.store(true, Ordering::Relaxed);
                    t.status = "Cancelling".into()
                }
            }
            "Batch Rename" => {
                t.active = false;
                self.command(label, w, cx);
            }
            "Copy path" | "Copy hash" | "Copy size" | "Copy line" => {
                if let Some(r) = t.rows.get(t.index) {
                    cx.write_to_clipboard(ClipboardItem::new_string(match label {
                        "Copy path" => r.path.display().to_string(),
                        "Copy size" => r.size.to_string(),
                        "Copy line" => format!("{}  {}", r.digest, r.path.display()),
                        _ => r.digest.clone(),
                    }))
                }
            }
            _ if t.workers >= 2 || (t.running && !(scan && t.scanning)) => (),
            "Review marked" | "Confirm marked" | "Keep first" | "Keep newest" | "Keep oldest"
            | "Toggle" | "Invert"
                if t.visible.is_some() =>
            {
                t.status = "Expand all before marking or reviewing files".into()
            }
            "Expand all" => {
                t.visible = None;
            }
            "Quick Look" => {
                let Some(row) = t
                    .rows
                    .get(index)
                    .filter(|r| r.info.is_some() && !r.directory())
                else {
                    t.status = "Select a file to preview".into();
                    return;
                };
                let path = row.path.clone();
                t.looking = true;
                self.tool_preview(Some(path), w, cx);
                self.preview.focus.focus(w)
            }
            "Back to results" => {
                t.looking = false;
                t.focus.focus(w);
                self.tool_preview(None, w, cx)
            }
            "Confirm marked" if !bulk => (),
            "Confirm recycle" if confirm != Some(index) => (),
            "Current" => t.current = !t.current,
            "Recursive" => t.job.shallow = !t.job.shallow,
            "Hidden" => t.job.hidden = !t.job.hidden,
            "System" => t.job.system = !t.job.system,
            _ if ALG.contains(&label) => {
                for (i, a) in ALG.iter().enumerate() {
                    if label == *a {
                        t.job.algorithms[i] ^= true
                    }
                }
            }
            _ => {
                let Some(folder) = folder else {
                    return;
                };

                let current = t.current || empty;
                let mut job = t.job.clone();
                job.metrics = Arc::default();
                job.argument = t.field.read(cx).value().trim().to_string();
                let (tx, rx) = async_channel::bounded(1);
                job.progress = Some(tx);
                let old = t.rows.clone();
                let mut scope = t.scope.clone();
                let mut all = t.all.clone();
                let mut tree = t.tree.clone();
                let mut location = t.folder.clone();
                if label == "Navigate" {
                    location = t.jump.take()
                }
                let mut allocated = t.allocated;
                let disk = !all.is_empty();
                if label == "Drill" {
                    let Some(row) = old.get(index).filter(|r| r.directory()) else {
                        return;
                    };
                    location = Some(row.path.clone())
                }
                if label == "Parent" {
                    location = location.and_then(|p| p.parent().map(|x| x.to_owned()))
                }
                if matches!(label, "All sizes" | "Files" | "Folders" | "Extensions") {
                    location = None
                }
                if label == "Allocated" {
                    allocated = !allocated
                }

                let task = if let Some(ops) = self.writes.worker.as_mut() {
                    match ops.begin_tool(label) {
                        Ok(id) => Some(id),
                        Err(e) => {
                            t.status = format!("Task queue unavailable: {e}");
                            return;
                        }
                    }
                } else {
                    None
                };
                t.job.cancel.store(true, Ordering::Relaxed);
                job.cancel = Arc::default();
                let generation = job.cancel.clone();
                t.workers += 1;
                t.scanning = scan;
                let started = std::time::Instant::now();
                t.job.cancel = job.cancel.clone();
                t.partial.clear();
                t.running = true;
                t.status = format!("{label} • Starting");
                cx.spawn(async move |shell, cx| {
                    let worker = cx.background_executor().spawn(async move {
                        let roots: Vec<std::path::PathBuf> = if current {
                            vec![folder]
                        } else {
                            selection.iter_paths().map(|x| x.to_owned()).collect()
                        };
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
                            repeat.argument = spec.1.clone();
                            repeat.duplicates(spec.0.clone()).map(Some)
                        };
                        let result = (|| match label {
                            "Recycle one" => {
                                job.review_one(&old,index)?;
                                Ok(None)
                            }
                            "Review marked" | "Confirm marked" => {
                                let execute = label == "Confirm marked";
                                count = job.recycle_marked(&old, execute)?;
                                estimate=old.iter().filter(|r|r.marked).try_fold(0u128,|sum,r|Some(sum+u128::from(r.allocated?)));
                                if execute { refresh(&job) } else { Ok(None) }
                            }
                            "Keep first" | "Keep newest" | "Keep oldest" | "Toggle" | "Clear"
                            | "Invert" => job.mark(&old, label, index).map(Some),
                            "Reverse" | "By name" | "By size" | "By date" | "By path"
                            | "By group" | "Members" | "Duplicate bytes" | "Reclaimable" => {
                                job.sorted(&old, label).map(Some)
                            }
                            "Copy all" => {
                                copy = Some(job.copy_lines(&old)?);
                                Ok(None)
                            }
                            "Files" | "Folders" | "Extensions" => {
                                job.summary(&all, label, allocated).map(Some)
                            }
                            "Disk Usage" => {
                                let roots = if job.argument.is_empty() {
                                    roots
                                } else {
                                    vec![job.argument.clone().into()]
                                };
                                let rows = job.usage(roots)?;
                                location = if rows.first().is_some_and(|r| {
                                    r.directory()
                                        && r.path.parent().is_some()
                                        && rows.iter().all(|x| x.path.starts_with(&r.path))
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
                                job.view(&all, location.as_deref(), allocated, "").map(Some)
                            }
                            "Navigate" | "Drill" | "Parent" | "Allocated" | "Filter"
                            | "All sizes" => job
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
                                Ok(None)
                            }
                            "Find Duplicates" => {
                                scope = Some(Arc::new((roots.clone(), job.argument.clone())));
                                job.duplicates(roots).map(Some)
                            }
                            "Collapse" | "Match rows" => {
                                let group = if label == "Collapse" {
                                    old.get(index).map(|r| r.group)
                                } else {
                                    None
                                };
                                visible = Some(job.visible(&old, group)?);
                                Ok(None)
                            }
                            "Confirm recycle" => {
                                job.recycle_one(&old, index)?;
                                count = 1;
                                refresh(&job)
                            }
                            "Export" | "Replace output" => {
                                let approved = if label == "Replace output" {
                                    Some(
                                        overwrite
                                            .filter(|(path, _)| path == &job.argument)
                                            .ok_or_else(|| {
                                                std::io::Error::other(
                                                    "Destination changed. Export again.",
                                                )
                                            })?
                                            .1,
                                    )
                                } else if let Some(stamp) = job.existing_output()? {
                                    prompt = Some((job.argument.clone(), stamp));
                                    return Ok(None);
                                } else {
                                    None
                                };
                                job.export_checked(&old, approved)?;
                                count = old.len();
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
                        })();
                        let problems = result
                            .as_ref()
                            .ok()
                            .and_then(|r| r.as_ref())
                            .map_or(0, |rows| rows.iter().filter(|r| r.state.problem()).count());
                        let total = result
                            .as_ref()
                            .ok()
                            .and_then(|r| r.as_ref())
                            .map_or(0, |rows| rows.iter().map(|r| weight(r, allocated)).sum());
                        (
                            result, all, location, allocated, total, problems, copy, count, prompt,
                            scope, visible, tree, estimate,
                        )
                    });
                    while let Ok((msg, batch)) = rx.recv().await {
                        if shell
                            .update(cx, |s, cx| {
                                if Arc::ptr_eq(&generation, &s.tools.job.cancel)
                                    && !generation.load(Ordering::Relaxed)
                                {
                                    if !batch.is_empty() {
                                        s.tools.partial = batch;
                                    }
                                    s.tools.status = format!(
                                        "{label} • {:.1}s • {msg}",
                                        started.elapsed().as_secs_f32()
                                    );
                                }
                                cx.notify()
                            })
                            .is_err()
                        {
                            return;
                        }
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(80))
                            .await;
                    }
                    let (
                        result,
                        all,
                        location,
                        allocated,
                        total,
                        problems,
                        copy,
                        count,
                        prompt,
                        scope,
                        visible,
                        tree, estimate,
                    ) = worker.await;
                    let _ = shell.update(cx, |s, cx| {
                        if let (Some(ops), Some(id)) = (&s.writes.worker, task) {
                            use anova_core::TaskState;
                            let state = match &result {
                                _ if generation.load(Ordering::Relaxed) && scan => {
                                    TaskState::Cancelled
                                }
                                Err(_) if generation.load(Ordering::Relaxed) => {
                                    TaskState::Cancelled
                                }
                                Err(_) => TaskState::Failed,
                                Ok(_) if problems > 0 => TaskState::Partial,
                                Ok(_) => TaskState::Completed,
                            };
                            ops.finish_tool(
                                id,
                                label,
                                state,
                                if count > 0 {
                                    count
                                } else {
                                    result
                                        .as_ref()
                                        .ok()
                                        .and_then(|v| v.as_ref())
                                        .map_or(0, Vec::len)
                                },
                                started.elapsed(),
                            )
                        }
                        let t = &mut s.tools;
                        t.workers = t.workers.saturating_sub(1);
                        if !Arc::ptr_eq(&generation, &t.job.cancel) {
                            cx.background_executor()
                                .spawn(async move {
                                    drop(result);
                                    drop(all)
                                })
                                .detach();
                            cx.notify();
                            return;
                        }
                        if let Some(text) = copy {
                            cx.write_to_clipboard(ClipboardItem::new_string(text))
                        }
                        t.partial.clear();
                        t.running = false;
                        t.scanning = false;
                        t.status = match result {
                            Ok(Some(rows)) => {
                                t.visible = None;
                                if label == "Find Duplicates" {
                                    t.scope = scope
                                } else if scan {
                                    t.scope = None
                                }
                                let usage = (disk
                                    && matches!(
                                        label,
                                        "Reverse"
                                            | "By name"
                                            | "By size"
                                            | "By date"
                                            | "By path"
                                            | "By group"
                                    ))
                                    || matches!(
                                        label,
                                        "Disk Usage"
                                            | "Navigate"
                                            | "Drill"
                                            | "Parent"
                                            | "Allocated"
                                            | "Filter"
                                            | "All sizes"
                                            | "Files"
                                            | "Folders"
                                            | "Extensions"
                                    );
                                let previous = std::mem::replace(
                                    &mut t.all,
                                    if usage { all } else { Arc::default() },
                                );
                                cx.background_executor()
                                    .spawn(async move { drop(previous) })
                                    .detach();
                                t.tree = if usage { tree } else { Default::default() };
                                t.folder = if usage { location } else { None };
                                t.allocated = allocated;
                                t.total = total;
                                let unit = if rows.len() == 1 { "row" } else { "rows" };
                                let outcome = if generation.load(Ordering::Relaxed) {
                                    "Cancelled • "
                                } else {
                                    ""
                                };
                                let msg = format!(
                                    "{outcome}{label} • {} {unit} • {problems} errors or skips",
                                    rows.len()
                                );
                                let old = std::mem::replace(&mut t.rows, Arc::new(rows));
                                cx.background_executor()
                                    .spawn(async move { drop(old) })
                                    .detach();
                                t.index = if label == "Toggle" { index } else { 0 };
                                msg
                            }
                            Ok(None) if visible.is_some() => {
                                t.visible = visible;
                                let view = t.visible.as_deref().unwrap_or_default();
                                t.index = view.first().copied().unwrap_or(t.rows.len());
                                format!("{} visible • Expand all restores every row", view.len())
                            }
                            Ok(None) if label=="Recycle one" && index==t.index=>{
                                t.confirm=Some(index);
                                format!("Recycle {}? Verified an independent copy.", t.rows[index].path.display())
                            }
                            Ok(None) if label == "Review marked" => {
                                t.bulk = true;
                                format!(
                                    "Recycle {count} marked files? ~{} B after emptying the Recycle Bin. Review marked paths.",estimate.map_or("?".into(),|x|x.to_string())
                                )
                            }
                            Ok(None) if prompt.is_some() => {
                                t.overwrite = prompt;
                                format!(
                                    "Replace {}? Existing data will be lost.",
                                    t.overwrite.as_ref().map_or("", |v| v.0.as_str())
                                )
                            }
                            Ok(None) => format!("{label} complete"),
                            Err(e) => e.to_string(),
                        };
                        cx.notify()
                    });
                })
                .detach();
            }
        }
    }
    pub fn tools_view(&self, window: &Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let t = Tokens::new(self.theme);
        let state = &self.tools;
        let compact = window.viewport_size().height < gpui::px(620.);
        let control = |label: &'static str, on: bool| {
            button(label, label, t)
                .when(compact, |d| d.h_6())
                .tab_stop(true)
                .on_key_down(cx.listener(move |s, e: &gpui::KeyDownEvent, w, cx| {
                    if e.keystroke.key == "enter" && !e.is_held {
                        cx.stop_propagation();
                        s.tool(label, w, cx)
                    }
                }))
                .focus(|d| d.bg(t.focus).text_color(t.canvas))
                .when(on, |d| d.bg(t.selection).text_color(t.accent))
                .on_click(cx.listener(move |s, _, w, cx| s.tool(label, w, cx)))
        };
        if state.looking {
            return div()
                .size_full()
                .flex()
                .flex_col()
                .bg(t.canvas)
                .text_color(t.text)
                .child(control("Back to results", false))
                .child(self.preview_panel(t, window, cx))
                .into_any_element();
        }
        let bar = || div().flex().flex_wrap().gap_1().items_center();
        let mut root = div()
            .size_full()
            .flex()
            .flex_col()
            .p_3()
            .gap_2()
            .when(compact, |d| d.p_1().gap_1())
            .bg(t.canvas)
            .text_color(t.text)
            .text_size(Tokens::TEXT)
            .track_focus(&state.focus);
        root = root.on_key_down(cx.listener(|s, e: &gpui::KeyDownEvent, w, cx| {
            match e.keystroke.key.as_str() {
                "escape" => s.tool("Hide", w, cx),
                "up" | "down" if s.tools.visible.is_some() => {
                    if let Some(view) = &s.tools.visible
                        && let Ok(at) = view.binary_search(&s.tools.index)
                    {
                        let pos = if e.keystroke.key == "up" {
                            at.saturating_sub(1)
                        } else {
                            at + 1
                        };
                        if let Some(next) = view.get(pos) {
                            s.tools.index = *next;
                            s.tools.confirm = None;
                            cx.notify()
                        }
                    }
                }
                "up" if s.tools.visible.is_none() => {
                    s.tools.bulk = false;
                    s.tools.confirm = None;
                    s.tools.index = s.tools.index.saturating_sub(1);
                    cx.notify()
                }
                "down" if s.tools.visible.is_none() => {
                    s.tools.bulk = false;
                    s.tools.confirm = None;
                    s.tools.index = (s.tools.index + 1).min(s.tools.rows.len().saturating_sub(1));
                    cx.notify()
                }
                _ => {}
            }
        }));
        root = root.child(
            bar()
                .child(div().text_size(Tokens::HEADING).child("Tools"))
                .child(control("Batch Rename", false))
                .child(control("Hide", false))
                .child(control("Cancel scan", false)),
        );
        root = root.child(
            bar()
                .child(control(
                    "Current",
                    state.current || self.selection.count() == 0,
                ))
                .child(control("Recursive", !state.job.shallow))
                .child(control("Hidden", state.job.hidden))
                .child(control("System", state.job.system))
                .child(if state.current || self.selection.count() == 0 {
                    self.history
                        .current()
                        .map(|x| x.0.display().to_string())
                        .unwrap_or_default()
                } else {
                    format!("{} selected", self.selection.count())
                }),
        );
        root = root.child(
            bar().children(
                ALG.into_iter()
                    .enumerate()
                    .map(|(i, a)| control(a, state.job.algorithms[i])),
            ),
        );
        root = root.child(div().text_color(t.muted).child(if compact{"Digest, filter or absolute path • Clear for current scope"}else{"Expected digest, filter or absolute path (clear for current scope) • Manifest reads beside the manifest • Export to a new .csv, .json or checksum file"}));
        root = root.child(Input::new(&state.field).small());
        root = root.child(
            bar().children(
                [
                    "Calculate",
                    "Verify",
                    "Manifest",
                    "Export",
                    "Copy hash",
                    "Copy all",
                    "Copy line",
                    "Copy path",
                    "Copy size",
                ]
                .map(|l| control(l, false)),
            ),
        );
        root = root
            .child(
                bar()
                    .child(control("Find Duplicates", false))
                    .child(control("Disk Usage", false))
                    .child(control("Open", false))
                    .child(control("Show folder", false))
                    .child(control("Recycle one", false))
                    .child(control("Quick Look", false))
                    .when(state.confirm == Some(state.index), |b| {
                        b.child(control("Confirm recycle", true))
                    }),
            )
            .child(div().text_color(t.accent).child(state.status.clone()))
            .when(state.overwrite.is_some(), |d| {
                d.child(control("Replace output", true))
            });
        if state.scanning && !state.partial.is_empty() {
            return root
                .child(
                    div()
                        .text_color(t.muted)
                        .child("Partial results • latest entries"),
                )
                .child(
                    uniform_list(
                        "partial-tools",
                        state.partial.len(),
                        cx.processor(|s, range: std::ops::Range<usize>, _, _| {
                            range
                                .filter_map(|i| s.tools.partial.get(i))
                                .map(|r| {
                                    div().h_8().whitespace_nowrap().overflow_hidden().child(
                                        format!(
                                            "{:?}  {} B   {}",
                                            r.state,
                                            r.size,
                                            r.path.display()
                                        ),
                                    )
                                })
                                .collect::<Vec<_>>()
                        }),
                    )
                    .flex_1(),
                )
                .into_any_element();
        }
        if state.rows.get(state.index).is_some_and(|r| r.group > 0) || state.bulk {
            root = root.child(
                bar()
                    .children(
                        [
                            "Keep first",
                            "Keep newest",
                            "Keep oldest",
                            "Toggle",
                            "Clear",
                            "Invert",
                        ]
                        .map(|l| control(l, false)),
                    )
                    .child(control("Review marked", false))
                    .when(state.bulk, |b| b.child(control("Confirm marked", true))),
            )
        }
        if state.scope.is_some() {
            root = root.child(
                bar()
                    .children(
                        ["Members", "Duplicate bytes", "Reclaimable", "Match rows"]
                            .map(|l| control(l, false)),
                    )
                    .when(
                        state.rows.get(state.index).is_some_and(|r| r.group > 0),
                        |d| d.child(control("Collapse", false)),
                    )
                    .when(state.visible.is_some(), |d| {
                        d.child(control("Expand all", true))
                    }),
            )
        }
        if !state.all.is_empty() {
            root = root.child(
                bar()
                    .child(control("Allocated", state.allocated))
                    .children(
                        [
                            "Drill",
                            "Parent",
                            "All sizes",
                            "Filter",
                            "Files",
                            "Folders",
                            "Extensions",
                        ]
                        .map(|l| control(l, false)),
                    )
                    .children(
                        state
                            .folder
                            .iter()
                            .flat_map(|p| {
                                p.ancestors()
                                    .take_while(|p| {
                                        state
                                            .tree
                                            .binary_search_by(|i| {
                                                state.all[*i].path.as_path().cmp(p)
                                            })
                                            .is_ok()
                                    })
                                    .take(8)
                                    .collect::<Vec<_>>()
                                    .into_iter()
                                    .rev()
                            })
                            .enumerate()
                            .map(|(i, p)| {
                                let path = p.to_owned();
                                div()
                                    .id(("crumb", i))
                                    .cursor_pointer()
                                    .text_color(t.accent)
                                    .hover(|d| d.bg(t.hover))
                                    .child(format!(
                                        " / {}",
                                        p.file_name().unwrap_or(p.as_os_str()).to_string_lossy()
                                    ))
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        s.tools.jump = Some(path.clone());
                                        s.tool("Navigate", w, cx)
                                    }))
                            }),
                    ),
            );
            if state.folder.is_some() && state.total > 0 {
                let mut map = div()
                    .flex()
                    .w_full()
                    .h_20()
                    .when(compact, |d| d.h_10())
                    .bg(t.panel);
                for (id, fraction) in anova_core::tools::strip(
                    state.rows.iter().map(|r| weight(r, state.allocated)),
                    state.total,
                ) {
                    let ratio = fraction as f32;
                    let Some(i) = id else {
                        map = map.child(
                            div()
                                .w(gpui::relative(ratio))
                                .overflow_hidden()
                                .child(format!("Other {:.1}%", ratio * 100.)),
                        );
                        continue;
                    };
                    let r = &state.rows[i];
                    let n = weight(r, state.allocated);
                    let tip = format!("{} • {} B • {:.2}%", r.path.display(), n, ratio * 100.);
                    map = map.child(
                        div()
                            .id(("tile", i))
                            .tooltip(move |w, cx| {
                                gpui_component::tooltip::Tooltip::new(tip.clone()).build(w, cx)
                            })
                            .w(gpui::relative(ratio))
                            .h_full()
                            .overflow_hidden()
                            .bg(if i == state.index {
                                t.selection
                            } else if i % 2 == 0 {
                                t.surface
                            } else {
                                t.border
                            })
                            .border_1()
                            .border_color(t.canvas)
                            .hover(|d| d.bg(t.hover))
                            .on_click(cx.listener(move |s, e: &gpui::ClickEvent, w, cx| {
                                s.tools.index = i;
                                if e.click_count() == 2 {
                                    s.tool("Drill", w, cx)
                                }
                                cx.notify()
                            }))
                            .child(format!(
                                "{:.1}% {}",
                                100. * ratio,
                                r.path.file_name().unwrap_or_default().to_string_lossy()
                            )),
                    )
                }
                root = root.child(map)
            }
        }
        if !state.rows.is_empty() {
            root = root.child(
                bar().children(
                    [
                        "By name", "By size", "By date", "By path", "By group", "Reverse",
                    ]
                    .map(|l| control(l, false)),
                ),
            )
        }
        if let Some(r) = state.rows.get(state.index) {
            let modified = r
                .info
                .and_then(|s| {
                    s.modified
                        .div_euclid(10_000_000)
                        .checked_sub(11_644_473_600)
                })
                .and_then(|seconds| chrono::DateTime::from_timestamp(seconds, 0))
                .map_or_else(String::new, |date| {
                    date.format(" • %Y-%m-%d %H:%M UTC").to_string()
                });
            root = root.child(
                div()
                    .id("tool-details")
                    .bg(t.panel)
                    .p_2()
                    .max_h(gpui::px(if compact { 44. } else { 72. }))
                    .overflow_y_scroll()
                    .child(format!(
                        "{}   {}{}   {}",
                        r.path.display(),
                        r.detail,
                        modified,
                        r.digest
                    )),
            )
        }
        let mut body = div().flex().flex_1().min_h_0();
        if !state.tree.is_empty() {
            body = body.child(
                uniform_list(
                    "directory-tree",
                    state.tree.len(),
                    cx.processor(move |s, range: std::ops::Range<usize>, _, cx| {
                        range
                            .filter_map(|i| {
                                let row = s.tools.all.get(*s.tools.tree.get(i)?)?;
                                let path = row.path.clone();
                                let selected = s.tools.folder.as_ref() == Some(&path)
                                    || s.tools
                                        .rows
                                        .get(s.tools.index)
                                        .is_some_and(|r| r.path == path);
                                Some(
                                    div()
                                        .id(("directory", i))
                                        .h_8()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .pl(gpui::px(6. + 12. * row.depth.min(12) as f32))
                                        .cursor_pointer()
                                        .when(selected, |d| d.bg(t.selection))
                                        .hover(|d| d.bg(t.hover))
                                        .child(format!(
                                            "› {}",
                                            path.file_name()
                                                .unwrap_or(path.as_os_str())
                                                .to_string_lossy()
                                        ))
                                        .on_click(cx.listener(move |s, _, w, cx| {
                                            s.tools.jump = Some(path.clone());
                                            s.tool("Navigate", w, cx)
                                        })),
                                )
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .w(gpui::relative(0.23))
                .h_full()
                .bg(t.panel),
            )
        }
        root.child(
            body.child(
                uniform_list(
                    "tools-results",
                    state.visible.as_ref().map_or(state.rows.len(), Vec::len),
                    cx.processor(move |s, range: std::ops::Range<usize>, _, cx| {
                        range
                            .filter_map(|i| {
                                let i = if let Some(view) = &s.tools.visible {
                                    *view.get(i)?
                                } else {
                                    i
                                };
                                let r = s.tools.rows.get(i)?;
                                Some(
                                    div()
                                        .id(i)
                                        .h_8()
                                        .px_2()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .hover(|d| d.bg(t.hover))
                                        .when(i == s.tools.index, |d| d.bg(t.selection))
                                        .on_click(cx.listener(move |s, _, _, cx| {
                                            s.tools.bulk = false;
                                            s.tools.confirm = None;
                                            s.tools.index = i;
                                            cx.notify()
                                        }))
                                        .child(format!(
                                            "{}   •   {}   •   {} B   •   {}   •   {}",
                                            r.path
                                                .file_name()
                                                .unwrap_or(r.path.as_os_str())
                                                .to_string_lossy(),
                                            format_args!(
                                                "{}{} • allocated {} B",
                                                if r.marked { "[Recycle] " } else { "" },
                                                r.detail,
                                                r.allocated.map_or("?".into(), |n| n.to_string())
                                            ),
                                            r.size,
                                            r.path.display(),
                                            r.digest
                                        )),
                                )
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .flex_1()
                .h_full(),
            ),
        )
        .into_any_element()
    }
}

fn weight(r: &Row, allocated: bool) -> u128 {
    (if allocated {
        r.allocated.unwrap_or_default()
    } else {
        r.size
    }) as u128
}
