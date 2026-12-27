#[macro_use]
mod i18n;
mod accessible;
mod batch;
mod chrome;
mod commands;
mod find;
mod icons;
mod listing;
mod panes;
mod preview;
mod session;
mod tabs;
mod theme;
#[cfg(windows)]
mod tools;
mod zip;

use anova_core::{
    Bookmark, DirectoryView, LoadState, Navigation, NavigationHistory, RequestId, SelectionState,
    ViewOptions,
};
use anova_fs::{DirectoryEntries, Worker};
use gpui::{
    App, AppContext, Context, Entity, FocusHandle, KeyBinding, MouseButton, NavigationDirection,
    Render, Task, UniformListScrollHandle, Window, actions, div, prelude::*,
};
use gpui_component::{Root, Theme, input::InputState};
use theme::{ThemeMode, Tokens};

actions!(
    anova,
    [
        ShellMenu,
        SkipConflict,
        KeepConflict,
        ReplaceConflict,
        AllConflicts,
        TaskCenter,
        TaskNext,
        TaskPrevious,
        QuickLook,
        TogglePreview,
        FocusPreview,
        TaskPause,
        TaskCancel,
        TaskRetry,
        TaskClear,
        ReviewRecovery,
        CopyRecovery,
        OpenBatch,
        OpenTools,
        UndoBatch,
        ApplyBatch,
        CancelBatch,
        AddBatchRule,
        NextBatchRule,
        PackZip,
        UnpackZip,
        ArchiveOptions,
        CopyAcross,
        MoveAcross,
        SplitPane,
        OtherPane,
        AddTab,
        CloseTab,
        NextTab,
        PrevTab,
        ReopenTab,
        Tab1,
        Tab2,
        Tab3,
        Tab4,
        Tab5,
        Tab6,
        Tab7,
        Tab8,
        Tab9,
        ToggleTheme,
        FocusAddress,
        FocusSearch,
        FindFiles,
        FocusFiles,
        TabForward,
        TabBackward,
        PreviousFile,
        NextFile,
        ExtendPrevious,
        ExtendNext,
        ClearSelection,
        DismissPrompt,
        SelectAll,
        OpenSelected,
        Refresh,
        Back,
        Forward,
        Parent,
        CopyFiles,
        CutFiles,
        PasteFiles,
        RenameItem,
        RecycleItems,
        DestroyItems,
        NewItem,
    ]
);

