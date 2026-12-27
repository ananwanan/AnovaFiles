use crate::i18n::tr;
use std::path::PathBuf;

use anova_core::{DirectoryView, LoadState, Location, Navigation, RequestId};
use anova_fs::{Event, Update, Work, Worker, address_path};
use gpui::{AppContext, Context, Focusable, ScrollStrategy, UniformListScrollHandle, Window};
use gpui_component::{
    Theme,
    input::{InputEvent, InputState},
};

use crate::{Shell, ThemeMode};

impl Shell {
    pub(crate) fn new(
        store: Option<crate::storage::Store>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let ready = store.is_none();
        if let Some(store) = &store {
            let initial = store.initial.clone();
            let errors = store.errors.clone();
            cx.spawn_in(window, async move |shell, cx| {
                let state = initial
                    .recv()
                    .await
                    .unwrap_or_else(|_| Err(std::io::Error::other(tr("Session reader stopped"))));
                let _ = cx.update(|w, cx| {
                    shell.update(cx, |s, cx| {
                        s.ready = true;
                        match state {
                            Ok(Some(session)) => {
                                s.preview.visible = session.preview;
                                if session.preview_width > 0 {
                                    s.preview.width = session.preview_width.clamp(200, 800)
                                }
                                if session.light {
                                    s.toggle_theme(w, cx)
                                }
                                s.workspace.tabs.clear();
                                for t in session.tabs {
                                    s.append(t, w, cx)
                                }
                                s.workspace.active = session.active;
                            }
                            Ok(None) => {}
                            Err(e) => {
                                s.store = None;
                                s.places_notice = Some(ui_format!(
                                    "Session unavailable, saving disabled: {e}",
                                    "会话不可用，已停用保存：{e}"
                                ))
                            }
                        }
                        s.resume(w, cx);
                    })
                });
                while let Ok(e) = errors.recv().await {
                    if shell
                        .update(cx, |s, cx| {
                            s.places_notice =
                                Some(ui_format!("Save session: {e}", "保存会话：{e}"));
                            cx.notify()
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .detach();
        }
        let mut lanes = [None, None];
        let mut tasks = vec![];
        let mut load = LoadState::Loading;
        for (side, lane) in lanes.iter_mut().enumerate() {
            match Worker::lane(side == 0) {
                Ok((worker, events)) => {
                    let updates = cx.spawn_in(window, async move |shell, cx| {
                        while let Ok(event) = events.recv().await {
                            let mut pending = Some(event);
                            let mut checked = None;
                            // Keep at most one reconciliation per lane. Recheck the
                            // selection and generation together on the UI thread.
                            while let Some(update) = pending.take() {
                                let Ok(Ok(next)) = cx.update(|window, cx| {
                                    shell.update(cx, |this, cx| {
                                        let pane = this.workspace.current().panes.get(side);
                                        if let Event::Complete { ref view, .. }
                                        | Event::Projected(ref view) = update.event
                                            && let Some(p) = pane
                                            && update.matches(p.id, p.generation)
                                            && (p.selection.count() > 2048
                                                || p.selection.shares_projection())
                                            && !checked.as_ref().is_some_and(|(old, _)| {
                                                p.selection.same_snapshot(old)
                                            })
                                        {
                                            let selection = p.selection.clone();
                                            let index = view.indexes.clone();
                                            pending = Some(update);
                                            return Some((selection, index));
                                        }
                                        this.apply(update, checked.take(), window, cx);
                                        None
                                    })
                                }) else {
                                    return;
                                };
                                if let Some((old, index)) = next {
                                    let retired = checked.take();
                                    checked = Some(
                                        cx.background_executor()
                                            .spawn(async move {
                                                drop(retired);
                                                let mut fresh = old.clone();
                                                fresh.intersect(index);
                                                (old, fresh)
                                            })
                                            .await,
                                    );
                                }
                            }
                            // Yield between batches even when the output queue is full.
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(1))
                                .await;
                        }
                    });
                    *lane = Some(worker);
                    tasks.push(updates);
                }
                Err(error) => {
                    load = LoadState::Failed(ui_format!(
                        "Start filesystem worker: {error}",
                        "启动文件系统服务：{error}"
                    ));
                }
            }
        }
        let pane = Self::pane(anova_core::PaneId(1), load, None, window, cx);
        pane.files_focus.focus(window);
        Self {
            accessibility: Self::accessibility_bridge(window),
            store,
            ready,
            find: crate::find::Form::new(window, cx),
            editors: Vec::new(),
            last: None,
            closed: Default::default(),
            dragging: false,
            tab_menu: None,
            #[cfg(windows)]
            tools: crate::tools::Tools::new(window, cx),
            batch: crate::batch::Editor::new(window, cx),
            writes: crate::commands::Writes::new(window, cx),
            archive: crate::zip::Dialog::new(window, cx),
            theme: ThemeMode::Dark,
            places_notice: None,
            preview: crate::preview::Panel::new(window, cx),
            icons: crate::icons::Icons::new(window, cx),
            lanes,
            _updates: tasks,
            bookmarks: Vec::new(),
            workspace: anova_core::Workspace::new(pane),
        }
    }
    pub(crate) fn pane(
        id: anova_core::PaneId,
        load: LoadState,
        editors: Option<crate::Editors>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> crate::Pane {
        let placeholders = ["Enter an absolute folder path", "Filter filenames"];
        let [address, search] = if let Some(pair) = editors {
            for (entity, hint) in pair.iter().zip(placeholders) {
                entity.update(cx, |state, cx| {
                    *state = InputState::new(window, cx).placeholder(tr(hint))
                });
            }
            pair
        } else {
            placeholders.map(|hint| cx.new(|cx| InputState::new(window, cx).placeholder(tr(hint))))
        };
        let address_events =
            cx.subscribe_in(&address, window, move |this, input, event, window, cx| {
                if this.id == id && matches!(event, InputEvent::PressEnter { .. }) {
                    let value = input.read(cx).value();
                    match address_path(PathBuf::from(value.as_ref())) {
                        Ok(location) => {
                            this.navigate(Navigation::Open(location), cx);
                            this.files_focus.focus(window);
                        }
                        Err(error) => {
                            this.listing_notice = Some(crate::i18n::file_error(&error));
                            cx.notify();
                        }
                    }
                }
            });
        let search_events = cx.subscribe_in(&search, window, move |this, input, event, _, cx| {
            if this.id == id && matches!(event, InputEvent::Change) {
                this.options.query = input.read(cx).value().to_lowercase();
                this.project(cx);
            }
        });
        let files_focus = cx.focus_handle().tab_stop(true);

        let listeners = [
            files_focus.clone(),
            address.read(cx).focus_handle(cx),
            search.read(cx).focus_handle(cx),
        ]
        .iter()
        .map(|handle| {
            let focused = handle.clone();
            cx.on_focus(handle, window, move |s, _, cx| {
                let tab = &mut s.workspace.tabs[s.workspace.active];
                if let Some(side) = tab.panes.iter().position(|p| p.id == id) {
                    tab.side = side;
                    tab.panes[side].last_focus = focused.clone();
                    cx.notify()
                }
            })
        })
        .chain([address_events, search_events])
        .collect();
        crate::Pane {
            zip: Default::default(),
            _focus: listeners,
            id,
            refresh: false,
            select: None,
            history: Default::default(),
            selection: Default::default(),
            options: Default::default(),
            results: None,
            view: Default::default(),
            source: None,
            load,
            listing_notice: None,

            pending: None,
            enumerating: false,
            refreshing: false,
            projecting: false,
            generation: Default::default(),
            artwork: Default::default(),

            address,
            search,
            last_focus: files_focus.clone(),
            files_focus,
            restore_row: None,
            scroll: UniformListScrollHandle::new(),
        }
    }

    pub(crate) fn toggle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.theme = match self.theme {
            ThemeMode::Dark => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::Dark,
        };
        let mode = match self.theme {
            ThemeMode::Dark => gpui_component::ThemeMode::Dark,
            ThemeMode::Light => gpui_component::ThemeMode::Light,
        };
        Theme::change(mode, Some(window), cx);
        cx.notify();
    }
}
impl crate::Pane {
    pub(crate) fn parent(&self) -> Option<Location> {
        self.history
            .current()?
            .0
            .parent()
            .filter(|path| path.is_absolute())
            .map(|path| Location(path.to_owned()))
    }
}
impl Shell {
    pub(crate) fn navigate(&mut self, navigation: Navigation, cx: &mut Context<Self>) {
        let side = self.workspace.current().side;
        self.open(side, navigation, cx);
    }
    pub(crate) fn open(&mut self, side: usize, navigation: Navigation, cx: &mut Context<Self>) {
        let pane = &mut self.workspace.tabs[self.workspace.active].panes[side];
        pane.navigate(navigation, &mut self.lanes[side], cx)
    }
    pub(crate) fn project(&mut self, cx: &mut Context<Self>) {
        let side = self.workspace.current().side;
        self.workspace
            .focused_mut()
            .project(&mut self.lanes[side], cx)
    }
}
impl crate::Pane {
    pub(crate) fn navigate(
        &mut self,
        navigation: Navigation,
        lane: &mut Option<Worker>,
        cx: &mut Context<Shell>,
    ) {
        if matches!(navigation, Navigation::Forward) && self.zip.forward() {
            self.zip.active = true;
            cx.notify();
            return;
        }
        if matches!(navigation, Navigation::Open(_) | Navigation::Back) {
            self.zip.retire(cx);
        }
        let Some(location) = self.history.target(&navigation).cloned() else {
            return;
        };
        if let Some(worker) = lane.as_mut() {
            if self.results.is_some() {
                self.suspend(cx);
                self.restore_row = None;
            }
            self.refreshing = self.history.current() == Some(&location) && self.source.is_some();
            self.pending = Some(navigation);
            self.enumerating = true;
            self.projecting = false;
            self.listing_notice = None;
            self.load = LoadState::Loading;
            worker.schedule(
                self.id,
                self.generation.advance(),
                Work::Browse {
                    location,
                    options: self.options.clone(),
                    refreshing: self.refreshing,
                },
            );
            cx.notify();
        } else {
            self.load = LoadState::Failed(tr("Browser worker unavailable").into());
            cx.notify()
        }
    }

    pub(crate) fn project(&mut self, lane: &mut Option<Worker>, cx: &mut Context<Shell>) {
        if !self.enumerating
            && let (Some(worker), Some(entries)) = (lane, &self.source)
        {
            self.projecting = true;
            worker.schedule(
                self.id,
                self.generation.advance(),
                if self.results.is_some() {
                    Work::SearchView(entries.clone(), self.options.clone())
                } else {
                    Work::Project(entries.clone(), self.options.clone())
                },
            );
        }
        cx.notify();
    }
}
impl Shell {
    fn apply(
        &mut self,
        update: Update,
        checked: Option<(anova_core::SelectionState, anova_core::SelectionState)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if update.id == RequestId::default() {
            if let Event::Bookmarks(places) = update.event {
                for place in places {
                    match place {
                        Ok(bookmark) => self.bookmarks.push(bookmark),
                        Err(error) => {
                            self.places_notice
                                .get_or_insert_with(|| crate::i18n::file_error(&error));
                        }
                    }
                }
                if self.ready
                    && let Some(place) = self
                        .bookmarks
                        .iter()
                        .find(|b| b.label == "Home")
                        .or_else(|| self.bookmarks.first())
                {
                    let home = place.location.clone();
                    for side in 0..self.workspace.current().panes.len() {
                        let p = &self.workspace.current().panes[side];
                        if p.pending.is_none() && p.history.current().is_none() {
                            self.open(side, Navigation::Open(home.clone()), cx)
                        }
                    }
                }
                cx.notify();
            }
            return;
        }
        let active = self.workspace.active;
        let Some(side) = self
            .workspace
            .current()
            .panes
            .iter()
            .position(|p| update.matches(p.id, p.generation))
        else {
            cx.background_executor()
                .spawn(async move { drop((update, checked)) })
                .detach();
            return;
        };
        let pane = &mut self.workspace.tabs[active].panes[side];
        let mut prepared = None;
        if let Some((old, fresh)) = checked {
            if pane.selection.same_snapshot(&old) {
                prepared = Some(fresh);
                cx.background_executor()
                    .spawn(async move { drop(old) })
                    .detach();
            } else {
                cx.background_executor()
                    .spawn(async move { drop((old, fresh)) })
                    .detach();
            }
        }
        pane.apply_event(update.event, prepared, &mut self.lanes[side], window, cx)
    }
}
impl crate::Pane {
    fn apply_event(
        &mut self,
        event: Event,
        prepared: Option<anova_core::SelectionState>,
        lane: &mut Option<Worker>,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        match event {
            Event::Bookmarks(_) => return,
            Event::Changed if self.results.is_some() => return,
            Event::Changed => self.navigate(Navigation::Refresh, lane, cx),
            Event::WatchFailed(reason) => {
                self.listing_notice = Some(ui_format!(
                    "Live updates unavailable: {reason}. Press F5.",
                    "实时更新不可用，请按 F5 刷新。{reason}"
                ))
            }
            Event::Opened => {
                self.artwork = Default::default();
                let navigation_kind = self.pending.take();
                if let Some(navigation) = navigation_kind.clone() {
                    if self.history.target(&navigation) != self.history.current()
                        && self.select.as_ref().and_then(|p| p.parent())
                            != self.history.target(&navigation).map(|l| l.0.as_path())
                    {
                        self.select = None
                    }
                    self.history.commit(navigation);
                }
                if !self.refreshing {
                    if !matches!(navigation_kind, Some(Navigation::Refresh)) {
                        self.restore_row = None;
                        let selection = std::mem::take(&mut self.selection);
                        cx.background_executor()
                            .spawn(async move { drop(selection) })
                            .detach();
                    }
                    let previous = (self.source.take(), std::mem::take(&mut self.view));
                    cx.background_executor()
                        .spawn(async move { drop(previous) })
                        .detach();
                    self.scroll.scroll_to_item(0, ScrollStrategy::Top);
                }
                if let Some(location) = self.history.current()
                    && !self.address.read(cx).focus_handle(cx).is_focused(window)
                {
                    let value = location.0.to_string_lossy().into_owned();
                    self.address
                        .update(cx, |input, cx| input.set_value(value, window, cx));
                }
                if std::mem::take(&mut self.refresh) {
                    self.navigate(Navigation::Refresh, lane, cx);
                }
            }
            Event::Batch(batch) if !self.refreshing => {
                for entry in batch {
                    self.view.push(entry);
                }
            }
            Event::Batch(_) => {}
            Event::Failed(error) => {
                self.pending = None;
                if std::mem::take(&mut self.refresh) && self.history.current().is_some() {
                    self.navigate(Navigation::Refresh, lane, cx);
                    self.listing_notice = Some(crate::i18n::file_error(&error));
                    return;
                }
                self.enumerating = false;
                self.load = LoadState::Failed(crate::i18n::file_error(&error));
            }
            Event::Complete {
                entries,
                view,
                warnings,
                options,
            } => {
                self.enumerating = false;
                if let Some(previous) = self.source.replace(entries) {
                    cx.background_executor()
                        .spawn(async move { drop(previous) })
                        .detach()
                }
                self.load = if let Some(error) = warnings.first {
                    LoadState::Partial {
                        count: warnings.count,
                        detail: crate::i18n::file_error(&error),
                    }
                } else {
                    LoadState::Ready
                };
                if options == self.options {
                    self.install_view(view, prepared, cx);
                } else {
                    cx.background_executor()
                        .spawn(async move { drop((view, prepared)) })
                        .detach();
                    self.project(lane, cx);
                }
            }
            Event::Projected(view) => {
                self.projecting = false;
                self.install_view(view, prepared, cx);
            }
        }
        cx.notify();
    }

    fn install_view(
        &mut self,
        view: DirectoryView,
        prepared: Option<anova_core::SelectionState>,
        cx: &mut Context<Shell>,
    ) {
        if let Some(row) = self.restore_row.take() {
            self.scroll.scroll_to_item_strict(
                row.min(view.entries.len().saturating_sub(1)),
                ScrollStrategy::Top,
            )
        }
        if let Some(fresh) = prepared {
            let old = std::mem::replace(&mut self.selection, fresh);
            cx.background_executor()
                .spawn(async move { drop(old) })
                .detach();
        } else {
            self.selection.retain(|entry| {
                view.index(entry)
                    .and_then(|index| view.entries.get(index))
                    .cloned()
            });
        }
        if let Some(path) = self.select.take()
            && let Some(index) = view.indexes.get(&anova_core::FileEntry {
                identity: None,
                id: anova_core::EntryId(path),
                name: Default::default(),
                kind: anova_core::EntryKind::Other,
                size: None,
                modified: None,
                hidden: false,
            })
            && let Some(entry) = view.entries.get(*index)
        {
            self.selection.select(entry.clone(), false);
            self.scroll
                .scroll_to_item(*index / self.columns(), ScrollStrategy::Top);
        }
        let old = std::mem::replace(&mut self.view, view);
        cx.background_executor()
            .spawn(async move { drop(old) })
            .detach();
    }
}

impl Shell {
    pub fn persist(&mut self) {
        let Some(store) = &self.store else { return };
        let light = matches!(self.theme, ThemeMode::Light);
        let w = &self.workspace;
        if self.last.as_ref().is_some_and(|s| {
            s.preview == self.preview.visible
                && s.preview_width == self.preview.width
                && s.light == light
                && s.active == w.active
                && s.tabs.len() == w.tabs.len()
                && s.tabs.iter().zip(&w.tabs).all(|(a, b)| {
                    a.side == b.side
                        && a.ratio == b.ratio
                        && a.panes.len() == b.panes.len()
                        && a.panes
                            .iter()
                            .zip(&b.panes)
                            .all(|(x, y)| x.history == y.history && x.options == y.options)
                })
        }) {
            return;
        }
        let session = anova_core::Session {
            tabs: w.tabs.iter().map(Self::saved_tab).collect(),
            active: w.active,
            preview: self.preview.visible,
            preview_width: self.preview.width,
            light,
        };
        let _ = store.changes.force_send(session.clone());
        self.last = Some(session)
    }
}
