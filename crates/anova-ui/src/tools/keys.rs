use super::*;
use gpui::{Focusable, KeyDownEvent, ScrollStrategy};

impl Shell {
    pub(super) fn tool_key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = &e.keystroke;
        let t = &mut self.tools;
        let editing = t.field.read(cx).focus_handle(cx).is_focused(w);
        match key.key.as_str() {
            "escape" => self.tool("Hide", w, cx),
            "j" if key.modifiers.control => self.tool("Tasks", w, cx),
            "x" if key.modifiers.alt => self.tool("Cancel scan", w, cx),
            "f6" => t.focus.focus(w),
            "f5" if !e.is_held => self.tool("Rescan", w, cx),
            _ if editing || t.running => return,
            "a" if key.modifiers.control => {
                t.select_all = true;
                t.focus.focus(w);
                cx.notify()
            }
            "c" if key.modifiers.control => {
                let action = if t.select_all {
                    "Copy selection"
                } else if t.rows.get(t.index).is_some_and(|r| !r.digest.is_empty()) {
                    "Copy hash"
                } else {
                    "Copy path"
                };
                self.tool(action, w, cx)
            }
            "enter" if t.focus.is_focused(w) && !e.is_held => {
                if let Some(r) = t.rows.get(t.index) {
                    let action = if r.directory() { "Drill" } else { "Quick Look" };
                    self.tool(action, w, cx);
                }
            }
            "up" | "down" | "home" | "end" | "pageup" | "pagedown" => {
                let view = t.visible.as_deref();
                let n = view.map_or(t.rows.len(), Vec::len);
                if n == 0 {
                    return;
                }
                let at = view
                    .and_then(|v| v.binary_search(&t.index).ok())
                    .unwrap_or(t.index);
                let pos = match key.key.as_str() {
                    "up" => at.saturating_sub(1),
                    "down" => at + 1,
                    "home" => 0,
                    "end" => n - 1,
                    "pageup" => at.saturating_sub(10),
                    _ => at + 10,
                }
                .min(n - 1);
                t.index = view.map_or(pos, |v| v[pos]);
                t.bulk = false;
                t.confirm = None;
                t.select_all = false;
                t.scroll.scroll_to_item(pos, ScrollStrategy::Center);
                t.focus.focus(w);
                cx.notify();
            }
            _ => return,
        }
        cx.stop_propagation();
    }
}