pub fn init(cx: &mut App) {
    gpui_component::init(cx);
    i18n::init();
    Theme::change(gpui_component::ThemeMode::Dark, None, cx);
    cx.bind_keys([
        KeyBinding::new("tab", TabForward, Some("Anova")),
        KeyBinding::new("shift-tab", TabBackward, Some("Anova")),
        KeyBinding::new("tab", TabForward, Some("OperationPrompt")),
        KeyBinding::new("shift-tab", TabBackward, Some("OperationPrompt")),
        KeyBinding::new("tab", TabForward, Some("ConflictPrompt")),
        KeyBinding::new("shift-tab", TabBackward, Some("ConflictPrompt")),
        #[cfg(windows)]
        KeyBinding::new("ctrl-alt-t", OpenTools, Some("FileList")),
        KeyBinding::new("ctrl-alt-r", OpenBatch, Some("FileList")),
        KeyBinding::new("ctrl-alt-u", UndoBatch, Some("FileList")),
        KeyBinding::new("ctrl-enter", ApplyBatch, Some("Batch")),
        KeyBinding::new("escape", CancelBatch, Some("Batch")),
        KeyBinding::new("ctrl-n", AddBatchRule, Some("Batch")),
        KeyBinding::new("ctrl-tab", NextBatchRule, Some("Batch")),
        KeyBinding::new("alt-s", SkipConflict, Some("ConflictPrompt")),
        KeyBinding::new("alt-k", KeepConflict, Some("ConflictPrompt")),
        KeyBinding::new("alt-r", ReplaceConflict, Some("ConflictPrompt")),
        KeyBinding::new("alt-a", AllConflicts, Some("ConflictPrompt")),
        KeyBinding::new("ctrl-j", TaskCenter, Some("Anova")),
        KeyBinding::new("alt-shift-down", TaskNext, Some("Anova")),
        KeyBinding::new("alt-shift-up", TaskPrevious, Some("Anova")),
        KeyBinding::new("ctrl-alt-p", TogglePreview, Some("Anova")),
        KeyBinding::new("alt-f6", FocusPreview, Some("Anova")),
        KeyBinding::new("alt-p", TaskPause, Some("Anova")),
        KeyBinding::new("alt-x", TaskCancel, Some("Anova")),
        KeyBinding::new("alt-r", TaskRetry, Some("Anova")),
        KeyBinding::new("alt-shift-c", TaskClear, Some("Anova")),
        KeyBinding::new("alt-shift-r", ReviewRecovery, Some("Anova")),
        KeyBinding::new("alt-shift-d", CopyRecovery, Some("Anova")),
        KeyBinding::new("ctrl-tab", NextTab, Some("ConflictPrompt")),
        KeyBinding::new("ctrl-shift-tab", PrevTab, Some("ConflictPrompt")),
        KeyBinding::new("ctrl-w", CloseTab, Some("ConflictPrompt")),
        KeyBinding::new("escape", DismissPrompt, Some("ConflictPrompt")),
        KeyBinding::new("ctrl-alt-z", PackZip, Some("FileList")),
        KeyBinding::new("ctrl-alt-a", ArchiveOptions, Some("FileList")),
        KeyBinding::new("escape", DismissPrompt, Some("ArchiveDialog")),
        KeyBinding::new("ctrl-alt-e", UnpackZip, Some("FileList")),
        KeyBinding::new("ctrl-shift-c", CopyAcross, Some("FileList")),
        KeyBinding::new("ctrl-shift-m", MoveAcross, Some("FileList")),
        KeyBinding::new("ctrl-shift-s", SplitPane, Some("Anova")),
        KeyBinding::new("ctrl-f6", OtherPane, Some("Anova")),
        KeyBinding::new("ctrl-t", AddTab, Some("Anova")),
        KeyBinding::new("ctrl-w", CloseTab, Some("Anova")),
        KeyBinding::new("ctrl-tab", NextTab, Some("Anova")),
        KeyBinding::new("ctrl-shift-tab", PrevTab, Some("Anova")),
        KeyBinding::new("ctrl-shift-r", ReopenTab, Some("Anova")),
        KeyBinding::new("ctrl-1", Tab1, Some("Anova")),
        KeyBinding::new("ctrl-2", Tab2, Some("Anova")),
        KeyBinding::new("ctrl-3", Tab3, Some("Anova")),
        KeyBinding::new("ctrl-4", Tab4, Some("Anova")),
        KeyBinding::new("ctrl-5", Tab5, Some("Anova")),
        KeyBinding::new("ctrl-6", Tab6, Some("Anova")),
        KeyBinding::new("ctrl-7", Tab7, Some("Anova")),
        KeyBinding::new("ctrl-8", Tab8, Some("Anova")),
        KeyBinding::new("ctrl-9", Tab9, Some("Anova")),
        KeyBinding::new("escape", DismissPrompt, Some("OperationPrompt")),
        KeyBinding::new("menu", ShellMenu, Some("FileList")),
        KeyBinding::new("shift-f10", ShellMenu, Some("FileList")),
        KeyBinding::new("ctrl-c", CopyFiles, Some("FileList")),
        KeyBinding::new("ctrl-x", CutFiles, Some("FileList")),
        KeyBinding::new("ctrl-v", PasteFiles, Some("FileList")),
        KeyBinding::new("f2", RenameItem, Some("FileList")),
        KeyBinding::new("delete", RecycleItems, Some("FileList")),
        KeyBinding::new("shift-delete", DestroyItems, Some("FileList")),
        KeyBinding::new("ctrl-n", NewItem, Some("FileList")),
        KeyBinding::new("ctrl-shift-t", ToggleTheme, Some("Anova")),
        KeyBinding::new("ctrl-l", FocusAddress, Some("Anova")),
        KeyBinding::new("ctrl-shift-f", FindFiles, Some("Anova")),
        KeyBinding::new("ctrl-f", FocusSearch, Some("Anova")),
        KeyBinding::new("f6", FocusFiles, Some("Anova")),
        KeyBinding::new("f5", Refresh, Some("Anova")),
        KeyBinding::new("alt-left", Back, Some("Anova")),
        KeyBinding::new("alt-right", Forward, Some("Anova")),
        KeyBinding::new("alt-up", Parent, Some("Anova")),
        KeyBinding::new("up", PreviousFile, Some("FileList")),
        KeyBinding::new("down", NextFile, Some("FileList")),
        KeyBinding::new("shift-up", ExtendPrevious, Some("FileList")),
        KeyBinding::new("shift-down", ExtendNext, Some("FileList")),
        KeyBinding::new("escape", ClearSelection, Some("FileList")),
        KeyBinding::new("ctrl-a", SelectAll, Some("FileList")),
        KeyBinding::new("space", QuickLook, Some("FileList")),
        KeyBinding::new("enter", OpenSelected, Some("FileList")),
    ]);
}

