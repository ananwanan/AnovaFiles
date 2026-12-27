use crate::i18n::tr;
use anova_core::Navigation;
use gpui::{Context, Div, Stateful, div, prelude::*, px};
use gpui_component::{Sizable, input::Input, scroll::ScrollableElement};

use crate::{
    Shell,
    theme::{ThemeMode, Tokens},
};

impl crate::Pane {
    pub(crate) fn navigation(
        &self,
        theme: ThemeMode,
        compact: bool,
        t: Tokens,
        cx: &mut Context<Shell>,
    ) -> impl IntoElement + use<> {
        let theme_label = match theme {
            ThemeMode::Dark => "Light mode",
            ThemeMode::Light => "Dark mode",
        };
        div()
            .id(("nav", self.id.0 as usize))
            .flex()
            .items_center()
            .gap(px(if compact { 1. } else { 8. }))
            .px(px(if compact { 4. } else { 16. }))
            .h(px(52.0))
            .flex_shrink_0()
            .bg(t.surface)
            .border_b_1()
            .border_color(t.border)
            .child(self.navigation_button(
                "back",
                "←",
                self.history.target(&Navigation::Back).is_some(),
                Navigation::Back,
                t,
                cx,
            ))
            .child(self.navigation_button(
                "forward",
                "→",
                self.zip.forward() || self.history.target(&Navigation::Forward).is_some(),
                Navigation::Forward,
                t,
                cx,
            ))
            .child(self.navigation_button(
                "parent",
                "↑",
                self.parent().is_some(),
                self.parent().map_or(Navigation::Refresh, Navigation::Open),
                t,
                cx,
            ))
            .child(
                button("refresh", "↻", t).on_click(cx.listener(|this, _, _, cx| {
                    this.navigate(Navigation::Refresh, cx);
                })),
            )
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .child(Input::new(&self.address).small()),
            )
            .when(!compact, |d| {
                d.child(
                    div()
                        .w(px(185.0))
                        .flex_shrink_0()
                        .child(Input::new(&self.search).small()),
                )
                .child(button("theme", theme_label, t).on_click(cx.listener(
                    |this, _, window, cx| {
                        this.toggle_theme(window, cx);
                    },
                )))
            })
    }

    fn navigation_button(
        &self,
        id: &'static str,
        label: &'static str,
        enabled: bool,
        command: Navigation,
        t: Tokens,
        cx: &mut Context<Shell>,
    ) -> impl IntoElement + use<> {
        if enabled {
            button(id, label, t)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.navigate(command.clone(), cx);
                }))
                .into_any_element()
        } else {
            disabled(label, t).into_any_element()
        }
    }
}
impl Shell {
    pub(crate) fn sidebar(
        &self,
        t: Tokens,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id("locations")
            .flex()
            .flex_col()
            .w(px(184.0))
            .flex_shrink_0()
            .min_h_0()
            .p(Tokens::GUTTER)
            .gap(px(3.0))
            .bg(t.panel)
            .border_r_1()
            .border_color(t.border)
            .child(section_label("LOCATIONS", t))
            .children(self.bookmarks.iter().enumerate().map(|(i, bookmark)| {
                let location = bookmark.location.clone();
                let active = Some(&location) == self.history.current();
                let icon = if bookmark.drive { "▰" } else { "⌂" };
                div()
                    .id(("location", i))
                    .flex()
                    .items_center()
                    .h(Tokens::TOOL)
                    .flex_shrink_0()
                    .px(px(9.0))
                    .gap(Tokens::GAP)
                    .rounded(Tokens::RADIUS)
                    .cursor_pointer()
                    .when(active, |row| row.bg(t.selection))
                    .when(!active, |row| row.hover(|style| style.bg(t.hover)))
                    .child(div().w(px(18.0)).text_color(t.accent).child(self.icons.get(
                        &bookmark.location.0,
                        scale,
                        16.,
                        false,
                        None,
                        icon,
                    )))
                    .child(tr(&bookmark.label).to_owned())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.navigate(Navigation::Open(location.clone()), cx);
                        this.files_focus.focus(window);
                    }))
            }))
            .child(disabled("Network", t))
            .overflow_y_scrollbar()
    }
}

pub(crate) fn command_bar(
    t: Tokens,
    hidden: bool,
    dual: bool,
    cx: &mut Context<Shell>,
) -> impl IntoElement {
    div()
        .id("command-scroll")
        .overflow_x_scroll()
        .flex()
        .items_center()
        .gap(Tokens::GAP)
        .px(Tokens::GUTTER)
        .h(px(42.0))
        .flex_shrink_0()
        .bg(t.panel)
        .border_b_1()
        .border_color(t.border)
        .children(crate::commands::TOOLS.map(|label| crate::commands::command_button(label, t, cx)))
        .child(crate::commands::command_button("Archives", t, cx))
        .when(!dual, |d| {
            d.children(
                ["Create ZIP", "Extract ZIP"]
                    .map(|label| crate::commands::command_button(label, t, cx)),
            )
        })
        .when(dual, |d| {
            d.children(
                ["Copy across", "Move across"]
                    .map(|label| crate::commands::command_button(label, t, cx)),
            )
        })
        .child(div().flex_1())
        .child(
            button(
                "hidden",
                if hidden {
                    "Hide hidden files"
                } else {
                    "Show hidden files"
                },
                t,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.options.show_hidden = !this.options.show_hidden;
                this.project(cx);
            })),
        )
}

pub(crate) fn button(id: &'static str, label: &'static str, t: Tokens) -> Stateful<Div> {
    let hint = match id {
        "back" => "Back (Alt+Left)",
        "forward" => "Forward (Alt+Right)",
        "parent" => "Parent folder (Alt+Up)",
        "refresh" => "Refresh (F5)",
        "New" => "New item (Ctrl+N)",
        "Copy" => "Copy (Ctrl+C)",
        "Paste" => "Paste (Ctrl+V)",
        "Rename" => "Rename (F2)",
        "Delete" => "Move to Recycle Bin (Delete)",
        "Tasks" => "Tasks and recovery (Ctrl+J)",
        "Batch Rename" => "Batch rename (Ctrl+Alt+R)",
        "Tools" => "File tools (Ctrl+Alt+T)",
        _ => label,
    };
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
        .active(|style| style.bg(t.selection).text_color(t.accent))
        .tooltip(move |w, cx| gpui_component::tooltip::Tooltip::new(tr(hint)).build(w, cx))
        .child(tr(label))
}

fn disabled(label: &'static str, t: Tokens) -> Div {
    div()
        .flex()
        .items_center()
        .h(Tokens::TOOL)
        .px(Tokens::GAP)
        .text_color(t.disabled)
        .cursor_not_allowed()
        .child(tr(label))
}

fn section_label(label: &'static str, t: Tokens) -> Div {
    div()
        .px(Tokens::GAP)
        .mb(px(6.0))
        .text_size(Tokens::SMALL)
        .text_color(t.muted)
        .child(tr(label))
}
