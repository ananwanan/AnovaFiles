use super::*;
use crate::i18n::tr;
impl Shell {
    pub fn tools_view(&self, window: &Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let t = Tokens::new(self.theme);
        let state = &self.tools;
        let compact = window.viewport_size().height < gpui::px(620.);
        // Reserve the tree and column gaps before abbreviating labels. Keep
        // filename suffixes readable even in the smallest supported view.
        let table_width =
            f32::from(window.viewport_size().width) * if state.tree.is_empty() { 1. } else { 0.77 };
        let column_chars = ((table_width - 64.) / 48.).clamp(6., 48.) as usize;
        let row = state.rows.get(state.index);
        let control = |label: &'static str, on: bool| {
            let enabled = match label {
                "Hide" | "Tasks" | "Back to results" => true,
                "Cancel scan" => state.running,
                "Batch Rename" => self.selection.count() > 0 && self.source.is_some(),
                "Rescan" if state.scope.is_none() => false,
                "Calculate" | "Verify" | "Manifest" | "Disk Usage" | "Find Duplicates"
                | "Rescan" => state.workers < 2 && (!state.running || state.scanning),
                _ if state.running => false,
                "By group" => state
                    .scope
                    .as_ref()
                    .is_some_and(|spec| spec.label == "Find Duplicates"),
                "Export" => !state.rows.is_empty(),
                "Copy hash" | "Copy line" => row.is_some_and(|r| !r.digest.is_empty()),
                "Copy all" => !state.rows.is_empty() && state.all.is_empty(),
                "Copy path" | "Copy size" => row.is_some(),
                "Quick Look" => row.is_some_and(|r| r.info.is_some() && !r.directory()),
                "Recycle one" => row.is_some_and(|r| r.group > 0 && r.links == 1),
                "Show folder" | "Open" => row.is_some_and(|r| r.info.is_some()),
                "Drill" => row.is_some_and(Row::directory),
                "Parent" => state.folder.is_some(),
                "Current" => self.selection.count() > 0,
                _ => true,
            };
            button(label, label, t)
                .when(compact, |d| d.h_6())
                .when(!enabled, |d| d.text_color(t.disabled).cursor_not_allowed())
                .when(enabled, |d| {
                    // GPUI dispatches one keyboard click on Enter or Space release.
                    d.tab_index(0)
                        .focus(|d| d.bg(t.focus).text_color(t.canvas))
                        .when(on, |d| d.bg(t.selection).text_color(t.accent))
                        .on_click(cx.listener(move |s, _, w, cx| s.tool(label, w, cx)))
                })
                .when(on && !enabled, |d| d.bg(t.panel))
        };
        if state.looking {
            return div()
                .size_full()
                .flex()
                .flex_col()
                .bg(t.canvas)
                .text_color(t.text)
                .child(control("Back to results", false))
                .child(self.preview_panel(t, window, cx))
                .into_any_element();
        }
        let bar = || div().flex().flex_wrap().gap_1().items_center();
        let mut root = div()
            .size_full()
            .flex()
            .flex_col()
            .p_3()
            .gap_2()
            .when(compact, |d| d.p_1().gap_1())
            .bg(t.canvas)
            .text_color(t.text)
            .text_size(Tokens::TEXT)
            .track_focus(&state.focus);
        root = root.on_key_down(cx.listener(Self::tool_key));
        root = root.child(
            bar()
                .child(div().text_size(Tokens::HEADING).child(tr("Tools")))
                .child(control("Batch Rename", false))
                .child(control("Hide", false))
                .child(control("Cancel scan", false))
                .child(control("Rescan", false))
                .child(control("Tasks", false))
                .child(
                    div()
                        .text_size(Tokens::SMALL)
                        .text_color(t.muted)
                        .child(tr("F6 results   •   Esc hide")),
                ),
        );
        root = root.child(
            bar()
                .child(control(
                    "Current",
                    state.current || self.selection.count() == 0,
                ))
                .child(control("Recursive", !state.job.shallow))
                .child(control("Hidden", state.job.hidden))
                .child(control("System", state.job.system))
                .child(div().flex_1().min_w_0().truncate().child(
                    if state.current || self.selection.count() == 0 {
                        self.history
                            .current()
                            .map(|x| x.0.display().to_string())
                            .unwrap_or_default()
                    } else {
                        ui_format!("{} selected", "已选择 {} 项", self.selection.count())
                    },
                )),
        );
        root = root.child(
            bar().children(
                ALG.into_iter()
                    .enumerate()
                    .map(|(i, a)| control(a, state.job.algorithms[i])),
            ),
        );
        let hint = if compact {
            "Digest, filter or absolute path • Clear for current scope"
        } else {
            "Expected digest, filter or absolute path (clear for current scope) • Manifest reads beside the manifest • Export to a new .csv, .json or checksum file"
        };
        root = root.child(div().truncate().text_color(t.muted).child(tr(hint)));
        root = root.child(Input::new(&state.field).small());
        root = root.child(
            bar().children(
                [
                    "Calculate",
                    "Verify",
                    "Manifest",
                    "Export",
                    "Copy hash",
                    "Copy all",
                    "Copy line",
                    "Copy path",
                    "Copy size",
                ]
                .map(|l| control(l, false)),
            ),
        );
        root = root
            .child(
                bar()
                    .child(control("Find Duplicates", false))
                    .child(control("Disk Usage", false))
                    .child(control("Open", false))
                    .child(control("Show folder", false))
                    .child(control("Recycle one", false))
                    .child(control("Quick Look", false))
                    .when(state.confirm == Some(state.index), |b| {
                        b.child(control("Confirm recycle", true))
                    }),
            )
            .child(
                div()
                    .id("tools-progress")
                    .truncate()
                    .text_color(t.accent)
                    .tooltip({
                        let text = state.status.clone();
                        move |w, cx| {
                            gpui_component::tooltip::Tooltip::new(text.clone()).build(w, cx)
                        }
                    })
                    .child(state.status.clone()),
            )
            .when(state.overwrite.is_some(), |d| {
                d.child(control("Replace output", true))
            });
        if state.scanning {
            return root
                .child(
                    div()
                        .text_color(t.muted)
                        .child(if state.partial.is_empty() {
                            tr("Reading inputs…")
                        } else {
                            tr("Partial results • active folders and recent entries")
                        }),
                )
                .child(
                    uniform_list(
                        "partial-tools",
                        state.partial.len(),
                        cx.processor(|s, range: std::ops::Range<usize>, _, _| {
                            range
                                .filter_map(|i| s.tools.partial.get(i))
                                .map(|r| {
                                    div()
                                        .h_8()
                                        .pl(gpui::px(12. * r.depth.min(12) as f32))
                                        .truncate()
                                        .child(format!(
                                            "{}  {}  {} B   {}",
                                            tr(&format!("{:?}", r.state)),
                                            detail(r),
                                            r.size,
                                            r.path.display()
                                        ))
                                })
                                .collect::<Vec<_>>()
                        }),
                    )
                    .flex_1(),
                )
                .into_any_element();
        }
        if state.rows.get(state.index).is_some_and(|r| r.group > 0) || state.bulk {
            root = root.child(
                bar()
                    .children(
                        [
                            "Keep first",
                            "Keep newest",
                            "Keep oldest",
                            "Toggle",
                            "Clear",
                            "Invert",
                        ]
                        .map(|l| control(l, false)),
                    )
                    .child(control("Review marked", false))
                    .when(state.bulk, |b| b.child(control("Confirm marked", true))),
            )
        }
        if state
            .scope
            .as_ref()
            .is_some_and(|s| s.label == "Find Duplicates")
        {
            root = root.child(
                bar()
                    .children(
                        ["Members", "Duplicate bytes", "Reclaimable", "Match rows"]
                            .map(|l| control(l, false)),
                    )
                    .when(
                        state.rows.get(state.index).is_some_and(|r| r.group > 0),
                        |d| d.child(control("Collapse", false)),
                    )
                    .when(state.visible.is_some(), |d| {
                        d.child(control("Expand all", true))
                    }),
            )
        }
        if !state.all.is_empty() {
            root = root.child(
                bar()
                    .child(control("Allocated", state.allocated))
                    .children(
                        [
                            "Drill",
                            "Parent",
                            "All sizes",
                            "Filter",
                            "Files",
                            "Folders",
                            "Extensions",
                        ]
                        .map(|l| control(l, false)),
                    )
                    .children(
                        state
                            .folder
                            .iter()
                            .flat_map(|p| {
                                p.ancestors()
                                    .take_while(|p| {
                                        state
                                            .tree
                                            .binary_search_by(|i| {
                                                state.all[*i].path.as_path().cmp(p)
                                            })
                                            .is_ok()
                                    })
                                    .take(if compact { 1 } else { 4 })
                                    .collect::<Vec<_>>()
                                    .into_iter()
                                    .rev()
                            })
                            .enumerate()
                            .map(|(i, p)| {
                                let path = p.to_owned();
                                div()
                                    .id(("crumb", i))
                                    .max_w(gpui::px(128.))
                                    .truncate()
                                    .cursor_pointer()
                                    .text_color(t.accent)
                                    .hover(|d| d.bg(t.hover))
                                    .child(format!(
                                        " / {}",
                                        p.file_name().unwrap_or(p.as_os_str()).to_string_lossy()
                                    ))
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        s.tools.jump = Some(path.clone());
                                        s.tool("Navigate", w, cx)
                                    }))
                            }),
                    ),
            );
            if state.map.total > 0 {
                root = root.child(self.storage_map(window, t, compact, cx))
            }
        }
        if !state.rows.is_empty() {
            root = root.child(
                bar().children(
                    [
                        "By name", "By size", "By date", "By path", "By group", "Reverse",
                    ]
                    .map(|l| control(l, false)),
                ),
            )
        }
        if let Some(r) = state.rows.get(state.index) {
            let modified = r
                .info
                .and_then(|s| {
                    s.modified
                        .div_euclid(10_000_000)
                        .checked_sub(11_644_473_600)
                })
                .and_then(|seconds| chrono::DateTime::from_timestamp(seconds, 0))
                .map_or_else(String::new, |date| {
                    date.format(" • %Y-%m-%d %H:%M UTC").to_string()
                });
            root = root.child(
                div()
                    .id("tool-details")
                    .bg(t.panel)
                    .p_2()
                    .max_h(gpui::px(if compact { 44. } else { 72. }))
                    .overflow_y_scroll()
                    .child(format!(
                        "{}   {}{}   {}",
                        r.path.display(),
                        detail(r),
                        modified,
                        r.digest
                    )),
            )
        }
        if state.rows.is_empty() || state.visible.as_ref().is_some_and(|v| v.is_empty()) {
            root = root.child(
                div()
                    .text_color(t.muted)
                    .p_2()
                    .child(if state.scope.is_none() {
                        tr("Choose Calculate, Find Duplicates or Disk Usage to start.")
                    } else {
                        tr("No results in this view.")
                    }),
            );
        } else {
            root = root.child(
                div()
                    .flex()
                    .px_2()
                    .text_size(Tokens::SMALL)
                    .text_color(t.muted)
                    .when(!state.tree.is_empty(), |d| {
                        d.child(div().w(gpui::relative(0.23)).child(tr("Folders")))
                    })
                    .child(result_columns(None, !state.all.is_empty(), t, column_chars)),
            );
        }
        let mut body = div().flex().flex_1().min_h_0();
        if !state.tree.is_empty() {
            body = body.child(
                uniform_list(
                    "directory-tree",
                    state.tree.len(),
                    cx.processor(move |s, range: std::ops::Range<usize>, _, cx| {
                        range
                            .filter_map(|i| {
                                let row = s.tools.all.get(*s.tools.tree.get(i)?)?;
                                let path = row.path.clone();
                                let selected = s.tools.folder.as_ref() == Some(&path)
                                    || s.tools
                                        .rows
                                        .get(s.tools.index)
                                        .is_some_and(|r| r.path == path);
                                Some(
                                    div()
                                        .id(("directory", i))
                                        .h_8()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .pl(gpui::px(6. + 12. * row.depth.min(12) as f32))
                                        .cursor_pointer()
                                        .when(selected, |d| d.bg(t.selection))
                                        .hover(|d| d.bg(t.hover))
                                        .child(format!(
                                            "› {}",
                                            path.file_name()
                                                .unwrap_or(path.as_os_str())
                                                .to_string_lossy()
                                        ))
                                        .on_click(cx.listener(move |s, _, w, cx| {
                                            s.tools.jump = Some(path.clone());
                                            s.tool("Navigate", w, cx)
                                        })),
                                )
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .w(gpui::relative(0.23))
                .h_full()
                .bg(t.panel),
            )
        }
        root.child(
            body.child(
                uniform_list(
                    "tools-results",
                    state.visible.as_ref().map_or(state.rows.len(), |v| v.len()),
                    cx.processor(move |s, range: std::ops::Range<usize>, _, cx| {
                        range
                            .filter_map(|i| {
                                let i = if let Some(view) = &s.tools.visible {
                                    *view.get(i)?
                                } else {
                                    i
                                };
                                let r = s.tools.rows.get(i)?;
                                Some(
                                    div()
                                        .id(i)
                                        .h_8()
                                        .px_2()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .hover(|d| d.bg(t.hover))
                                        .when(i == s.tools.index || s.tools.select_all, |d| {
                                            d.bg(t.selection)
                                        })
                                        .on_click(cx.listener(
                                            move |s, e: &gpui::ClickEvent, w, cx| {
                                                s.tools.focus.focus(w);
                                                s.tools.select_all = false;
                                                s.tools.bulk = false;
                                                s.tools.confirm = None;
                                                s.tools.index = i;
                                                if e.click_count() == 2
                                                    && !s.tools.all.is_empty()
                                                    && s.tools.rows[i].directory()
                                                {
                                                    s.tool("Drill", w, cx)
                                                }
                                                cx.notify()
                                            },
                                        ))
                                        .child(result_columns(
                                            Some(r),
                                            !s.tools.all.is_empty(),
                                            t,
                                            column_chars,
                                        )),
                                )
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .track_scroll(state.scroll.clone())
                .flex_1()
                .h_full(),
            ),
        )
        .into_any_element()
    }
}

// Translate only the visible rows. Keep the raw detail for clipboard and export.
pub(super) fn detail(row: &Row) -> std::borrow::Cow<'_, str> {
    let text = row.detail.as_str();
    if !crate::i18n::chinese() {
        return text.into();
    }
    if row.group > 0 && row.members > 0 {
        return format!(
            "#{} • 已验证 {} 个 • 重复 {} B • {} 个链接 • 约可释放 {} B",
            row.group,
            row.members,
            row.duplicate_bytes(),
            row.links,
            row.savings.map_or_else(|| "?".into(), |v| v.to_string())
        )
        .into();
    }
    if let Some((name, state)) = text.split_once(' ')
        && anova_core::tools::ALGORITHMS.iter().any(|a| a.0 == name)
    {
        return format!("{name} {}", tr(state)).into();
    }
    if let Some((state, reason)) = text.split_once(" • Error: ") {
        return format!("{} • 错误：{}", tr(state), tr(reason)).into();
    }
    if let Some(reason) = text.strip_prefix("Error: ") {
        return format!("错误：{}", tr(reason)).into();
    }
    if text.starts_with("Extension • ") {
        return format!("扩展名 • {} 个文件", row.files).into();
    }
    if !text.contains(" • ") {
        return tr(text).into();
    }
    // Disk-usage summaries contain counters and percentages, never paths.
    let mut result = String::with_capacity(text.len());
    for (i, field) in text.split(" • ").enumerate() {
        if i != 0 {
            result.push_str(" • ");
        }
        let (key, value) = field.split_once(' ').unwrap_or((field, ""));
        match (key, value) {
            (n, "files") => result.push_str(&format!("{n} 个文件")),
            (n, "folders") => result.push_str(&format!("{n} 个文件夹")),
            (n, "direct B") => result.push_str(&format!("直属文件 {n} B")),
            (n, "parent") => result.push_str(&format!("占上级目录 {n}")),
            (n, "scanned (logical)") => result.push_str(&format!("占扫描总量 {n}（逻辑大小）")),
            ("partial:", _) => result.push_str(&format!("{} 项不可用", row.incomplete)),
            ("scanned", n) if n.ends_with(" logical B") => {
                result.push_str(&format!("已扫描逻辑大小 {} B", row.size))
            }
            ("scanned", _) if row.allocated.is_some() => result.push_str(&format!(
                "已扫描占用空间 {} B",
                row.allocated.unwrap_or_default()
            )),
            ("drive" | "used" | "free" | "unaccounted", n) => {
                result.push_str(&format!("{} {n}", tr(key)))
            }
            _ => result.push_str(tr(field)),
        }
    }
    result.into()
}

fn result_columns(row: Option<&Row>, disk: bool, t: Tokens, column_chars: usize) -> gpui::Div {
    let mut cols = div()
        .flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .h_full()
        .gap_2();
    let fields = if let Some(r) = row {
        let name = r
            .path
            .file_name()
            .unwrap_or(r.path.as_os_str())
            .to_string_lossy();
        let status = if r.marked {
            ui_format!("[Recycle] {}", "[待回收] {}", detail(r))
        } else {
            detail(r).trim_start_matches(" • ").to_owned()
        };
        if r.state.problem() {
            cols = cols.text_color(t.error)
        }
        [
            if name.is_empty() {
                tr("(no extension)").into()
            } else {
                name.into_owned()
            },
            if r.state.problem() && r.info.is_none() {
                "—".into()
            } else {
                r.size.to_string()
            },
            if disk {
                r.allocated.map_or("?".into(), |v| v.to_string())
            } else {
                brief(&status, column_chars)
            },
            if disk {
                brief(&status, column_chars)
            } else {
                brief(&r.digest, column_chars.min(24))
            },
            path_tail(&r.path, column_chars),
        ]
    } else {
        [
            "Name",
            "Bytes",
            if disk { "Allocated" } else { "Status" },
            if disk { "Details" } else { "Checksum" },
            "Path",
        ]
        .map(|label| tr(label).to_owned())
    };
    for (value, ratio) in fields.into_iter().zip([0.2, 0.13, 0.21, 0.22, 0.2]) {
        cols = cols.child(
            div()
                .w(gpui::relative(ratio))
                .min_w_0()
                .truncate()
                .child(value),
        )
    }
    cols
}

fn brief(text: &str, n: usize) -> String {
    if text.chars().count() <= n {
        text.to_owned()
    } else {
        format!("{}…", text.chars().take(n - 1).collect::<String>())
    }
}
fn path_tail(path: &std::path::Path, cells: usize) -> String {
    let text = path.to_string_lossy();
    let mut remaining = cells.saturating_sub(2);
    let mut start = text.len();
    for (offset, c) in text.char_indices().rev() {
        let Some(space) = remaining.checked_sub(if c.is_ascii() { 1 } else { 2 }) else {
            break;
        };
        remaining = space;
        start = offset;
    }
    if start == 0 {
        text.into_owned()
    } else {
        format!("…{}", &text[start..])
    }
}

#[test]
fn narrow_columns_keep_the_unicode_suffix() {
    assert_eq!(path_tail("long-folder/照片.png".as_ref(), 10), "…照片.png");
    assert_eq!(path_tail("README".as_ref(), 12), "README");
}
