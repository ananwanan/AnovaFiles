use super::*;
use std::hash::{DefaultHasher, Hash, Hasher};

impl Shell {
    pub(super) fn storage_map(
        &self,
        window: &Window,
        t: Tokens,
        compact: bool,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let data = &self.tools.map;
        let width = f32::from(window.viewport_size().width);
        let height = if compact {
            44.
        } else {
            (f32::from(window.viewport_size().height) * 0.14).clamp(74., 170.)
        };
        let mut map = div()
            .relative()
            .w_full()
            .h(gpui::px(height))
            .flex_shrink_0()
            .bg(t.panel);
        for tile in anova_core::tools::treemap(&data.top, data.total, (width / height) as f64) {
            let fraction = tile.width * tile.height;
            let percent = format!("{:.1}%", fraction * 100.);
            let rect = div()
                .absolute()
                .left(gpui::relative(tile.x as f32))
                .top(gpui::relative(tile.y as f32))
                .w(gpui::relative(tile.width as f32))
                .h(gpui::relative(tile.height as f32))
                .border_1()
                .border_color(t.canvas)
                .overflow_hidden()
                .whitespace_nowrap()
                .p_1()
                .text_size(Tokens::SMALL);
            let Some(i) = tile.row else {
                map = map.child(rect.child(ui_format!("Other {percent}", "其他 {percent}")));
                continue;
            };
            let row = &self.tools.rows[i];
            let n = if self.tools.allocated {
                row.allocated.unwrap_or_default()
            } else {
                row.size
            };
            let tip = format!("{} • {n} B • {:.2}%", row.path.display(), 100. * fraction);
            let mut hash = DefaultHasher::new();
            row.path.hash(&mut hash);
            let color = [t.surface, t.border, t.hover, t.selection][(hash.finish() % 4) as usize];
            let name = row
                .path
                .file_name()
                .unwrap_or(row.path.as_os_str())
                .to_string_lossy();
            let label = if tile.width * (width as f64) > 104. {
                format!("{percent}  {name}")
            } else {
                percent
            };
            map = map.child(
                rect.id(("tile", i))
                    .cursor_pointer()
                    .bg(color)
                    .when(self.tools.index == i, |d| {
                        d.border_2().border_color(t.focus).bg(t.selection)
                    })
                    .hover(|d| d.bg(t.hover).border_color(t.accent))
                    .tooltip(move |w, cx| {
                        gpui_component::tooltip::Tooltip::new(tip.clone()).build(w, cx)
                    })
                    .on_click(cx.listener(move |s, e: &gpui::ClickEvent, w, cx| {
                        s.tools.index = i;
                        s.tools
                            .scroll
                            .scroll_to_item(i, gpui::ScrollStrategy::Center);
                        s.tools.focus.focus(w);
                        if e.click_count() == 2 {
                            s.tool("Drill", w, cx)
                        }
                        cx.notify()
                    }))
                    .child(label),
            );
        }
        map
    }
}
