use crate::{Shell, Tokens, chrome::button};
use anova_fs::archive::{ProbeError, Snapshot};
use gpui::{
    Context, ScrollStrategy, UniformListScrollHandle, Window, div, prelude::*, px, uniform_list,
};
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

#[derive(Default)]
pub struct Browser {
    pub active: bool,
    path: PathBuf,
    generation: Arc<()>,
    snapshot: Option<Arc<Snapshot>>,
    message: String,
    history: Vec<usize>,
    at: usize,
    cursor: usize,
    selected: HashSet<usize>,
    scroll: UniformListScrollHandle,
    size: bool,
    reverse: bool,
    grid: bool,
}

impl Browser {
    pub fn title(&self) -> String {
        format!(
            "ZIP · {}",
            self.path.file_name().unwrap_or_default().to_string_lossy()
        )
    }
    pub fn forward(&self) -> bool {
        !self.active && self.snapshot.is_some()
    }
    fn rows(&self) -> &[usize] {
        let Some(s) = &self.snapshot else { return &[] };
        let n = &s.nodes[self.history[self.at]];
        if self.size { &n.by_size } else { &n.children }
    }
    fn row(&self, i: usize) -> Option<usize> {
        let rows = self.rows();
        rows.get(if self.reverse {
            rows.len().checked_sub(i + 1)?
        } else {
            i
        })
        .copied()
    }
    fn reset(&mut self) {
        self.cursor = 0;
        self.selected.clear();
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        if let Some(id) = self.row(0) {
            self.selected.insert(id);
        }
    }
    fn visit(&mut self, id: usize) {
        self.history.truncate(self.at + 1);
        if self.history.len() == 256 {
            self.history.remove(0);
        }
        self.history.push(id);
        self.at = self.history.len() - 1;
        self.reset();
    }
    fn action(&mut self, key: &str) {
        let len = self.rows().len();
        match key {
            "Back" if self.at > 0 => self.at -= 1,
            "Back" => {
                self.active = false;
                return;
            }
            "Forward" if self.at + 1 < self.history.len() => self.at += 1,
            "Up" if self.snapshot.is_none() || self.history[self.at] == 0 => {
                self.active = false;
                return;
            }
            "Up" => {
                if let Some(s) = &self.snapshot {
                    self.visit(s.nodes[self.history[self.at]].parent)
                }
                return;
            }
            "Enter" => {
                if let Some(id) = self.row(self.cursor)
                    && self
                        .snapshot
                        .as_ref()
                        .is_some_and(|s| s.nodes[id].directory)
                {
                    self.visit(id)
                }
                return;
            }
            "All" => {
                self.selected = self.rows().iter().copied().collect();
                return;
            }
            "View" => {
                self.grid = !self.grid;
            }
            "Name" | "Size" => {
                let size = key == "Size";
                self.reverse = self.size == size && !self.reverse;
                self.size = size;
            }
            "Left" | "Right" | "Previous" | "Next" if len > 0 => {
                let step = if self.grid && matches!(key, "Previous" | "Next") {
                    3
                } else {
                    1
                };
                self.cursor = if matches!(key, "Left" | "Previous") {
                    self.cursor.saturating_sub(step)
                } else {
                    (self.cursor + step).min(len - 1)
                };
                self.selected = self.row(self.cursor).into_iter().collect();
                self.scroll.scroll_to_item(
                    self.cursor / if self.grid { 3 } else { 1 },
                    ScrollStrategy::Center,
                );
                return;
            }
            _ => return,
        }
        self.reset()
    }
}

// Limit simultaneous scans and identity checks across all tabs.
static BUSY: AtomicUsize = AtomicUsize::new(0);
struct Permit;
impl Drop for Permit {
    fn drop(&mut self) {
        BUSY.fetch_sub(1, Ordering::Release);
    }
}