#[cfg(windows)]
pub use anova_fs::frame_trace;
pub use anova_fs::storage;
pub fn root(store: Option<storage::Store>, window: &mut Window, cx: &mut App) -> Entity<Root> {
    let shell = cx.new(|cx| Shell::new(store, window, cx));
    cx.new(|cx| Root::new(shell, window, cx))
}

type Editors = [Entity<InputState>; 2];
struct Shell {
    accessibility: Option<anova_fs::accessibility::Bridge>,
    #[cfg(windows)]
    tools: tools::Tools,
    batch: batch::Editor,
    find: find::Form,
    // Component 0.5.1 input menus hold strong editor entities. Reuse the
    // entities up to the high-water mark, with fresh state and subscriptions.
    editors: Vec<Editors>,
    store: Option<storage::Store>,
    ready: bool,
    last: Option<anova_core::Session>,
    closed: std::collections::VecDeque<anova_core::SavedTab>,
    dragging: bool,
    tab_menu: Option<anova_core::TabId>,
    writes: commands::Writes,
    archive: zip::Dialog,
    theme: ThemeMode,
    workspace: anova_core::Workspace<Pane>,
    bookmarks: Vec<Bookmark>,
    places_notice: Option<String>,
    preview: preview::Panel,
    icons: icons::Icons,
    lanes: [Option<Worker>; 2],
    _updates: Vec<Task<()>>,
}

impl std::ops::Deref for Shell {
    type Target = Pane;
    fn deref(&self) -> &Pane {
        self.workspace.focused()
    }
}
impl std::ops::DerefMut for Shell {
    fn deref_mut(&mut self) -> &mut Pane {
        self.workspace.focused_mut()
    }
}

struct Pane {
    zip: zip::Browser,
    results: Option<find::Results>,
    id: anova_core::PaneId,
    refresh: bool,
    select: Option<std::path::PathBuf>,
    history: NavigationHistory,
    selection: SelectionState,
    options: ViewOptions,
    view: DirectoryView,
    source: Option<DirectoryEntries>,
    load: LoadState,
    listing_notice: Option<String>,
    pending: Option<Navigation>,
    enumerating: bool,
    refreshing: bool,
    projecting: bool,
    generation: RequestId,
    artwork: std::sync::Arc<()>,

