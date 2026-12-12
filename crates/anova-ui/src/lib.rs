mod chrome;
mod commands;
mod listing;
mod session;
mod theme;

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
        ToggleTheme,
        FocusAddress,
        FocusSearch,
        FocusFiles,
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
    Theme::change(gpui_component::ThemeMode::Dark, None, cx);
    cx.bind_keys([
        KeyBinding::new("escape", DismissPrompt, Some("OperationPrompt")),
        KeyBinding::new("ctrl-c", CopyFiles, Some("FileList")),
        KeyBinding::new("ctrl-x", CutFiles, Some("FileList")),
        KeyBinding::new("ctrl-v", PasteFiles, Some("FileList")),
        KeyBinding::new("f2", RenameItem, Some("FileList")),
        KeyBinding::new("delete", RecycleItems, Some("FileList")),
        KeyBinding::new("shift-delete", DestroyItems, Some("FileList")),
        KeyBinding::new("ctrl-n", NewItem, Some("FileList")),
        KeyBinding::new("ctrl-shift-t", ToggleTheme, Some("Anova")),
        KeyBinding::new("ctrl-l", FocusAddress, Some("Anova")),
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
        KeyBinding::new("enter", OpenSelected, Some("FileList")),
    ]);
}

pub fn root(window: &mut Window, cx: &mut App) -> Entity<Root> {
    let shell = cx.new(|cx| Shell::new(window, cx));
    cx.new(|cx| Root::new(shell, window, cx))
}

struct Shell {
    writes: commands::Writes,
    theme: ThemeMode,
    workspace: anova_core::Workspace<Pane>,
    bookmarks: Vec<Bookmark>,
    places_notice: Option<String>,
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

    address: Entity<InputState>,
    search: Entity<InputState>,
    files_focus: FocusHandle,
    scroll: UniformListScrollHandle,
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Tokens::new(self.theme);
        div()
            .id("anova")
            .key_context(if self.modal() {
                "OperationPrompt"
            } else {
                "Anova"
            })
            .on_action(cx.listener(|this, _: &DismissPrompt, window, cx| {
                cx.stop_propagation();
                this.command("Cancel", window, cx)
            }))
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
            .child(self.tab_bar(t))
            .child(self.navigation(t, cx))
            .child(chrome::command_bar(t, self.options.show_hidden, cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(self.sidebar(t, cx))
                    .child(self.file_browser(t, window, cx)),
            )
            .child(self.task_panel(t, cx))
            .child(self.status(t))
            .children(self.overlay(t, cx))
    }
}
