use crate::{Shell, Tokens};
use gpui::{AnyElement, Context, MouseButton, Window, div, prelude::*, px};
use gpui_component::{Sizable, input::Input};

pub fn inset(w: &Window) -> f32 {
    if f32::from(w.viewport_size().width) >= 1024. {
        184.
    } else {
        0.
    }
}
impl Shell {
    pub fn split(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let i = self.workspace.active;
        self.tab_menu = None;
        if self.workspace.current().panes.len() == 1 {
            let p = self.make_pane(self.saved(), w, cx);
            self.workspace.tabs[i].panes.push(p);
            self.workspace.tabs[i].side = 1;
            if let Some(l) = self
                .history
                .current()
                .cloned()
                .or_else(|| self.bookmarks.first().map(|b| b.location.clone()))
            {
                self.navigate(anova_core::Navigation::Open(l), cx)
            }
        } else {
            let tab = &mut self.workspace.tabs[i];
            if let Some(mut p) = tab.panes.pop() {
                p.suspend(cx);
                p.zip.retire(cx);
                self.editors.push([p.address, p.search]);
            }
            tab.side = 0;
            if let Some(lane) = &mut self.lanes[1] {
                lane.cancel()
            }
        }
        self.files_focus.focus(w);
        cx.notify()
    }
    pub fn other(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let tab = &mut self.workspace.tabs[self.workspace.active];
        if tab.panes.len() == 2 {
            tab.side = 1 - tab.side;
            self.files_focus.focus(w);
            cx.notify()
        }
    }
    pub fn pair(&self, t: Tokens, w: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let tab = self.workspace.current();
        let width = f32::from(w.viewport_size().width) - 8. - inset(w) - self.preview_size(w);
        let left = (width * tab.ratio).clamp(width.min(600.) / 2., width - width.min(600.) / 2.);
        let mut children = vec![];
        if inset(w) > 0. {
            children.push(self.sidebar(t, w.scale_factor(), cx).into_any_element());
        }
        for (side, p) in tab.panes.iter().enumerate() {
            if side == 1 {
                children.push(
                    div()
                        .id("divider")
                        .w(px(8.))
                        .flex_shrink_0()
                        .bg(t.border)
                        .cursor_col_resize()
                        .hover(|s| s.bg(t.accent))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|s, _, _, _| s.dragging = true),
                        )
                        .into_any_element(),
                )
            }
            children.push(
                div()
                    .id(("pane", p.id.0 as usize))
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .min_w_0()
                    .overflow_hidden()
                    .when(side == 0, |d| d.w(px(left)).flex_shrink_0())
                    .when(side == 1, |d| d.flex_1())
                    .capture_any_mouse_down(cx.listener(move |s, _, w, cx| {
                        if !s.modal() && s.workspace.current().side != side {
                            s.other(w, cx)
                        }
                    }))
                    .when(p.zip.active, |d| d.child(self.archive_pane(p, side, t, cx)))
                    .when(!p.zip.active, |d| {
                        d.child(p.navigation(self.theme, true, t, cx))
                            .child(
                                div()
                                    .px(Tokens::GUTTER)
                                    .pt(px(4.))
                                    .child(Input::new(&p.search).small()),
                            )
                            .child(p.file_browser(self, t, w, cx))
                    })
                    .into_any_element(),
            );
        }
        children
    }
}
