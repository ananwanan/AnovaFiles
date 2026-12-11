mod theme;

use anova_core::{Browser, Command, Event, FileEntry, Location, ThemeMode, demo_entries};
use gpui::{
    App, AppContext, Context, Div, Entity, FocusHandle, KeyBinding, Render, ScrollStrategy,
    Stateful, Task, UniformListScrollHandle, Window, actions, div, prelude::*, px, uniform_list,
};
use gpui_component::{
    Root, Sizable, Theme,
    input::{Input, InputEvent, InputState},
};
use theme::Tokens;

actions!(
    anova,
    [
        ToggleTheme,
        FocusAddress,
        FocusSearch,
        FocusFiles,
        PreviousFile,
        NextFile,
        ClearSelection,
        Refresh
    ]
);

pub fn init(cx: &mut App) {
    gpui_component::init(cx);
    Theme::change(gpui_component::ThemeMode::Dark, None, cx);
    cx.bind_keys([
        KeyBinding::new("ctrl-shift-t", ToggleTheme, Some("Anova")),
        KeyBinding::new("ctrl-l", FocusAddress, Some("Anova")),
        KeyBinding::new("ctrl-f", FocusSearch, Some("Anova")),
        KeyBinding::new("f6", FocusFiles, Some("Anova")),
        KeyBinding::new("f5", Refresh, Some("Anova")),
        KeyBinding::new("up", PreviousFile, Some("FileList")),
        KeyBinding::new("down", NextFile, Some("FileList")),
        KeyBinding::new("escape", ClearSelection, Some("FileList")),
    ]);
}

pub fn root(window: &mut Window, cx: &mut App) -> Entity<Root> {
    let shell = cx.new(|cx| Shell::new(window, cx));
    cx.new(|cx| Root::new(shell, window, cx))
}

struct Shell {
    browser: Browser,
    address: Entity<InputState>,
    search: Entity<InputState>,
    files_focus: FocusHandle,
    scroll: UniformListScrollHandle,
    refresh: Option<Task<()>>,
    notice: Option<Notice>,
}

enum Notice {
    Error(String),
    Refreshed(usize),
}

