use super::*;
use crate::i18n::tr;
use anova_core::{TaskId, TaskState};
use anova_fs::index::{self, Action, Event, Service, Snapshot};
use gpui::px;
use std::io;

#[derive(Default)]
pub(super) struct Manager {
    pub open: bool,
    pub confirm: Option<(&'static str, i64)>,
    service: Option<Service>,
    snapshot: Snapshot,
    task: Option<TaskId>,
    active: Option<PathBuf>,
    scan: Option<std::sync::Arc<index::Scan>>,
    files: u64,
    dirs: u64,
    paused: bool,
}
type SearchLane = io::Result<(Lane, async_channel::Receiver<Update>)>;
impl Manager {
    pub fn start(w: &mut Window, cx: &mut Context<Shell>) -> (Self, SearchLane) {
        let mut manager = Manager::default();
        let spawn = index::location()
            .ok_or_else(|| io::Error::other(tr("No local data directory")))
            .and_then(Service::spawn);
        let lane = match spawn {
            Ok((service, provider, events)) => {
                manager.service = Some(service);
                cx.spawn_in(w, async move |shell, cx| {
                    while let Ok(event) = events.recv().await {
                        if cx
                            .update(|_, cx| shell.update(cx, |s, cx| s.index_event(event, cx)))
                            .is_err()
                        {
                            break;
                        }
                    }
                })
                .detach();
                Lane::spawn(provider)
            }
            Err(e) => {
                manager.snapshot.message = e.to_string();
                Lane::spawn(anova_fs::recursive::Recursive)
            }
        };
        (manager, lane)
    }
    fn progress(&self) -> String {
        ui_format!(
            "{} · {} files · {} folders",
            "{} · {} 个文件 · {} 个文件夹",
            if self.paused {
                tr("Paused")
            } else {
                tr("Indexing")
            },
            self.files,
            self.dirs
        )
    }
}
impl Shell {
    fn index_event(&mut self, event: Event, cx: &mut Context<Self>) {
        let m = &mut self.find.index;
        match event {
            Event::State(snapshot) => {
                m.snapshot = snapshot;
                for pane in &mut self.workspace.tabs[self.workspace.active].panes {
                    if let Some(r) = &mut pane.results
                        && std::mem::take(&mut r.indexed)
                    {
                        r.status = ui_format!(
                            "Stale · rerun search · {}",
                            "结果可能已过期，请重新搜索 · {}",
                            r.status
                        )
                    }
                }
            }
            Event::Started(path, scan) => {
                m.scan = Some(scan);
                m.active = Some(path);
                m.paused = false;
                m.files = 0;
                m.dirs = 0;
                if let Some(worker) = &mut self.writes.worker {
                    match worker.begin_tool("Index") {
                        Ok(id) => m.task = Some(id),
                        Err(e) => {
                            m.snapshot.message = ui_format!(
                                "Task history unavailable · {e}",
                                "任务历史记录不可用 · {e}"
                            )
                        }
                    }
                }
            }
            Event::Progress(files, dirs) => {
                m.files = files;
                m.dirs = dirs;
            }
            Event::Finished {
                files,
                dirs,
                elapsed,
                error,
                cancelled,
            } => {
                let state = if cancelled {
                    TaskState::Cancelled
                } else if error.is_some() {
                    TaskState::Failed
                } else {
                    TaskState::Completed
                };
                if let Some(id) = m.task.take()
                    && let Some(worker) = &self.writes.worker
                {
                    worker.finish_tool(
                        id,
                        "Index",
                        state,
                        (files + dirs) as usize,
                        elapsed,
                        &Default::default(),
                    )
                }
                m.active = None;
                m.scan = None;
                m.paused = false;
            }
        }
        cx.notify();
    }
    pub(crate) fn cancel_index_on_close(&self) -> bool {
        let m = &self.find.index;
        if let Some(scan) = &m.scan {
            scan.cancel();
            return true;
        }
        false
    }
    fn index_action(&mut self, command: &'static str, id: i64, cx: &mut Context<Self>) {
        if self.modal() {
            return;
        }
        let root = self.find.fields[1].read(cx).value();
        let path = if root.is_empty() {
            self.history.current().map(|l| l.0.clone())
        } else {
            Some(PathBuf::from(root.as_ref() as &str))
        };
        let m = &mut self.find.index;
        let Some(service) = &m.service else { return };
        cx.notify();
        let previous = m.confirm.take();
        let command = if command == "Confirm" {
            let Some((operation, target)) = previous else {
                return;
            };
            if target != id {
                return;
            }
            operation
        } else if matches!(command, "Rebuild" | "Remove" | "Clear index") {
            m.confirm = Some((command, id));
            return;
        } else {
            command
        };
        let action = match command {
            "Add folder" => match path {
                Some(p) => Action::Add(p),
                None => {
                    m.snapshot.message = tr("Choose a folder or enter an absolute root").into();
                    return;
                }
            },
            "Enable" | "Disable" => Action::Enable(id, command == "Enable"),
            "Remove" => Action::Remove(id),
            "Rebuild" | "Refresh index" => Action::Refresh(id, Default::default()),
            "Clear index" => Action::Clear,
            "Pause index" | "Resume index" => {
                m.paused = !m.paused;
                if let Some(scan) = &m.scan {
                    scan.pause(m.paused);
                }
                return;
            }
            "Cancel index" => {
                if let Some(scan) = &m.scan {
                    scan.cancel();
                }
                return;
            }
            _ => return,
        };
        m.snapshot.message = match service.submit(action) {
            Ok(()) => tr("Pending…").into(),
            Err(e) => e.to_string(),
        }
    }
    fn index_control(
        &self,
        label: &'static str,
        id: i64,
        t: Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        button(label, label, t)
            .on_click(cx.listener(move |s, _, _, cx| s.index_action(label, id, cx)))
    }
    pub(crate) fn index_task(
        &self,
        t: Tokens,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let m = &self.find.index;
        let path = m.active.as_ref()?;
        Some(
            div()
                .id("index-task")
                .flex()
                .items_center()
                .gap_1()
                .child(div().flex_1().truncate().child(format!(
                    "{} · {}",
                    m.progress(),
                    path.display()
                )))
                .child(self.index_control(
                    if m.paused {
                        "Resume index"
                    } else {
                        "Pause index"
                    },
                    0,
                    t,
                    cx,
                ))
                .child(self.index_control("Cancel index", 0, t, cx)),
        )
    }
    pub(super) fn index_panel(
        &self,
        t: Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let m = &self.find.index;
        let snap = &m.snapshot;
        let row = || div().flex().items_center().gap_1();
        let mut panel = div()
            .id("index-manager")
            .bg(t.panel)
            .px_2()
            .py_1()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                row()
                    .child(div().flex_1().truncate().child(
                        tr("Saves paths, names and metadata locally. Add the Root field or current folder."),
                    ))
                    .child(self.index_control("Add folder", 0, t, cx))
                    .child(self.index_control("Clear index", 0, t, cx)),
            )
            .child(div().truncate().text_color(t.muted).child(ui_format!("Indexed roots · {}   |   {:.2} MiB   |   {}", "索引根目录 · {} 个   |   {:.2} MiB   |   {}",
                snap.roots.len(),
                snap.bytes as f64 / 1048576.,
                snap.path.display()
            )))
            .children(self.index_task(t, cx));
        if !snap.message.is_empty() {
            panel = panel.child(
                div()
                    .truncate()
                    .text_color(t.error)
                    .child(tr(&snap.message).to_owned()),
            )
        }
        if let Some((action, id)) = m.confirm {
            let action = tr(action);
            let target = snap
                .roots
                .iter()
                .find(|r| r.id == id)
                .map(|r| r.path.display().to_string())
                .unwrap_or_else(|| tr("all folders").into());
            panel = panel.child(
                row()
                    .child(div().flex_1().truncate().child(ui_format!(
                        "{action} · {target}? Files on disk stay unchanged.",
                        "确定要{action}（{target}）吗？磁盘上的文件将保持不变。"
                    )))
                    .child(self.index_control("Confirm", id, t, cx))
                    .child(self.index_control("Dismiss", id, t, cx)),
            );
        }
        let mut list = div().id("index-roots").max_h(px(148.)).overflow_y_scroll();
        for r in &snap.roots {
            let synced = r
                .synced
                .and_then(|x| chrono::DateTime::from_timestamp(x, 0))
                .map(|dt| {
                    dt.with_timezone(&chrono::Local)
                        .format("%Y-%m-%d %H:%M:%S")
                        .to_string()
                })
                .unwrap_or_else(|| tr("never").into());
            let mut controls = row().child(
                div()
                    .flex_1()
                    .truncate()
                    .child(r.path.display().to_string()),
            );
            if r.enabled {
                controls = controls
                    .child(self.index_control("Refresh index", r.id, t, cx))
                    .child(self.index_control("Rebuild", r.id, t, cx));
            }
            controls = controls
                .child(self.index_control(
                    if r.enabled { "Disable" } else { "Enable" },
                    r.id,
                    t,
                    cx,
                ))
                .child(self.index_control("Remove", r.id, t, cx));
            list = list.child(
                div()
                    .id(("root", r.id as u64))
                    .child(controls)
                    .child(div().truncate().text_color(t.muted).child(ui_format!(
                        "{} · {} files · {} folders · Last sync {synced}",
                        "{} · {} 个文件 · {} 个文件夹 · 上次同步 {synced}",
                        tr(&r.state),
                        r.files,
                        r.dirs
                    )))
                    .when(!r.diagnostic.is_empty(), |d| {
                        d.child(
                            div()
                                .truncate()
                                .text_color(t.error)
                                .child(tr(&r.diagnostic).to_owned()),
                        )
                    }),
            );
        }
        panel.child(list)
    }
}