impl Shell {
    pub fn browse_zip(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let generation = Arc::new(());
        let weak = Arc::downgrade(&generation);
        let (progress, rx) = async_channel::bounded(1);
        let owner = weak.clone();
        cx.spawn(async move |shell, cx| {
            while let Ok((done, total)) = rx.recv().await {
                if shell
                    .update(cx, |s, cx| {
                        if owner.ptr_eq(&Arc::downgrade(&s.zip.generation))
                            && s.zip.snapshot.is_none()
                            && s.zip.message.starts_with("Reading")
                        {
                            s.zip.message = format!("Reading ZIP · indexing {done} of {total}");
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        let mut browser = Browser {
            active: true,
            path: path.clone(),
            generation,
            message: "Reading ZIP directory…".into(),
            history: vec![0],
            grid: self.options.grid,
            ..Default::default()
        };
        std::mem::swap(&mut self.zip, &mut browser);
        cx.background_executor()
            .spawn(async move { drop(browser.snapshot) })
            .detach();
        cx.notify();
        cx.spawn(async move |shell, cx| {
            let mut snapshot: Option<Arc<Snapshot>> = None;
            let mut progress = Some(progress);
            loop {
                if weak.upgrade().is_none() {
                    break;
                }
                if BUSY
                    .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                        (n < 2).then_some(n + 1)
                    })
                    .is_err()
                {
                    cx.background_executor()
                        .timer(Duration::from_millis(50))
                        .await;
                    continue;
                }
                let permit = Permit;
                let token = weak.clone();
                let file = path.clone();
                let old = snapshot.clone();
                let tx = progress.take();
                let result = cx
                    .background_executor()
                    .spawn(async move {
                        let _permit = permit;
                        if let Some(s) = old {
                            s.validate().map(|_| s)
                        } else {
                            Snapshot::open_reporting(
                                &file,
                                || token.upgrade().is_none(),
                                |done, total| {
                                    if let Some(tx) = &tx {
                                        let _ = tx.force_send((done, total));
                                    }
                                },
                            )
                            .map(Arc::new)
                        }
                    })
                    .await;
                if weak.upgrade().is_none() {
                    break;
                }
                if snapshot.is_none() || result.is_err() {
                    let done = result.is_err();
                    snapshot = result.as_ref().ok().cloned();
                    if shell
                        .update(cx, |s, cx| {
                            if let Some(p) = s
                                .workspace
                                .tabs
                                .iter_mut()
                                .flat_map(|t| &mut t.panes)
                                .find(|p| weak.ptr_eq(&Arc::downgrade(&p.zip.generation)))
                            {
                                let z = &mut p.zip;
                                match result {
                                    Ok(data) => {
                                        z.snapshot = Some(data);
                                        z.message.clear();
                                        z.reset()
                                    }
                                    Err(e) => {
                                        z.snapshot = None;
                                        z.selected.clear();
                                        z.message = match e {
                                            ProbeError::Cancelled => "Cancelled".into(),
                                            ProbeError::SourceChanged => {
                                                "ZIP changed. Press F5 to reload.".into()
                                            }
                                            _ => format!("ZIP unavailable: {e:?} · F5 to retry"),
                                        }
                                    }
                                }
                                cx.notify();
                            }
                        })
                        .is_err()
                        || done
                    {
                        break;
                    }
                }
                cx.background_executor().timer(Duration::from_secs(2)).await;
            }
        })
        .detach();
    }

    fn zip_action(&mut self, key: &str, cx: &mut Context<Self>) {
        if key == "Reload" {
            self.browse_zip(self.zip.path.clone(), cx);
            return;
        }
        if key == "Escape" {
            if self.zip.snapshot.is_none() {
                self.zip = Browser::default()
            } else {
                self.zip.selected.clear()
            }
        } else {
            self.zip.action(key);
            if !self.zip.active && self.zip.snapshot.is_none() {
                self.zip = Browser::default()
            }
        }
        cx.notify()
    }

    pub fn zip_view(&self, w: &Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let t = Tokens::new(self.theme);
        let z = &self.zip;
        let cols = if z.grid { 3 } else { 1 };
        let count = z.rows().len();
        let mut crumbs = div().id("crumbs").flex().gap_2().overflow_x_scroll();
        crumbs = crumbs.child(
            button("disk", "Folder", t).on_click(cx.listener(|s, _, _, cx| {
                s.zip.at = 0;
                s.zip.reset();
                s.zip.active = false;
                if s.zip.snapshot.is_none() {
                    s.zip = Browser::default()
                }
                cx.notify()
            })),
        );
        if let Some(data) = &z.snapshot {
            let mut id = z.history[z.at];
            let mut chain = vec![id];
            while id != 0 {
                id = data.nodes[id].parent;
                chain.push(id)
            }
            for id in chain.into_iter().rev() {
                let label = if id == 0 {
                    format!("📦 {}", z.path.display())
                } else {
                    format!("› {}", data.nodes[id].name)
                };
                let generation = Arc::downgrade(&z.generation);
                crumbs = crumbs.child(
                    div()
                        .id(("crumb", id))
                        .flex_shrink_0()
                        .cursor_pointer()
                        .text_color(t.accent)
                        .child(label)
                        .on_click(cx.listener(move |s, _, _, cx| {
                            if generation.ptr_eq(&Arc::downgrade(&s.zip.generation))
                                && s.zip.snapshot.is_some()
                            {
                                s.zip.visit(id);
                            }
                            cx.notify()
                        })),
                );
            }
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(t.canvas)
            .text_color(t.text)
            .text_size(Tokens::TEXT)
            .track_focus(&self.files_focus)
            .key_context("Anova")
            .on_key_down(cx.listener(|s, e: &gpui::KeyDownEvent, w, cx| {
                let k = &e.keystroke;
                let m = k.modifiers;
                let key = match (m.control, m.alt, k.key.as_str()) {
                    (true, _, key @ ("t" | "w" | "tab")) => {
                        s.tab_action(
                            match key {
                                "t" => "AddTab",
                                "w" => "CloseTab",
                                _ if m.shift => "PrevTab",
                                _ => "NextTab",
                            },
                            w,
                            cx,
                        );
                        return;
                    }
                    (true, _, "a") => "All",
                    (_, true, "left") => "Back",
                    (_, true, "right") => "Forward",
                    (_, true, "up") | (_, _, "backspace") => "Up",
                    (_, _, "enter") => "Enter",
                    (_, _, "escape") => "Escape",
                    (_, _, "f5") => "Reload",
                    (_, _, "up") => "Previous",
                    (_, _, "down") => "Next",
                    (_, _, "left") => "Left",
                    (_, _, "right") => "Right",
                    _ => return,
                };
                s.zip_action(key, cx)
            }))
            .child(self.tab_bar(t, w, cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .p_2()
                    .bg(t.surface)
                    .children(
                        ["Back", "Forward", "Up", "Reload", "Name", "Size", "View"]
                            .into_iter()
                            .map(|key| {
                                button(
                                    key,
                                    if key == "View" {
                                        if z.grid { "Details" } else { "Grid" }
                                    } else {
                                        key
                                    },
                                    t,
                                )
                                .on_click(cx.listener(move |s, _, _, cx| s.zip_action(key, cx)))
                            }),
                    )
                    .child("ZIP · Read only"),
            )
            .child(crumbs)
            .when(count == 0, |d| {
                d.child(div().p_4().child(if z.message.is_empty() {
                    "Empty folder".to_string()
                } else {
                    z.message.clone()
                }))
            })
            .child(
                uniform_list(
                    "zip-list",
                    count.div_ceil(cols),
                    cx.processor(move |s, range: std::ops::Range<usize>, _, cx| {
                        range
                            .map(|r| {
                                let mut row = div().w_full().flex().h(if cols == 1 {
                                    Tokens::ROW
                                } else {
                                    px(110.)
                                });
                                let z = &s.zip;
                                if let Some(data) = &z.snapshot {
                                    for i in r * cols..(r + 1) * cols {
                                        let Some(id) = z.row(i) else { break };
                                        let node = &data.nodes[id];
                                        let mut cell = div()
                                            .id(("zip", id))
                                            .w(gpui::relative(1. / cols as f32))
                                            .overflow_hidden()
                                            .flex()
                                            .items_center()
                                            .px_2()
                                            .gap_2()
                                            .when(cols > 1, |d| d.flex_col().justify_center())
                                            .when(z.selected.contains(&id), |d| d.bg(t.selection))
                                            .hover(|d| d.bg(t.hover))
                                            .child(if node.directory { "📁" } else { "📄" })
                                            .child(
                                                div()
                                                    .when(cols > 1, |d| {
                                                        d.whitespace_nowrap().overflow_hidden()
                                                    })
                                                    .when(cols == 1, |d| d.flex_1().truncate())
                                                    .min_w_0()
                                                    .child(node.name.clone()),
                                            );
                                        if !node.directory
                                            && let Some(k) = node.ordinal
                                        {
                                            let m = &data.members[k];
                                            let ratio = if m.expanded > 0 {
                                                format!(
                                                    " · {:.0}% of original",
                                                    100. * m.compressed as f64 / m.expanded as f64
                                                )
                                            } else {
                                                String::new()
                                            };
                                            let dt = m.dos_time;
                                            let date = chrono::NaiveDate::from_ymd_opt(
                                                1980 + (dt >> 25) as i32,
                                                (dt >> 21) & 15,
                                                (dt >> 16) & 31,
                                            )
                                            .and_then(|d| {
                                                d.and_hms_opt(
                                                    (dt >> 11) & 31,
                                                    (dt >> 5) & 63,
                                                    (dt & 31) * 2,
                                                )
                                            })
                                            .map(|d| d.to_string())
                                            .unwrap_or_default();
                                            cell = cell.child(
                                                div()
                                                    .text_color(t.muted)
                                                    .text_size(Tokens::SMALL)
                                                    .child(format!(
                                                        "{} B → {} B packed{ratio}   {date}",
                                                        m.expanded, m.compressed
                                                    )),
                                            )
                                        }
                                        let token = Arc::downgrade(&z.generation);
                                        row = row.child(cell.on_click(cx.listener(
                                            move |s, e: &gpui::ClickEvent, w, cx| {
                                                if !token.ptr_eq(&Arc::downgrade(&s.zip.generation))
                                                    || s.zip.row(i) != Some(id)
                                                {
                                                    return;
                                                }
                                                s.files_focus.focus(w);
                                                let z = &mut s.zip;
                                                z.cursor = i;
                                                if !e.modifiers().control {
                                                    z.selected.clear()
                                                }
                                                if !z.selected.insert(id) {
                                                    z.selected.remove(&id);
                                                }
                                                if e.click_count() == 2 {
                                                    z.action("Enter")
                                                }
                                                cx.notify()
                                            },
                                        )))
                                    }
                                }
                                row
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .track_scroll(z.scroll.clone())
                .flex_1(),
            )
            .child(div().p_2().bg(t.panel).child(format!(
                "{count} items · {} selected · Member preview, opening and changes unavailable",
                z.selected.len()
            )))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn browser() -> Browser {
        let path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/validation/m8/catalog.zip");
        Browser {
            active: true,
            snapshot: Some(Arc::new(Snapshot::open(&path, || false).unwrap())),
            history: vec![0],
            ..Default::default()
        }
    }
    #[test]
    fn independent_history_and_read_only_members() {
        let mut first = browser();
        let second = browser();
        first.action("Enter");
        assert_eq!(first.rows().len(), 2);
        first.action("All");
        assert_eq!(first.selected.len(), 2);
        for action in ["Enter", "Delete", "Paste", "Open", "Preview"] {
            first.action(action)
        }
        assert_eq!(first.at, 1);
        assert_eq!(second.at, 0);
        first.action("Back");
        assert_eq!(first.rows().len(), 3);
        first.action("Forward");
        assert_eq!(first.rows().len(), 2);
        first.action("Up");
        first.action("Up");
        assert!(first.forward());
    }
    #[test]
    fn replacement_and_close_retire_generation() {
        let mut pane = browser();
        let first = Arc::downgrade(&pane.generation);
        pane = browser();
        assert!(first.upgrade().is_none());
        let next = Arc::downgrade(&pane.generation);
        drop(pane);
        assert!(next.upgrade().is_none());
    }
}
