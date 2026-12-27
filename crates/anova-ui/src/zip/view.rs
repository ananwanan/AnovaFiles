use super::*;
use crate::i18n::tr;
use gpui::{ClipboardItem, KeyDownEvent};

fn description(data: &Snapshot, ordinal: usize, full: bool) -> String {
    let m = &data.details[ordinal];
    let packed = m
        .compressed
        .map(|b| {
            if m.expanded == 0 {
                ui_format!("{b} B packed", "压缩后 {b} B")
            } else {
                ui_format!(
                    "{b} B packed · {:.0}%",
                    "压缩后 {b} B · {:.0}%",
                    100. * b as f64 / m.expanded as f64
                )
            }
        })
        .unwrap_or_else(|| tr("Packed size unknown").into());
    let date = m
        .modified
        .and_then(|value| {
            let delta = value.duration_since(std::time::UNIX_EPOCH).ok()?;
            chrono::DateTime::from_timestamp(i64::try_from(delta.as_secs()).ok()?, 0)
        })
        .map(|v| v.format(" · %Y-%m-%d %H:%M UTC").to_string())
        .or_else(|| {
            let dt = data.members.get(ordinal)?.dos_time;
            let d = chrono::NaiveDate::from_ymd_opt(
                1980 + (dt >> 25) as i32,
                (dt >> 21) & 15,
                (dt >> 16) & 31,
            )?;
            let date = d.and_hms_opt((dt >> 11) & 31, (dt >> 5) & 63, (dt & 31) * 2)?;
            Some(format!(" · {date}"))
        })
        .unwrap_or_default();
    let encrypted = if m.encrypted { tr(" · Encrypted") } else { "" };
    let integrity = if full {
        m.crc
            .map(|v| format!(" · CRC32 {v:08X}"))
            .unwrap_or_else(|| tr(" · CRC unavailable").into())
    } else {
        String::new()
    };
    format!(
        "{} B · {packed} · {}{encrypted}{date}{integrity}",
        m.expanded, m.method
    )
}
impl Browser {
    fn member_path(&self, id: usize) -> Option<String> {
        let data = self.snapshot.as_ref()?;
        let mut chain = vec![];
        let mut next = id;
        while next != 0 {
            let node = data.nodes.get(next)?;
            chain.push(node.name.as_str());
            next = node.parent;
        }
        chain.reverse();
        Some(format!(
            "{}!/{path}",
            self.path.display(),
            path = chain.join("/")
        ))
    }
}
impl Shell {
    pub(crate) fn sync_archive(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let z = &self.workspace.focused().zip;
        if z.active {
            self.preview.sync_member(&z.generation, z.single(), w, cx);
        }
        if z.active
            && !self.modal()
            && let Some(prompt) = self.zip.prompt.take()
        {
            let path = self.zip.path.clone();
            self.archive.show(prompt, &path, w, cx);
        }
    }
    fn zip_action(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.modal() || !self.zip.active {
            return;
        }
        self.files_focus.focus(w);
        let z = &self.zip;
        match key {
            "Reload" => self.open_archive(z.path.clone(), z.hit.clone(), None, cx),
            "Folder" => {
                self.zip.at = 0;
                self.zip.clear_filter();
                self.zip.reset();
                self.zip.active = false;
            }
            "Escape" if z.snapshot.is_none() => self.zip.retire(cx),
            "Escape" => {
                self.zip.project = None;
                self.zip.selected = Default::default();
            }
            "All" if z.rows().len() > 512 => self.archive_projection(None, cx),
            "Enter"
                if z.single().is_some_and(|id| {
                    z.snapshot
                        .as_ref()
                        .is_some_and(|data| !data.nodes[id].directory)
                }) =>
            {
                self.archive_preview(w, cx)
            }
            "Preview" => self.archive_preview(w, cx),
            "Filter" => {
                let value = z.filter.clone();
                self.archive.show(Prompt::Filter, Path::new(&value), w, cx);
            }
            "Extract all" | "Extract selected" => {
                self.extract_archive(key == "Extract selected", w, cx)
            }
            "Test archive" => self.test_archive(cx),
            "Copy path" | "Properties" => {
                let Some(id) = z.single() else { return };
                let Some(data) = &z.snapshot else { return };
                let Some(path) = z.member_path(id) else {
                    return;
                };
                if key == "Copy path" {
                    cx.write_to_clipboard(ClipboardItem::new_string(path));
                } else {
                    let node = &data.nodes[id];
                    let details = node
                        .ordinal
                        .map(|k| description(data, k, true))
                        .unwrap_or_else(|| {
                            ui_format!(
                                "Folder · {} direct children",
                                "文件夹 · 直属项目 {} 个",
                                node.children.len()
                            )
                        });
                    let text = ui_format!(
                        "{path}\n{} · {} volume(s)\n{details}\nRun Test archive to verify data.",
                        "{path}\n{} · {} 个分卷\n{details}\n运行“测试压缩包”以验证数据。",
                        z.format(),
                        data.volumes
                    );
                    self.archive
                        .show(Prompt::Message(text), Path::new(""), w, cx);
                }
            }
            "Name" | "Size" if !z.filter.is_empty() => {
                let query = z.filter.clone();
                self.zip.action(key);
                self.filter_archive(query, cx);
            }
            _ => self.zip.action(key),
        }
        if !self.zip.active && (self.zip.password.is_some() || self.zip.snapshot.is_none()) {
            self.zip.retire(cx);
        }
        cx.notify();
    }
    fn archive_key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if self.modal() {
            return;
        }
        let k = &e.keystroke;
        let m = k.modifiers;
        let key = match (m.control, m.alt, k.key.as_str()) {
            (true, _, key @ ("t" | "w" | "tab")) => {
                self.tab_action(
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
            (true, _, "f6") => return self.other(w, cx),
            (true, _, "s") if m.shift => return self.split(w, cx),
            (true, _, "a") => "All",
            (true, _, "f") => "Filter",
            (true, true, "v") => "Test archive",
            (true, _, "c") => "Copy path",
            (true, true, "e") => "Extract all",
            (true, _, "e") => "Extract selected",
            (true, _, "j") => return self.command("Tasks", w, cx),
            (false, true, "x") => return self.task_control("Remove", w, cx),
            (false, true, "down") if m.shift => return self.task_control("Next", w, cx),
            (false, true, "up") if m.shift => return self.task_control("Previous", w, cx),
            (_, true, "enter") => "Properties",
            (_, true, "left") => "Back",
            (_, true, "right") => "Forward",
            (_, true, "up") | (_, _, "backspace") => "Up",
            (_, _, "enter") => "Enter",
            (_, _, "space") => "Preview",
            (_, _, "escape") => "Escape",
            (_, _, "f5") => "Reload",
            (_, _, "up") => "Previous",
            (_, _, "down") => "Next",
            (_, _, "left") => "Left",
            (_, _, "right") => "Right",
            _ => return,
        };
        self.zip_action(key, w, cx);
    }
    pub(crate) fn zip_view(&self, w: &Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let t = Tokens::new(self.theme);
        let dual = self.workspace.current().panes.len() == 2;
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(t.canvas)
            .text_color(t.text)
            .text_size(Tokens::TEXT)
            .key_context(if self.conflict() {
                "ConflictPrompt"
            } else {
                "ArchiveWindow"
            })
            .on_action(cx.listener(|s, _: &crate::SkipConflict, w, cx| s.command("Skip", w, cx)))
            .on_action(
                cx.listener(|s, _: &crate::KeepConflict, w, cx| s.command("Keep both", w, cx)),
            )
            .on_action(
                cx.listener(|s, _: &crate::ReplaceConflict, w, cx| s.command("Replace", w, cx)),
            )
            .on_action(
                cx.listener(|s, _: &crate::AllConflicts, w, cx| s.command("Apply to all", w, cx)),
            )
            .on_action(cx.listener(|s, _: &crate::DismissPrompt, w, cx| s.command("Cancel", w, cx)))
            .child(self.tab_bar(t, w, cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .when(!dual, |d| d.child(self.archive_pane(self, 0, t, cx)))
                    .when(dual, |d| d.children(self.pair(t, w, cx)))
                    .when(self.preview.quick, |d| {
                        d.child(self.preview_panel(t, w, cx))
                    }),
            )
            .children(self.task_center(t, cx))
            .child(self.task_panel(t, cx))
            .children(self.overlay(t, cx))
            .into_any_element()
    }

    pub(crate) fn archive_pane(
        &self,
        pane: &crate::Pane,
        side: usize,
        t: Tokens,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let owner = pane.id;
        let compact = self.workspace.current().panes.len() > 1;
        let z = &pane.zip;
        let cols = if z.grid { 3 } else { 1 };
        let count = z.rows().len();
        let origin = Arc::downgrade(&z.generation);
        let mut crumbs = div().id("crumbs").flex().gap_2().overflow_x_scroll();
        crumbs = crumbs.child(button("disk", "Folder", t).on_click(cx.listener(
            move |s, _, w, cx| {
                if origin.ptr_eq(&Arc::downgrade(&s.zip.generation)) {
                    s.zip_action("Folder", w, cx);
                }
            },
        )));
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

        let mut tools = div()
            .id(("archive-actions", owner.0 as usize))
            .flex()
            .items_center()
            .gap_1()
            .flex_wrap()
            .px_2()
            .py_1()
            .bg(t.surface);
        for key in [
            "Back",
            "Forward",
            "Up",
            "Reload",
            "Name",
            "Size",
            "View",
            "Filter",
            "Extract all",
            "Extract selected",
            "Test archive",
            "Preview",
            "Properties",
            "Copy path",
        ] {
            if z.snapshot.is_none() && !matches!(key, "Back" | "Up" | "Reload") {
                continue;
            }
            let disabled = match key {
                "Preview" => z
                    .single()
                    .is_none_or(|id| z.snapshot.as_ref().is_none_or(|s| s.nodes[id].directory)),
                "Extract selected" => z.selected.is_empty(),
                "Copy path" | "Properties" => z.single().is_none(),
                _ => false,
            };
            let label = if key == "View" {
                if z.grid { "Details" } else { "Grid" }
            } else {
                key
            };
            let origin = Arc::downgrade(&z.generation);
            tools = tools.child(
                button(key, label, t)
                    .when(disabled, |b| b.cursor_not_allowed().text_color(t.disabled))
                    .when(!disabled, |b| {
                        b.on_click(cx.listener(move |s, _, w, cx| {
                            if origin.ptr_eq(&Arc::downgrade(&s.zip.generation)) {
                                s.zip_action(key, w, cx);
                            }
                        }))
                    }),
            );
        }
        div()
            .id(("archive", owner.0 as usize))
            .size_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(t.canvas)
            .track_focus(&pane.files_focus)
            .key_context("Archive")
            .on_key_down(cx.listener(|s, e, w, cx| s.archive_key(e, w, cx)))
            .child(tools)
            .child(crumbs)
            .when(count == 0, |d| {
                d.child(div().p_4().child(if z.message.is_empty() {
                    tr("Empty folder").to_string()
                } else {
                    z.message.clone()
                }))
            })
            .child(
                uniform_list(
                    ("archive-list", pane.id.0 as usize),
                    count.div_ceil(cols),
                    cx.processor(move |s, range: std::ops::Range<usize>, _, cx| {
                        let Some(z) = s
                            .workspace
                            .current()
                            .panes
                            .get(side)
                            .filter(|p| p.id == owner)
                            .map(|p| &p.zip)
                        else {
                            return Vec::new();
                        };
                        range
                            .map(|r| {
                                let mut row = div().w_full().flex().h(if cols == 1 {
                                    Tokens::ROW
                                } else {
                                    px(110.)
                                });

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
                                            let m = &data.details[k];
                                            cell = cell.child(
                                                div()
                                                    .flex_shrink_0()
                                                    .text_color(t.muted)
                                                    .text_size(Tokens::SMALL)
                                                    .child(if cols > 1 || compact {
                                                        format!("{} B", m.expanded)
                                                    } else {
                                                        description(data, k, false)
                                                    }),
                                            );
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
                                                z.project = None;
                                                z.cursor = i;
                                                if !e.modifiers().control {
                                                    z.selected = Default::default()
                                                }
                                                if !Arc::make_mut(&mut z.selected).insert(id) {
                                                    Arc::make_mut(&mut z.selected).remove(&id);
                                                }
                                                if e.click_count() == 2 {
                                                    s.zip_action("Enter", w, cx)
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
            .child(div().p_2().bg(t.panel).truncate().child(ui_format!(
                "{} · {} volume(s) · {count} items · {} selected{}{}",
                "{} · {} 个分卷 · {count} 个项目 · 已选择 {} 项{}{}",
                z.format(),
                z.snapshot.as_ref().map_or(0, |d| d.volumes),
                z.selected.len(),
                if z.filter.is_empty() {
                    String::new()
                } else {
                    ui_format!(" · Filter {}", " · 筛选：{}", z.filter)
                },
                if z.project.is_some() {
                    tr(" · Updating…")
                } else {
                    ""
                }
            )))
            .into_any_element()
    }
}
