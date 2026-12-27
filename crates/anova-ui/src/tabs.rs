use crate::i18n::tr;
use crate::{Pane, Shell, Tokens, chrome::button};
use anova_core::*;
use gpui::{Context, MouseButton, Window, div, prelude::*, px};

impl Pane {
    pub fn saved(&self) -> SavedPane {
        SavedPane {
            history: self.history.clone(),
            options: self.options.clone(),
        }
    }
    pub fn suspend(&mut self, cx: &mut Context<Shell>) {
        self.results = None;
        self.generation.advance();
        self.artwork = Default::default();
        if self.source.is_some() {
            let first = -f32::from(self.scroll.0.borrow().base_handle.offset().y)
                / f32::from(self.row_height());
            // A partially clipped first row must not push the ZIP off the bottom on return.
            self.restore_row = Some(if self.zip.active { first.ceil() } else { first } as usize);
        }
        let retired = evict(&mut self.view, &mut self.source, &mut self.selection);
        cx.background_executor()
            .spawn(async move { drop(retired) })
            .detach();
        self.enumerating = false;
        self.projecting = false;
        self.refresh = false;
    }
}
impl Shell {
    pub fn saved_tab(t: &Tab<Pane>) -> SavedTab {
        SavedTab {
            panes: t.panes.iter().map(Pane::saved).collect(),
            side: t.side,
            ratio: t.ratio,
        }
    }
    pub fn make_pane(&mut self, s: SavedPane, w: &mut Window, cx: &mut Context<Self>) -> Pane {
        let mut p = Self::pane(
            PaneId(self.workspace.allocate()),
            LoadState::Idle,
            self.editors.pop(),
            w,
            cx,
        );
        p.history = s.history;
        p.options = s.options;
        p.search
            .update(cx, |i, cx| i.set_value(p.options.query.clone(), w, cx));
        if let Some(loc) = p.history.current() {
            p.address.update(cx, |i, cx| {
                i.set_value(loc.0.to_string_lossy().into_owned(), w, cx)
            });
        }
        p
    }
    pub fn append(&mut self, s: SavedTab, w: &mut Window, cx: &mut Context<Self>) {
        let panes = s
            .panes
            .into_iter()
            .map(|p| self.make_pane(p, w, cx))
            .collect();
        let id = TabId(self.workspace.allocate());
        self.workspace.tabs.push(Tab {
            id,
            panes,
            ratio: s.ratio,
            side: s.side,
        });
    }
    fn suspend(&mut self, cx: &mut Context<Self>) {
        for lane in self.lanes.iter_mut().flatten() {
            lane.cancel()
        }
        for p in &mut self.workspace.tabs[self.workspace.active].panes {
            p.suspend(cx)
        }
    }
    pub fn resume(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let home = self
            .bookmarks
            .iter()
            .find(|b| b.label == "Home")
            .or_else(|| self.bookmarks.first());
        let tab = &mut self.workspace.tabs[self.workspace.active];
        for (side, p) in tab.panes.iter_mut().enumerate() {
            p.refresh = false;
            let nav = p
                .pending
                .take()
                .or_else(|| p.history.current().map(|_| Navigation::Refresh))
                .or_else(|| home.map(|b| Navigation::Open(b.location.clone())));
            if let Some(nav) = nav {
                p.navigate(nav, &mut self.lanes[side], cx)
            }
        }
        if !self.conflict() {
            self.last_focus.focus(w);
        }
        cx.notify()
    }
    fn activate(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.tab_menu = None;
        if i >= self.workspace.tabs.len() {
            return;
        }
        if i != self.workspace.active {
            self.suspend(cx);
            self.workspace.active = i;
            self.resume(w, cx)
        } else {
            if !self.conflict() {
                self.last_focus.focus(w);
            }
            cx.notify()
        }
    }
    fn close_tab(&mut self, id: TabId, w: &mut Window, cx: &mut Context<Self>) {
        self.tab_menu = None;
        if self.workspace.tabs.len() == 1 {
            if self.workspace.current().id == id && self.prepare_close(cx) {
                w.remove_window();
            }
            return;
        }
        let active = self.workspace.current().id == id;
        if active {
            self.suspend(cx)
        }
        if let Some(t) = self.workspace.close(id) {
            self.closed.push_front(Self::saved_tab(&t));
            self.closed.truncate(10);
            self.editors.extend(t.panes.into_iter().map(|mut p| {
                p.zip.retire(cx);
                [p.address, p.search]
            }));
        }
        if active {
            self.resume(w, cx)
        }
        cx.notify()
    }
    pub fn tab_action(&mut self, action: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.modal() && !self.conflict() {
            return;
        }
        let n = self.workspace.tabs.len();
        let i = self.workspace.active;
        let id = self
            .tab_menu
            .take()
            .filter(|_| matches!(action, "Close" | "Left" | "Right" | "Duplicate"))
            .unwrap_or(self.workspace.current().id);
        match action {
            "AddTab" | "Duplicate" | "ReopenTab" => {
                if n >= 100 {
                    self.listing_notice = Some(tr("100 tab limit reached").into());
                    cx.notify();
                    return;
                }
                let s = match action {
                    "Duplicate" => Self::saved_tab(
                        &self.workspace.tabs[self.workspace.position(id).unwrap_or(i)],
                    ),
                    "ReopenTab" => {
                        let Some(s) = self.closed.pop_front() else {
                            cx.notify();
                            return;
                        };
                        s
                    }
                    _ => {
                        let mut p = SavedPane::default();
                        if let Some(loc) = self.history.current() {
                            p.history.commit(Navigation::Open(loc.clone()))
                        }
                        SavedTab {
                            panes: vec![p],
                            side: 0,
                            ratio: 0.5,
                        }
                    }
                };
                self.append(s, w, cx);
                self.activate(n, w, cx)
            }
            "Close" | "CloseTab" => self.close_tab(id, w, cx),
            "NextTab" => self.activate((i + 1) % n, w, cx),
            "PrevTab" => self.activate((i + n - 1) % n, w, cx),
            "Left" | "Right" => {
                self.workspace
                    .reorder(id, if action == "Left" { -1 } else { 1 });
                cx.notify()
            }
            "Dismiss" => cx.notify(),
            "Tab9" => self.activate(n - 1, w, cx),
            _ => {
                if let Some(index) = action
                    .strip_prefix("Tab")
                    .and_then(|v| v.parse::<usize>().ok())
                {
                    self.activate(index.saturating_sub(1), w, cx)
                }
            }
        }
    }
    pub fn tab_bar(
        &self,
        t: Tokens,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let bar = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .px(Tokens::GUTTER)
            .h(px(44.))
            .flex_shrink_0()
            .bg(t.panel)
            .border_b_1()
            .border_color(t.border);
        if self.tab_menu.is_some() {
            return bar.children(
                [
                    "Duplicate",
                    "Left",
                    "Right",
                    "Close",
                    "ReopenTab",
                    "Dismiss",
                ]
                .map(|a| {
                    button(a, if a == "ReopenTab" { "Reopen" } else { a }, t)
                        .on_click(cx.listener(move |s, _, w, cx| s.tab_action(a, w, cx)))
                }),
            );
        }
        let n = self.workspace.tabs.len();
        let i = self.workspace.active;
        let count = ((f32::from(w.viewport_size().width) - 420.) / 145.).max(1.) as usize;
        let start = i.saturating_sub(count / 2).min(n.saturating_sub(count));
        bar.children(
            self.workspace
                .tabs
                .iter()
                .skip(start)
                .take(count)
                .map(|tab| {
                    let id = tab.id;
                    let target = tab.panes[tab.side].id;
                    let name = if tab.panes[tab.side].zip.active {
                        tab.panes[tab.side].zip.title()
                    } else {
                        tab.panes[tab.side]
                            .history
                            .current()
                            .map(|l| {
                                l.0.file_name()
                                    .unwrap_or(l.0.as_os_str())
                                    .to_string_lossy()
                                    .into_owned()
                            })
                            .unwrap_or_else(|| tr("Local Files").into())
                    };
                    div()
                        .id(("tab", id.0 as usize))
                        .on_drop(cx.listener(move |s, drag: &crate::commands::Drag, w, cx| {
                            s.transfer_drop(target, drag, w, cx)
                        }))
                        .relative()
                        .child(self.drop_zone(target))
                        .flex()
                        .items_center()
                        .w(px(140.))
                        .rounded(Tokens::RADIUS)
                        .when(id == self.workspace.current().id, |d| d.bg(t.selection))
                        .on_mouse_down(
                            MouseButton::Middle,
                            cx.listener(move |s, _, w, cx| s.close_tab(id, w, cx)),
                        )
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |s, _, _, cx| {
                                if !s.zip.active {
                                    s.tab_menu = Some(id);
                                }
                                cx.notify()
                            }),
                        )
                        .child(
                            div()
                                .id("activate")
                                .pl(px(8.))
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .cursor_pointer()
                                .child(name)
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    if let Some(j) = s.workspace.position(id) {
                                        s.activate(j, w, cx)
                                    }
                                })),
                        )
                        .child(
                            button("close", "×", t)
                                .on_click(cx.listener(move |s, _, w, cx| s.close_tab(id, w, cx))),
                        )
                }),
        )
        .child(
            button("add", "+", t)
                .on_click(cx.listener(|s, _, w, cx| s.tab_action("AddTab", w, cx))),
        )
        .when(!self.zip.active, |d| {
            d.child(
                button(
                    "split",
                    if self.workspace.current().panes.len() == 2 {
                        "Single"
                    } else {
                        "Split"
                    },
                    t,
                )
                .on_click(cx.listener(|s, _, w, cx| s.split(w, cx))),
            )
            .child(
                button(
                    "preview-toggle",
                    if self.preview.visible {
                        "Hide preview"
                    } else {
                        "Preview"
                    },
                    t,
                )
                .on_click(cx.listener(|s, _, w, cx| s.toggle_preview(w, cx))),
            )
        })
        .when(n > count, |b| {
            b.child(
                button("prev", "‹", t)
                    .on_click(cx.listener(|s, _, w, cx| s.tab_action("PrevTab", w, cx))),
            )
            .child(format!("{}/{n}", i + 1))
            .child(
                button("next", "›", t)
                    .on_click(cx.listener(|s, _, w, cx| s.tab_action("NextTab", w, cx))),
            )
        })
    }
}