    address: Entity<InputState>,
    search: Entity<InputState>,
    _focus: Vec<gpui::Subscription>,
    last_focus: FocusHandle,
    files_focus: FocusHandle,
    restore_row: Option<usize>,
    scroll: UniformListScrollHandle,
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.ready {
            return div()
                .size_full()
                .child(i18n::tr("Opening session..."))
                .into_any_element();
        }
        self.check_search();
        if !self.tools.active && !self.batch.active() {
            self.sync_archive(window, cx);
        }
        self.publish_accessibility(window, cx);
        self.writes.zones.clear();
        #[cfg(windows)]
        if self.tools.active {
            return self.tools_view(window, cx);
        }
        if self.batch.active() {
            return self.batch_view(cx);
        }
        if self.archive.active() {
            return self.archive_dialog(Tokens::new(self.theme), cx);
        }
        if self.zip.active {
            return self.zip_view(window, cx);
        }
        self.sync_preview(window, cx);
        self.persist();
        self.icons.sample(&self.workspace.current().panes);
        let t = Tokens::new(self.theme);
        let dual = self.workspace.current().panes.len() == 2;
        let populated = !self.view.entries.is_empty();
        let loading = self.enumerating;
        div()
            .id("anova")
            .capture_key_down(cx.listener(Self::browse_keys))
            .on_action(cx.listener(|s, _: &TabForward, w, cx| s.tab_focus(false, w, cx)))
            .on_action(cx.listener(|s, _: &TabBackward, w, cx| s.tab_focus(true, w, cx)))
            .when(frame_trace::enabled(), |root| {
                root.child(
                    gpui::canvas(
                        |_, _, _| (),
                        move |_, _, _, _| frame_trace::paint(populated, loading),
                    )
                    .absolute()
                    .size_full(),
                )
            })
            .on_drag_move(
                cx.listener(|s, event: &gpui::DragMoveEvent<commands::Drag>, w, cx| {
                    if !event.bounds.contains(&event.event.position) {
                        let source = event.drag(cx).0.clone();
                        cx.stop_active_drag(w);
                        s.export(source, w, cx);
                    }
                }),
            )
            .on_action(cx.listener(|s, _: &QuickLook, w, cx| {
                if !s.modal()
                    && s.tab_menu.is_none()
                    && s.files_focus.is_focused(w)
                    && s.selection
                        .single()
                        .is_some_and(|f| f.kind == anova_core::EntryKind::File)
                {
                    s.preview.quick = true;
                    s.preview.focus.focus(w);
                    cx.notify()
                }
            }))
            .on_action(cx.listener(|s, _: &TogglePreview, w, cx| s.toggle_preview(w, cx)))
            .on_action(cx.listener(|s, _: &FocusPreview, w, cx| {
                if !s.modal() && s.preview.visible {
                    s.preview.focus.focus(w);
                    cx.notify()
                }
            }))
            .on_action(cx.listener(|s, _: &SplitPane, w, cx| s.split(w, cx)))
            .on_action(cx.listener(|s, _: &OtherPane, w, cx| s.other(w, cx)))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, _, _, _| {
                    s.dragging = false;
                    s.preview.drag = false
                }),
            )
            .on_mouse_move(cx.listener(|s, e: &gpui::MouseMoveEvent, w, cx| {
                if s.preview.drag && e.pressed_button == Some(MouseButton::Left) {
                    s.preview.width =
                        f32::from(w.viewport_size().width - e.position.x).clamp(200., 800.) as u16;
                    cx.notify()
                } else {
                    s.preview.drag = false
                }
                if s.dragging && e.pressed_button == Some(MouseButton::Left) {
                    let width = f32::from(w.viewport_size().width)
                        - 8.
                        - panes::inset(w)
                        - s.preview_size(w);
                    let pos = f32::from(e.position.x) - 4. - panes::inset(w);
                    s.workspace.tabs[s.workspace.active].ratio =
                        (pos / width).max(300. / width).min(1. - 300. / width);
                    cx.notify()
                } else {
                    s.dragging = false
                }
            }))
            .on_action(cx.listener(|s, _: &OpenTools, w, cx| s.command("Tools", w, cx)))
            .on_action(cx.listener(|s, _: &OpenBatch, w, cx| s.command("Batch Rename", w, cx)))
            .on_action(cx.listener(|s, _: &UndoBatch, w, cx| s.command("Undo batch", w, cx)))
            .on_action(cx.listener(|s, _: &PackZip, w, cx| s.command("Create ZIP", w, cx)))
            .on_action(cx.listener(|s, _: &ArchiveOptions, w, cx| s.command("Archives", w, cx)))
            .on_action(cx.listener(|s, _: &UnpackZip, w, cx| s.command("Extract ZIP", w, cx)))
            .on_action(cx.listener(|s, _: &CopyAcross, w, cx| s.command("Copy across", w, cx)))
            .on_action(cx.listener(|s, _: &MoveAcross, w, cx| s.command("Move across", w, cx)))
            .on_action(cx.listener(|s, _: &TaskCenter, w, cx| s.command("Tasks", w, cx)))
            .on_action(cx.listener(|s, _: &TaskNext, w, cx| s.task_control("Next", w, cx)))
            .on_action(cx.listener(|s, _: &TaskPrevious, w, cx| s.task_control("Previous", w, cx)))
            .on_action(cx.listener(|s, _: &TaskPause, w, cx| s.task_control("Pause", w, cx)))
            .on_action(cx.listener(|s, _: &TaskCancel, w, cx| s.task_control("Remove", w, cx)))
            .on_action(cx.listener(|s, _: &TaskRetry, w, cx| s.task_control("Retry", w, cx)))
            .on_action(
                cx.listener(|s, _: &TaskClear, w, cx| s.task_control("Clear history", w, cx)),
            )
            .on_action(cx.listener(|s, _: &ReviewRecovery, w, cx| s.task_control("Review", w, cx)))
            .on_action(
                cx.listener(|s, _: &CopyRecovery, w, cx| s.task_control("Copy details", w, cx)),
            )
            .on_action(cx.listener(|s, _: &SkipConflict, w, cx| s.command("Skip", w, cx)))
            .on_action(cx.listener(|s, _: &KeepConflict, w, cx| s.command("Keep both", w, cx)))
            .on_action(cx.listener(|s, _: &ReplaceConflict, w, cx| s.command("Replace", w, cx)))
            .on_action(cx.listener(|s, _: &AllConflicts, w, cx| s.command("Apply to all", w, cx)))
            .key_context(if self.conflict() {
                "ConflictPrompt"
            } else if self.modal() {
                "OperationPrompt"
            } else {
                "Anova"
            })
            .on_action(cx.listener(|this, _: &DismissPrompt, window, cx| {
                cx.stop_propagation();
                this.command("Cancel", window, cx)
            }))
            .on_action(cx.listener(|this, _: &AddTab, w, cx| this.tab_action("AddTab", w, cx)))
            .on_action(cx.listener(|this, _: &CloseTab, w, cx| this.tab_action("CloseTab", w, cx)))
            .on_action(cx.listener(|this, _: &NextTab, w, cx| this.tab_action("NextTab", w, cx)))
            .on_action(cx.listener(|this, _: &PrevTab, w, cx| this.tab_action("PrevTab", w, cx)))
            .on_action(
                cx.listener(|this, _: &ReopenTab, w, cx| this.tab_action("ReopenTab", w, cx)),
            )
            .on_action(cx.listener(|this, _: &Tab1, w, cx| this.tab_action("Tab1", w, cx)))
            .on_action(cx.listener(|this, _: &Tab2, w, cx| this.tab_action("Tab2", w, cx)))
            .on_action(cx.listener(|this, _: &Tab3, w, cx| this.tab_action("Tab3", w, cx)))
            .on_action(cx.listener(|this, _: &Tab4, w, cx| this.tab_action("Tab4", w, cx)))
            .on_action(cx.listener(|this, _: &Tab5, w, cx| this.tab_action("Tab5", w, cx)))
            .on_action(cx.listener(|this, _: &Tab6, w, cx| this.tab_action("Tab6", w, cx)))
            .on_action(cx.listener(|this, _: &Tab7, w, cx| this.tab_action("Tab7", w, cx)))
            .on_action(cx.listener(|this, _: &Tab8, w, cx| this.tab_action("Tab8", w, cx)))
            .on_action(cx.listener(|this, _: &Tab9, w, cx| this.tab_action("Tab9", w, cx)))
            .capture_any_mouse_down(cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                if this.modal() {
                    return;
                }
                let navigation = match event.button {
                    MouseButton::Navigate(NavigationDirection::Back) => Navigation::Back,
                    MouseButton::Navigate(NavigationDirection::Forward) => Navigation::Forward,
                    _ => return,
                };
                cx.stop_propagation();
                this.navigate(navigation, cx);
            }))
            .on_action(
                cx.listener(|this, _: &ToggleTheme, window, cx| this.toggle_theme(window, cx)),
            )
            .on_action(cx.listener(|this, _: &FocusAddress, window, cx| {
                this.address.update(cx, |input, cx| input.focus(window, cx))
            }))
            .on_action(cx.listener(|s, _: &FindFiles, w, cx| s.focus_find(w, cx)))
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
                this.search.update(cx, |input, cx| input.focus(window, cx))
            }))
            .on_action(
                cx.listener(|this, _: &FocusFiles, window, _| this.files_focus.focus(window)),
            )
            .on_action(
                cx.listener(|this, _: &Refresh, _, cx| this.navigate(Navigation::Refresh, cx)),
            )
            .on_action(cx.listener(|this, _: &Back, _, cx| this.navigate(Navigation::Back, cx)))
            .on_action(
                cx.listener(|this, _: &Forward, _, cx| this.navigate(Navigation::Forward, cx)),
            )
            .on_action(cx.listener(|this, _: &Parent, _, cx| {
                if let Some(parent) = this.parent() {
                    this.navigate(Navigation::Open(parent), cx);
                }
            }))
            .flex()
            .flex_col()
            .size_full()
            .bg(t.canvas)
            .text_color(t.text)
            .text_size(Tokens::TEXT)
            .child(self.tab_bar(t, window, cx))
            .when(
                self.find.owner == Some(self.id) || self.results.is_some(),
                |d| d.child(self.find_bar(t, cx)),
            )
            .when(!dual, |d| {
                d.child(self.navigation(self.theme, false, t, cx))
            })
            .child(chrome::command_bar(t, self.options.show_hidden, dual, cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .when(!dual, |d| {
                        d.child(self.sidebar(t, window.scale_factor(), cx))
                            .child(self.file_browser(self, t, window, cx))
                    })
                    .when(dual, |d| d.children(self.pair(t, window, cx)))
                    .when(self.preview.open(), |d| {
                        d.child(self.preview_panel(t, window, cx))
                    }),
            )
            .children(self.task_center(t, cx))
            .child(self.task_panel(t, cx))
            .child(self.status(t))
            .children(self.overlay(t, cx))
            .into_any_element()
    }
}
