use crate::i18n::tr;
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
    visible: Option<Arc<Vec<usize>>>,
    scope: Option<Arc<worker::Scope>>,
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
    view: worker::StorageView,
    map: anova_fs::tools::MapData,
    scroll: gpui::UniformListScrollHandle,
    current: bool,
    select_all: bool,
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
        self.status = tr("Cancelling tools before shutdown").into();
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
            view: Default::default(),
            map: Default::default(),
            scroll: gpui::UniformListScrollHandle::new(),
            allocated: false,
            current: false,
            select_all: false,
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
        let rescan = label == "Rescan";
        let label = if rescan {
            let Some(spec) = &t.scope else { return };
            spec.label
        } else {
            label
        };
        let scan = matches!(
            label,
            "Disk Usage" | "Calculate" | "Find Duplicates" | "Verify" | "Manifest"
        );
        match label {
            "Tools" => {
                t.active = true;
                t.focus.focus(w);
            }
            "Tasks" => {
                t.active = false;
                self.writes.center = true;
                self.files_focus.focus(w);
            }
            "Hide" => {
                t.active = false;
                self.files_focus.focus(w);
            }
            "Cancel scan" => {
                if t.running {
                    t.job.cancel.store(true, Ordering::Relaxed);
                    t.status = tr("Cancelling").into()
                }
            }
            "Batch Rename" => {
                t.active = false;
                self.command(label, w, cx);
            }
            "Copy path" | "Copy hash" | "Copy size" | "Copy line" => {
                if let Some(r) = t.rows.get(t.index) {
                    cx.write_to_clipboard(ClipboardItem::new_string(match label {
                        "Copy path" => {
                            let Some(path) = r.path.to_str() else {
                                t.status = tr("Path cannot be copied losslessly as text").into();
                                return;
                            };
                            path.to_owned()
                        }
                        "Copy size" if t.allocated && !t.all.is_empty() => {
                            r.allocated.map_or("Unknown".into(), |n| n.to_string())
                        }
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
                t.status = tr("Expand all before marking or reviewing files").into()
            }
            "Expand all" => {
                t.visible = None;
                t.index = 0;
                t.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
            }
            "Quick Look" => {
                let Some(row) = t
                    .rows
                    .get(index)
                    .filter(|r| r.info.is_some() && !r.directory())
                else {
                    t.status = tr("Select a file to preview").into();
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
                if let Some(worker) = &self.writes.worker {
                    job.recovery = worker.recovery.clone();
                } else if matches!(
                    label,
                    "Export" | "Replace output" | "Confirm marked" | "Confirm recycle"
                ) {
                    t.status = tr("Recovery worker unavailable. Restart before writing.").into();
                    return;
                }
                job.metrics = Arc::default();
                job.argument = t.field.read(cx).value().trim().to_string();
                if rescan && let Some(spec) = &t.scope {
                    spec.restore(&mut job);
                }
                let (tx, rx) = async_channel::bounded(1);
                job.progress = Some(tx);
                let old = t.rows.clone();
                let filter = t.visible.clone();
                let scope = t.scope.clone();
                let all = t.all.clone();
                let tree = t.tree.clone();
                let mut location = t.folder.clone();
                if label == "Navigate" {
                    location = t.jump.take()
                }
                let mut allocated = t.allocated;
                let disk = !all.is_empty();
                use worker::StorageView;
                let view = match label {
                    "Disk Usage" | "Parent" | "Navigate" | "Drill" => StorageView::Children,
                    "Files" | "Folders" | "Extensions" => StorageView::Summary(label),
                    "All sizes" => StorageView::All,
                    "Filter" if location.is_none() => StorageView::All,
                    _ => t.view,
                };
                if label == "Drill" {
                    let Some(row) = old.get(index).filter(|r| r.directory()) else {
                        return;
                    };
                    location = Some(row.path.clone())
                }
                if label == "Parent" {
                    location = location
                        .and_then(|p| p.parent().map(|x| x.to_owned()))
                        .filter(|p| tree.binary_search_by(|i| all[*i].path.cmp(p)).is_ok())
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
                            t.status =
                                ui_format!("Task queue unavailable: {e}", "任务队列不可用：{e}");
                            return;
                        }
                    }
                } else {
                    None
                };
                t.job.cancel.store(true, Ordering::Relaxed);
                job.cancel = Arc::default();
                let generation = job.cancel.clone();
                let metrics = job.metrics.clone();
                t.workers += 1;
                t.scanning = scan;
                let started = std::time::Instant::now();
                t.job.cancel = job.cancel.clone();
                t.partial.clear();
                t.running = true;
                t.select_all = false;
                let title = tr(label);
                t.status = ui_format!("{title} • Queued", "{title} • 已加入队列");
                cx.spawn(async move |shell, cx| {
                    let worker = cx.background_executor().spawn(async move {
                        let roots = if rescan {
                            scope.as_ref().map_or_else(Vec::new, |s| s.roots.clone())
                        } else if current {
                            vec![folder]
                        } else {
                            selection.iter_paths().map(|x| x.to_owned()).collect()
                        };
                        worker::Request {
                            view, label, job, old, index, scope, filter,
                            all, tree, location, allocated, overwrite,
                        }.run(roots, scan)
                    });
                    while let Ok((msg, batch)) = rx.recv().await {
                        if shell
                            .update(cx, |s, cx| {
                                if current_generation(&generation, &s.tools.job)
                                    && !generation.load(Ordering::Relaxed)
                                {
                                    if !batch.is_empty() {
                                        s.tools.partial = batch;
                                    }
                                    let seconds=started.elapsed().as_secs_f64();
                                    let bytes=metrics.hashed_bytes.load(Ordering::Relaxed).saturating_add(metrics.compared_bytes.load(Ordering::Relaxed));
                                    let speed=if bytes>0 {format!(" • {:.1} MiB/s",bytes as f64/1048576./seconds.max(0.001))}else{String::new()};
                                    let msg = tr(&msg);
                                    s.tools.status = ui_format!("{title} • {seconds:.1}s{speed} • {msg}", "{title} • {seconds:.1} 秒{speed} • {msg}");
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
                    let worker::Finished {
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
                    } = worker.await;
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
                                Err(_) if count>0 => TaskState::Partial,
                                Err(_) => TaskState::Failed,
                                Ok(_) if problems > 0 => TaskState::Partial,
                                Ok(_) => TaskState::Completed,
                            };
                            ops.finish_tool(
                                id,
                                label,
                                state,
                                if scan && generation.load(Ordering::Relaxed) {
                                    metrics.hashed.load(Ordering::Relaxed) as usize
                                } else if count > 0 {
                                    count
                                } else {
                                    result
                                        .as_ref()
                                        .ok()
                                        .and_then(|v| v.as_ref())
                                        .map_or(0, Vec::len)
                                },
                                started.elapsed(),
                                &metrics,
                            )
                        }
                        let t = &mut s.tools;
                        t.workers = t.workers.saturating_sub(1);
                        if !current_generation(&generation, &t.job) {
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
                                if scan {
                                    let previous=std::mem::replace(&mut t.scope,scope);
                                    cx.background_executor().spawn(async move {drop(previous)}).detach();
                                }
                                let usage = label == "Disk Usage" || (disk && !scan);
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
                                t.view=view;
                                t.map = map;
                                let unit = if rows.len() == 1 { "row" } else { "rows" };
                                let outcome = if generation.load(Ordering::Relaxed) {
                                    tr("Cancelled • ")
                                } else {
                                    ""
                                };
                                let msg = ui_format!("{outcome}{title} • {} {unit} • {problems} errors or skips", "{outcome}{title} • {} 行 • {problems} 项出错或跳过",
                                    rows.len()
                                );
                                let msg=if usage && t.view==StorageView::Children {
                                    let measure=if allocated{tr("allocated")}else{tr("logical")};
                                    let capacity = t.all.first().filter(|r| r.path.parent().is_none()).map(view::detail).unwrap_or_default();
                                    ui_format!("{msg} • {} known {measure} B • {} unknown  {capacity}", "{msg} • 已知{measure} {} B • {} 项未知  {capacity}",t.map.total,t.map.unknown)
                                }else{msg};
                                let old = std::mem::replace(&mut t.rows, Arc::new(rows));
                                cx.background_executor()
                                    .spawn(async move { drop(old) })
                                    .detach();
                                t.index = if label == "Toggle" { index } else { 0 };
                                t.scroll.scroll_to_item(t.index,gpui::ScrollStrategy::Center);
                                msg
                            }
                            Ok(None) if visible.is_some() => {
                                t.visible = visible.map(Arc::new);
                                let view = t.visible.as_ref().map_or(&[][..],|v|v.as_slice());
                                t.index = view.first().copied().unwrap_or(t.rows.len());
                                t.scroll.scroll_to_item(0,gpui::ScrollStrategy::Top);
                                ui_format!("{} visible • Expand all restores every row", "显示 {} 项 • 点击“展开全部”恢复所有行", view.len())
                            }
                            Ok(None) if label=="Recycle one" && index==t.index=>{
                                t.confirm=Some(index);
                                ui_format!("Recycle {}? Verified an independent copy.", "确定将 {} 移至回收站吗？已验证存在独立副本。", t.rows[index].path.display())
                            }
                            Ok(None) if label == "Review marked" => {
                                t.bulk = true;
                                ui_format!(
                                    "Recycle {count} marked files? ~{} B after emptying the Recycle Bin. Review marked paths.", "确定将标记的 {count} 个文件移至回收站吗？清空回收站后预计可释放 {} B。请核对标记的路径。",estimate.map_or("?".into(),|x|x.to_string())
                                )
                            }
                            Ok(None) if prompt.is_some() => {
                                t.overwrite = prompt;
                                ui_format!("Replace {}? Existing data will be lost.", "确定要替换 {} 吗？现有数据将丢失。",
                                    t.overwrite.as_ref().map_or("", |v| v.0.as_str())
                                )
                            }
                            Ok(None) => ui_format!("{title} complete", "{title}已完成"),
                            Err(e) if scan || (matches!(label,"Confirm marked"|"Confirm recycle") && count>0) => {
                                let rows=std::mem::take(&mut t.rows);
                                let all=std::mem::take(&mut t.all);
                                t.tree=Default::default();
                                t.folder=None;
                                t.visible=None;
                                t.index=0;
                                let previous=std::mem::replace(&mut t.scope,scope);
                                cx.background_executor().spawn(async move {drop((rows,all,previous))}).detach();
                                let reason = e.to_string();
                                let e = tr(&reason);
                                if count > 0 {
                                    ui_format!("{count} recycled • {e} • Rescan to refresh", "已回收 {count} 项 • {e} • 请重新扫描以刷新")
                                } else {
                                    e.to_owned()
                                }
                            }
                            Err(e) => tr(&e.to_string()).to_owned(),
                        };
                        cx.notify()
                    });
                })
                .detach();
            }
        }
    }
}
mod keys;
mod map;
mod view;
mod worker;

fn current_generation(token: &Arc<std::sync::atomic::AtomicBool>, active: &Job) -> bool {
    Arc::ptr_eq(token, &active.cancel)
}

#[test]
fn superseded_work_cannot_publish_even_if_it_finished_successfully() {
    let old = Job::default();
    let replacement = Job::default();
    assert!(!current_generation(&old.cancel, &replacement));
    assert!(current_generation(&replacement.cancel, &replacement));
}