impl Shell {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let address = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Demo address")
                .default_value("demo:/Home")
        });
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search demo files"));
        cx.subscribe_in(&address, window, |this, input, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                match Location::parse(input.read(cx).value().as_ref()) {
                    Ok(location) => {
                        if location == this.browser.location() {
                            this.sync_address(window, cx);
                        }
                        this.dispatch(Command::Open(location), window, cx);
                        this.notice = None;
                        this.files_focus.focus(window);
                        cx.notify();
                    }
                    Err(error) => {
                        this.notice = Some(Notice::Error(error.to_string()));
                        cx.notify();
                    }
                }
            }
        })
        .detach();
        cx.subscribe_in(&search, window, |this, input, event, window, cx| {
            if matches!(event, InputEvent::Change) {
                this.dispatch(
                    Command::Filter(input.read(cx).value().to_string()),
                    window,
                    cx,
                );
            }
        })
        .detach();
        let files_focus = cx.focus_handle().tab_stop(true);
        files_focus.focus(window);
        Self {
            browser: Browser::default(),
            address,
            search,
            files_focus,
            scroll: UniformListScrollHandle::new(),
            refresh: None,
            notice: None,
        }
    }

    fn sync_address(&self, window: &mut Window, cx: &mut Context<Self>) {
        let address = format!("demo:/{}", self.browser.location().name());
        self.address
            .update(cx, |input, cx| input.set_value(address, window, cx));
    }

    fn dispatch(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        let old_location = self.browser.location();
        match self.browser.apply(command) {
            Ok(Event::ThemeChanged) => {
                let mode = match self.browser.theme {
                    ThemeMode::Dark => gpui_component::ThemeMode::Dark,
                    ThemeMode::Light => gpui_component::ThemeMode::Light,
                };
                Theme::change(mode, Some(window), cx);
            }
            Ok(Event::ViewChanged) => {
                if old_location != self.browser.location() {
                    self.sync_address(window, cx);
                }
                self.scroll.scroll_to_item(0, ScrollStrategy::Top);
                self.notice = None;
            }
            Ok(Event::SelectionChanged) => {
                if let Some(index) = self.browser.selected_index() {
                    self.scroll.scroll_to_item(index, ScrollStrategy::Center);
                }
            }
            Ok(Event::Unchanged) => return,
            Err(error) => self.notice = Some(Notice::Error(error.to_string())),
        }
        cx.notify();
    }

    fn refresh_demo(&mut self, cx: &mut Context<Self>) {
        if self.refresh.is_some() {
            return;
        }
        let generation = self.browser.generation();
        let location = self.browser.location();
        let query = self.browser.query().to_owned();
        let result = cx.background_spawn(async move { demo_entries(location, &query).len() });
        self.notice = None;
        self.refresh = Some(cx.spawn(async move |view, cx| {
            let count = result.await;
            let _ = view.update(cx, |this, cx| {
                this.refresh = None;
                if generation == this.browser.generation() {
                    this.notice = Some(Notice::Refreshed(count));
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn tab_bar(&self, t: Tokens) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap(Tokens::GAP)
            .px(Tokens::GUTTER)
            .h(px(44.0))
            .flex_shrink_0()
            .bg(t.panel)
            .border_b_1()
            .border_color(t.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(Tokens::GAP)
                    .h(Tokens::TOOL)
                    .px(px(10.0))
                    .rounded(Tokens::RADIUS)
                    .bg(t.selection)
                    .child(div().text_color(t.accent).child("⌂"))
                    .child("Home")
                    .child(disabled("×", t)),
            )
            .child(disabled("+", t))
    }

    fn navigation(&self, t: Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let theme_label = match self.browser.theme {
            ThemeMode::Dark => "Light mode",
            ThemeMode::Light => "Dark mode",
        };
        div()
            .flex()
            .items_center()
            .gap(Tokens::GAP)
            .px(Tokens::GUTTER)
            .h(px(52.0))
            .flex_shrink_0()
            .bg(t.surface)
            .border_b_1()
            .border_color(t.border)
            .child(self.navigation_button(
                "back",
                "←",
                self.browser.can_back(),
                Command::Back,
                t,
                cx,
            ))
            .child(self.navigation_button(
                "forward",
                "→",
                self.browser.can_forward(),
                Command::Forward,
                t,
                cx,
            ))
            .child(self.navigation_button(
                "parent",
                "↑",
                self.browser.location() != Location::Home,
                Command::Parent,
                t,
                cx,
            ))
            .child(if self.refresh.is_some() {
                disabled("↻", t).into_any_element()
            } else {
                button("refresh", "↻", t)
                    .on_click(cx.listener(|this, _, _, cx| this.refresh_demo(cx)))
                    .into_any_element()
            })
            .child(
                div()
                    .min_w(px(150.0))
                    .flex_1()
                    .child(Input::new(&self.address).small()),
            )
            .child(
                div()
                    .w(px(185.0))
                    .flex_shrink_0()
                    .child(Input::new(&self.search).small()),
            )
            .child(
                button("theme", theme_label, t).on_click(cx.listener(|this, _, window, cx| {
                    this.dispatch(Command::ToggleTheme, window, cx);
                })),
            )
    }

    fn navigation_button(
        &self,
        id: &'static str,
        label: &'static str,
        enabled: bool,
        command: Command,
        t: Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        if enabled {
            button(id, label, t)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.dispatch(command.clone(), window, cx);
                }))
                .into_any_element()
        } else {
            disabled(label, t).into_any_element()
        }
    }

    fn sidebar(&self, t: Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .w(px(184.0))
            .flex_shrink_0()
            .p(Tokens::GUTTER)
            .gap(px(3.0))
            .bg(t.panel)
            .border_r_1()
            .border_color(t.border)
            .child(section_label("DEMO LOCATIONS", t))
            .children(Location::ALL.map(|location| {
                let active = location == self.browser.location();
                let icon = match location {
                    Location::Home => "⌂",
                    Location::Desktop => "▣",
                    Location::Downloads => "↓",
                    Location::Documents => "≡",
                    Location::Pictures => "◇",
                };
                div()
                    .id(location.name())
                    .flex()
                    .items_center()
                    .h(Tokens::TOOL)
                    .px(px(9.0))
                    .gap(Tokens::GAP)
                    .rounded(Tokens::RADIUS)
                    .cursor_pointer()
                    .when(active, |row| row.bg(t.selection))
                    .when(!active, |row| row.hover(|style| style.bg(t.hover)))
                    .child(div().w(px(18.0)).text_color(t.accent).child(icon))
                    .child(location.name())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.dispatch(Command::Open(location), window, cx);
                        this.files_focus.focus(window);
                    }))
            }))
            .child(div().mt(px(20.0)).child(section_label("CONNECTIONS", t)))
            .child(disabled("Devices", t))
            .child(disabled("Network", t))
    }

    fn file_browser(&self, t: Tokens, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.browser.entries().len();
        let render_rows = cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
            range
                .filter_map(|index| {
                    let entry = *this.browser.entries().get(index)?;
                    Some(this.file_row(index, entry, t, cx))
                })
                .collect::<Vec<_>>()
        });
        div()
            .id("file-browser")
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .track_focus(&self.files_focus)
            .key_context("FileList")
            .on_action(cx.listener(|this, _: &PreviousFile, window, cx| {
                this.dispatch(Command::MoveSelection(-1), window, cx)
            }))
            .on_action(cx.listener(|this, _: &NextFile, window, cx| {
                this.dispatch(Command::MoveSelection(1), window, cx)
            }))
            .on_action(cx.listener(|this, _: &ClearSelection, window, cx| {
                this.dispatch(Command::ClearSelection, window, cx)
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .mx(Tokens::GUTTER)
                    .h(px(68.0))
                    .flex_shrink_0()
                    .child(
                        div()
                            .text_size(Tokens::HEADING)
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(self.browser.location().name()),
                    )
                    .child(
                        div()
                            .text_color(t.muted)
                            .text_size(Tokens::SMALL)
                            .child("Demo files"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .mx(Tokens::GUTTER)
                    .mb(Tokens::GUTTER)
                    .overflow_hidden()
                    .rounded(Tokens::RADIUS)
                    .border_1()
                    .border_color(if self.files_focus.is_focused(window) {
                        t.focus
                    } else {
                        t.border
                    })
                    .child(
                        columns("Name", "Date modified", "Type", "Size")
                            .flex_shrink_0()
                            .bg(t.surface)
                            .border_b_1()
                            .border_color(t.border)
                            .text_size(Tokens::SMALL)
                            .text_color(t.muted),
                    )
                    .when(count == 0, |table| {
                        table.child(
                            div()
                                .flex()
                                .flex_1()
                                .items_center()
                                .justify_center()
                                .text_color(t.muted)
                                .child("No demo files match this search."),
                        )
                    })
                    .when(count > 0, |table| {
                        table.child(
                            uniform_list("demo-entries", count, render_rows)
                                .flex_1()
                                .min_h_0()
                                .track_scroll(self.scroll.clone()),
                        )
                    }),
            )
    }

    fn file_row(
        &self,
        index: usize,
        entry: FileEntry,
        t: Tokens,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let selected = Some(entry.id) == self.browser.selected();
        columns(
            div()
                .flex()
                .min_w_0()
                .items_center()
                .gap(Tokens::GAP)
                .child(div().text_color(t.accent).child("▤"))
                .child(div().truncate().child(entry.name)),
            entry.modified,
            entry.kind,
            entry.size,
        )
        .id(("entry", index))
        .cursor_pointer()
        .border_b_1()
        .border_color(t.border)
        .when(selected, |row| row.bg(t.selection))
        .when(!selected, |row| row.hover(|style| style.bg(t.hover)))
        .on_click(cx.listener(move |this, _, window, cx| {
            this.files_focus.focus(window);
            this.dispatch(Command::Select(entry.id), window, cx);
        }))
    }

    fn status(&self, t: Tokens) -> impl IntoElement {
        let count = self.browser.entries().len();
        div()
            .flex()
            .items_center()
            .gap(Tokens::GUTTER)
            .h(px(32.0))
            .flex_shrink_0()
            .px(Tokens::GUTTER)
            .bg(t.panel)
            .border_t_1()
            .border_color(t.border)
            .text_size(Tokens::SMALL)
            .text_color(t.muted)
            .child(if count == 1 {
                "1 item".to_owned()
            } else {
                format!("{count} items")
            })
            .child(if self.browser.selected().is_some() {
                "1 selected"
            } else {
                "0 selected"
            })
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .children(if self.refresh.is_some() {
                        Some(div().child("Checking demo files…"))
                    } else {
                        self.notice.as_ref().map(|notice| match notice {
                            Notice::Error(message) => {
                                div().text_color(t.error).child(message.clone())
                            }
                            Notice::Refreshed(count) => {
                                div().child(format!("Demo refreshed · {count} visible"))
                            }
                        })
                    }),
            )
            .child(concat!("Demo  ·  v", env!("CARGO_PKG_VERSION")))
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Tokens::new(self.browser.theme);
        div()
            .id("anova")
            .key_context("Anova")
            .on_action(cx.listener(|this, _: &ToggleTheme, window, cx| {
                this.dispatch(Command::ToggleTheme, window, cx)
            }))
            .on_action(cx.listener(|this, _: &FocusAddress, window, cx| {
                this.address.update(cx, |input, cx| input.focus(window, cx))
            }))
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
                this.search.update(cx, |input, cx| input.focus(window, cx))
            }))
            .on_action(
                cx.listener(|this, _: &FocusFiles, window, _| this.files_focus.focus(window)),
            )
            .on_action(cx.listener(|this, _: &Refresh, _, cx| this.refresh_demo(cx)))
            .flex()
            .flex_col()
            .size_full()
            .bg(t.canvas)
            .text_color(t.text)
            .text_size(Tokens::TEXT)
            .child(self.tab_bar(t))
            .child(self.navigation(t, cx))
            .child(command_bar(t))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(self.sidebar(t, cx))
                    .child(self.file_browser(t, window, cx)),
            )
            .child(self.status(t))
    }
}