fn evict(
    view: &mut DirectoryView,
    source: &mut Option<anova_fs::DirectoryEntries>,
    selection: &mut SelectionState,
) -> (
    DirectoryView,
    Option<anova_fs::DirectoryEntries>,
    Option<SelectionState>,
) {
    let large = (selection.count() > 2048
        || (selection.shares_projection() && view.entries.len() > 2048))
        .then(|| std::mem::take(selection));
    (std::mem::take(view), source.take(), large)
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    #[test]
    fn evicting_a_sparse_selection_releases_the_previous_projection() {
        let mut view = DirectoryView::default();
        for i in 0..2049 {
            view.push(Arc::new(FileEntry {
                identity: None,
                id: EntryId(i.to_string().into()),
                name: Default::default(),
                size: None,
                modified: None,
                kind: EntryKind::File,
                hidden: false,
            }))
        }
        let mut selection = SelectionState::default();
        selection.select_projection(&view);
        selection.select(view.entries[0].clone(), true);
        assert_eq!(selection.count(), 2048);
        let entry = Arc::downgrade(&view.entries[1]);
        drop(evict(&mut view, &mut None, &mut selection));
        assert!(entry.upgrade().is_none());
    }

    #[test]
    fn eviction_releases_snapshot_and_large_selection() {
        let mut view = DirectoryView::default();
        for i in 0..2049 {
            view.push(Arc::new(FileEntry {
                identity: None,
                id: EntryId(i.to_string().into()),
                name: Default::default(),
                size: None,
                modified: None,
                kind: EntryKind::File,
                hidden: false,
            }))
        }
        let mut selection = SelectionState::default();
        selection.select_all(&view.entries);
        let entry = Arc::downgrade(&view.entries[0]);
        let mut source = Some(Arc::new(view.entries.clone()));
        let retired = evict(&mut view, &mut source, &mut selection);
        assert!(view.entries.is_empty() && view.indexes.is_empty() && source.is_none());
        assert_eq!(selection.count(), 0);
        assert!(entry.upgrade().is_some());
        drop(retired);
        assert!(entry.upgrade().is_none());
    }
}
