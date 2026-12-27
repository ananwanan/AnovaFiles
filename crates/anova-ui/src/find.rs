use crate::i18n::tr;
use crate::{Pane, Shell, Tokens, chrome::button};
use anova_core::{LoadState, Location, Navigation, PaneId, search::*};
use anova_fs::search::{Lane, Update};
use gpui::{Context, Entity, Window, div, prelude::*};
use gpui_component::{
    Sizable,
    input::{Input, InputEvent, InputState},
};
use std::{path::PathBuf, time::SystemTime};

#[cfg(windows)]
mod manager;
pub struct Form {
    #[cfg(windows)]
    index: manager::Manager,
    strategy: Strategy,
    pub(super) fields: [Entity<InputState>; 7],
    pub owner: Option<PaneId>,
    lane: Result<Lane, String>,
    recursive: bool,
    case: bool,
    glob: bool,
    kind: Option<bool>,
    notice: String,
    _enter: [gpui::Subscription; 7],
}
pub struct Results {
    pub root: PathBuf,
    id: SearchId,
    description: String,
    progress: SearchProgress,
    status: String,
    #[cfg(windows)]
    indexed: bool,
    running: bool,
    hits: Vec<SearchHit>,
}
impl Form {
    pub fn new(w: &mut Window, cx: &mut Context<Shell>) -> Self {
        let fields = [
            "Filename",
            "Root or drive (blank = here)",
            "Extension",
            "Min bytes",
            "Max bytes",
            "From YYYY-MM-DD",
            "To YYYY-MM-DD",
        ]
        .map(|h| cx.new(|cx| InputState::new(w, cx).placeholder(tr(h))));
        let enter = std::array::from_fn(|index| {
            cx.subscribe_in(&fields[index], w, move |s, _, e, w, cx| {
                if matches!(e, InputEvent::PressEnter { .. }) {
                    let pane = s.id;
                    cx.on_next_frame(w, move |s, w, cx| {
                        if s.id == pane
                            && s.find.owner == Some(pane)
                            && s.find.fields[index].read(cx).focus_handle(cx).is_focused(w)
                        {
                            s.find_action("Search", w, cx)
                        }
                    });
                }
            })
        });
        #[cfg(windows)]
        let (index, lane) = manager::Manager::start(w, cx);
        #[cfg(not(windows))]
        let lane = Lane::spawn(anova_fs::recursive::Recursive);
        let lane = lane
            .map(|(lane, events)| {
                cx.spawn_in(w, async move |shell, cx| {
                    while let Ok(update) = events.recv().await {
                        if cx
                            .update(|_, cx| shell.update(cx, |s, cx| s.receive_search(update, cx)))
                            .is_err()
                        {
                            break;
                        }
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(1))
                            .await;
                    }
                })
                .detach();
                lane
            })
            .map_err(|e| e.to_string());
        Self {
            #[cfg(windows)]
            index,
            strategy: Strategy::Automatic,
            fields,
            owner: None,
            lane,
            recursive: true,
            case: false,
            glob: false,
            kind: None,
            notice: String::new(),
            _enter: enter,
        }
    }
    fn query(
        &self,
        here: Option<&Location>,
        hidden: bool,
        cx: &Context<Shell>,
    ) -> Result<SearchQuery, String> {
        let [pattern, path, ext, min, max, from, to] = self
            .fields
            .each_ref()
            .map(|f| f.read(cx).value().to_string());
        let root = if path.is_empty() {
            here.ok_or(tr("Choose a folder"))?.0.clone()
        } else {
            PathBuf::from(path)
        };
        let number = |v: String| {
            (!v.is_empty())
                .then(|| v.parse::<u64>().map_err(|_| tr("Invalid byte count")))
                .transpose()
        };
        let date = |v: String, end: bool| -> Result<Option<SystemTime>, String> {
            if v.is_empty() {
                return Ok(None);
            }
            let day = chrono::NaiveDate::parse_from_str(&v, "%Y-%m-%d")
                .map_err(|_| tr("Invalid UTC date"))?;
            if !(chrono::Datelike::year(&day) >= 1601 && chrono::Datelike::year(&day) <= 9999) {
                return Err(tr("Date outside 1601–9999").into());
            }
            let stamp = if end {
                day.and_hms_nano_opt(23, 59, 59, 999999999)
            } else {
                day.and_hms_opt(0, 0, 0)
            };
            Ok(Some(stamp.ok_or(tr("Invalid date"))?.and_utc().into()))
        };
        Ok(SearchQuery {
            scope: if self.recursive {
                SearchScope::Tree(root)
            } else {
                SearchScope::Directory(root)
            },
            pattern,
            options: SearchOptions {
                strategy: self.strategy,
                case_sensitive: self.case,
                wildcard: self.glob,
                hidden,
                directories: self.kind,
                extension: (!ext.is_empty()).then_some(ext),
                min_size: number(min)?,
                max_size: number(max)?,
                after: date(from, false)?,
                before: date(to, true)?,
            },
        })
    }
}
impl Pane {
    fn finish_search(
        &mut self,
        status: String,
        lane: &mut Option<anova_fs::Worker>,
        cx: &mut Context<Shell>,
    ) {
        if let Some(r) = &mut self.results {
            r.running = false;
            r.status = status;
            self.source = Some(std::mem::take(&mut r.hits).into());
            self.enumerating = false;
            self.load = LoadState::Ready;
            self.project(lane, cx)
        }
    }
}
impl Shell {
    pub fn focus_find(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.modal() || self.tab_menu.is_some() {
            return;
        }
        self.find.owner = Some(self.id);
        self.find.fields[0].update(cx, |i, cx| i.focus(w, cx));
        cx.notify()
    }
    fn receive_search(&mut self, (id, event): Update, cx: &mut Context<Self>) {
        if !self.find.lane.as_ref().is_ok_and(|l| l.accepts(id)) {
            return;
        }
        let panes = &mut self.workspace.tabs[self.workspace.active].panes;
        let Some(side) = panes
            .iter()
            .position(|p| p.results.as_ref().is_some_and(|r| r.id == id && r.running))
        else {
            return;
        };
        let p = &mut panes[side];
        let Some(r) = &mut p.results else { return };
        match event {
            SearchEvent::Batch(batch, progress) => {
                r.progress = progress;
                for hit in batch {
                    if p.options.includes(&hit) {
                        p.view.push(hit.clone())
                    }
                    r.hits.push(hit)
                }
            }
            SearchEvent::Finished(summary) => {
                let status = match summary {
                    Err(e) => ui_format!("Failed · {}", "失败 · {}", crate::i18n::file_error(&e)),
                    Ok(v) => {
                        r.progress = v.progress;
                        let mut label = if v.truncated {
                            tr("Truncated")
                        } else if v.first_error.is_some() {
                            tr("Partial")
                        } else if v.progress.matched == 0 {
                            tr("No matches")
                        } else {
                            tr("Complete")
                        }
                        .to_string();
                        #[cfg(windows)]
                        {
                            r.indexed = v.source.starts_with("SQLite");
                        }
                        if !v.source.is_empty() {
                            label.push_str(" · ");
                            label.push_str(&crate::i18n::search_source(&v.source));
                        }
                        if let Some(e) = v.first_error {
                            let e = crate::i18n::file_error(&e);
                            label.push_str(&ui_format!(
                                " · Errors: {} · {e}",
                                " · {} 个错误 · {e}",
                                v.progress.errors
                            ))
                        }
                        label
                    }
                };
                p.finish_search(status, &mut self.lanes[side], cx)
            }
        }
        cx.notify()
    }
    pub fn check_search(&mut self) {
        if !self
            .workspace
            .current()
            .panes
            .iter()
            .any(|p| p.results.as_ref().is_some_and(|r| r.running))
            && let Ok(lane) = &mut self.find.lane
        {
            lane.cancel()
        }
    }
    fn start_search(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let query = self
            .find
            .query(self.history.current(), self.options.show_hidden, cx)?;
        query.validate().map_err(tr)?;
        let root = match &query.scope {
            SearchScope::Tree(p) | SearchScope::Directory(p) => p,
        };
        let root = root.clone();
        let description = ui_format!(
            "{} in {}",
            "{} · 搜索位置：{}",
            if query.pattern.is_empty() {
                tr("All names")
            } else {
                &query.pattern
            },
            root.display()
        );
        let id = self
            .find
            .lane
            .as_mut()
            .map_err(|e| e.clone())?
            .submit(query)
            .map_err(|e| e.to_string())?;
        let side = self.workspace.current().side;
        for (i, p) in self.workspace.tabs[self.workspace.active]
            .panes
            .iter_mut()
            .enumerate()
        {
            if i != side && p.results.as_ref().is_some_and(|r| r.running) {
                p.finish_search(tr("Cancelled").into(), &mut self.lanes[i], cx)
            }
        }
        if let Some(l) = &mut self.lanes[side] {
            l.cancel()
        }
        self.suspend_results(cx);
        self.results = Some(Results {
            root,
            description,
            id,
            progress: Default::default(),
            status: tr("Running").into(),
            #[cfg(windows)]
            indexed: false,
            running: true,
            hits: vec![],
        });
        self.pending = None;
        self.enumerating = true;
        self.load = LoadState::Loading;
        self.listing_notice = None;
        self.options.grid = false;
        Ok(())
    }
    fn suspend_results(&mut self, cx: &mut Context<Self>) {
        let p = self.workspace.focused_mut();
        p.suspend(cx);
        p.restore_row = None;
        p.select = None;
        p.scroll = Default::default();
    }
    fn find_action(&mut self, label: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.modal() || self.tab_menu.is_some() {
            return;
        }
        self.find.notice.clear();
        match label {
            "Search" => {
                if let Err(e) = self.start_search(cx) {
                    self.find.notice = e
                }
            }
            "Stop" => {
                let side = self.workspace.current().side;
                if self.results.as_ref().is_some_and(|r| r.running) {
                    if let Ok(l) = &mut self.find.lane {
                        l.cancel()
                    }
                    self.workspace.focused_mut().finish_search(
                        tr("Cancelled").into(),
                        &mut self.lanes[side],
                        cx,
                    )
                }
            }
            "Close" => {
                self.find.owner = None;
                if self.results.is_some() {
                    self.navigate(Navigation::Refresh, cx)
                }
            }
            "Locate" => {
                if self.results.is_some()
                    && let Some(hit) = self.selection.single()
                    && let Some(parent) = hit.id.0.parent()
                {
                    let parent = Location(parent.to_owned());
                    let path = hit.id.0.clone();
                    self.find.owner = None;
                    self.navigate(Navigation::Open(parent), cx);
                    self.select = Some(path);
                } else {
                    self.find.notice = tr("Select one result").into()
                }
            }
            "Copy paths" => self.submit(
                "Copy paths",
                anova_core::FileOperation::CopyPaths(self.selection.snapshot()),
                cx,
            ),
            "Tree" | "Folder only" => self.find.recursive = !self.find.recursive,
            "Auto" | "SQLite" | "Recursive" | "Everything" => {
                self.find.strategy = match self.find.strategy {
                    Strategy::Automatic => Strategy::Index,
                    Strategy::Index => Strategy::Recursive,
                    Strategy::Recursive => Strategy::Everything,
                    Strategy::Everything => Strategy::Automatic,
                }
            }
            #[cfg(windows)]
            "Index" => {
                self.find.index.open = !self.find.index.open;
                self.find.index.confirm = None;
            }
            "Case" => self.find.case = !self.find.case,
            "Glob" => self.find.glob = !self.find.glob,
            "All" | "Files" | "Folders" => {
                self.find.kind = match self.find.kind {
                    None => Some(false),
                    Some(false) => Some(true),
                    _ => None,
                }
            }
            _ => {}
        }
        self.files_focus.focus(w);
        cx.notify()
    }
    pub fn find_bar(&self, t: Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let f = &self.find;
        let btn = |label: &'static str, on: bool| {
            button(label, label, t)
                .when(on, |b| b.bg(t.selection))
                .on_click(cx.listener(move |s, _, w, cx| s.find_action(label, w, cx)))
        };
        let row = || div().flex().items_center().gap_1().px_2();
        let field = |i: usize| {
            div()
                .flex_1()
                .min_w_0()
                .child(Input::new(&f.fields[i]).small())
        };
        let status = self
            .results
            .as_ref()
            .map(|r| {
                ui_format!(
                    "{} scanned · {} matched · {} · {}",
                    "已扫描 {} 项 · 匹配 {} 项 · {} · {}",
                    r.progress.scanned,
                    r.progress.matched,
                    r.status,
                    r.description
                )
            })
            .unwrap_or_else(|| tr("Enter to search · Glob uses * and ? · Dates in UTC").into());
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap_1()
            .py_1()
            .bg(t.surface)
            .child(
                row()
                    .child(field(0))
                    .child(field(1))
                    .child(btn(if f.recursive { "Tree" } else { "Folder only" }, false))
                    .child(btn("Case", f.case))
                    .child(btn("Glob", f.glob))
                    .child(btn(
                        match f.kind {
                            None => "All",
                            Some(true) => "Folders",
                            _ => "Files",
                        },
                        false,
                    ))
                    .child(btn("Search", true))
                    .child(btn("Stop", false))
                    .child(btn("Close", false)),
            )
            .child(row().children((2..7).map(field)))
            .child(
                row()
                    .child(div().flex_1().truncate().text_color(t.muted).child(
                        if f.notice.is_empty() {
                            status
                        } else {
                            f.notice.clone()
                        },
                    ))
                    .child(btn(
                        match f.strategy {
                            Strategy::Automatic => "Auto",
                            Strategy::Index => "SQLite",
                            Strategy::Recursive => "Recursive",
                            Strategy::Everything => "Everything",
                        },
                        f.strategy != Strategy::Automatic,
                    ))
                    .map(|d| {
                        #[cfg(windows)]
                        let d = d.child(btn("Index", f.index.open));
                        d
                    })
                    .child(btn("Locate", false))
                    .child(btn("Copy paths", false)),
            )
            .map(|d| {
                #[cfg(windows)]
                let d = d.when(f.index.open, |d| d.child(self.index_panel(t, cx)));
                d
            })
    }
}
use gpui::Focusable;