fn command_bar(t: Tokens) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(Tokens::GAP)
        .px(Tokens::GUTTER)
        .h(px(42.0))
        .flex_shrink_0()
        .bg(t.panel)
        .border_b_1()
        .border_color(t.border)
        .children(["New", "Cut", "Copy", "Paste", "Delete"].map(|label| disabled(label, t)))
        .child(div().flex_1())
        .child(disabled("Layout", t))
}

fn button(id: &'static str, label: &'static str, t: Tokens) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .h(Tokens::TOOL)
        .min_w(Tokens::TOOL)
        .px(Tokens::GAP)
        .flex_shrink_0()
        .rounded(Tokens::RADIUS)
        .cursor_pointer()
        .hover(|style| style.bg(t.hover))
        .child(label)
}

fn disabled(label: &'static str, t: Tokens) -> Div {
    div()
        .flex()
        .items_center()
        .h(Tokens::TOOL)
        .px(Tokens::GAP)
        .text_color(t.disabled)
        .cursor_not_allowed()
        .child(label)
}

fn section_label(label: &'static str, t: Tokens) -> Div {
    div()
        .px(Tokens::GAP)
        .mb(px(6.0))
        .text_size(Tokens::SMALL)
        .text_color(t.muted)
        .child(label)
}

fn columns(
    name: impl IntoElement,
    date: &'static str,
    kind: &'static str,
    size: &'static str,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap(Tokens::GAP)
        .w_full()
        .h(Tokens::ROW)
        .px(Tokens::GAP)
        .child(div().flex_1().min_w_0().truncate().child(name))
        .child(div().w(px(108.0)).flex_shrink_0().truncate().child(date))
        .child(div().w(px(112.0)).flex_shrink_0().truncate().child(kind))
        .child(
            div()
                .w(px(65.0))
                .flex_shrink_0()
                .truncate()
                .text_right()
                .child(size),
        )
}
