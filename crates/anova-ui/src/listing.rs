use std::sync::Arc;

use anova_core::{FileEntry, LoadState, Location, Navigation, SortColumn};
use chrono::{DateTime, Local, Utc};
use gpui::{
    Context, Div, ElementId, Focusable, ScrollStrategy, Stateful, Window, div, prelude::*, px,
    uniform_list,
};

use gpui_component::scroll::{Scrollbar, ScrollbarShow};

use crate::{
    ClearSelection, ExtendNext, ExtendPrevious, NextFile, OpenSelected, PreviousFile, SelectAll,
    Shell, chrome::button, theme::Tokens,
};

impl crate::Pane {
    pub fn columns(&self) -> usize {
        if self.options.grid { 3 } else { 1 }
    }
    pub fn row_height(&self) -> gpui::Pixels {
        if self.options.grid {
            px(110.)
        } else {
            Tokens::ROW
        }
    }

    pub(crate) fn file_browser(
        &self,
        shell: &Shell,
        t: Tokens,
        window: &Window,
        cx: &mut Context<Shell>,
    ) -> impl IntoElement + use<> {
        let id = self.id;
        let compact = shell.preview.open()
            || shell.workspace.current().panes.len() == 2
            || window.viewport_size().width < px(900.);
        let cols = self.columns();
        let count = self.view.entries.len().div_ceil(cols);
        let scale = window.scale_factor();
        let render_rows = cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
            let Some(pane) = this.workspace.current().panes.iter().find(|p| p.id == id) else {
                return vec![];
            };
            range
                .map(|row| {
                    let cells = (row * cols..(row + 1) * cols).filter_map(|index| {
                        Some(pane.file_row(
                            this,
                            compact,
                            pane.view.entries.get(index)?.clone(),
                            t,
                            scale,
                            cx,
                        ))
                    });
                    div().flex().w_full().h(pane.row_height()).children(cells)
                })
                .collect::<Vec<_>>()
        });
        let heading = self
            .history
            .current()
            .map(|location| {
                location
                    .0
                    .file_name()
                    .unwrap_or(location.0.as_os_str())
                    .to_string_lossy()
                    .into_owned()
            })
            .unwrap_or_else(|| "Local Files".into());
        div()
            .id(("file-browser", id.0 as usize))
            .on_drop(cx.listener(move |s, drag: &crate::commands::Drag, w, cx| {
                s.transfer_drop(id, drag, w, cx)
            }))
            .relative()
            .child(shell.drop_zone(id))
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .track_focus(&self.files_focus)
            .when(!shell.modal(), |list| list.key_context("FileList"))
            .on_action(cx.listener(|this, _: &crate::ShellMenu, w, cx| {
                let size = w.viewport_size();
                this.native_menu(gpui::point(size.width / 2., size.height / 2.), w, cx)
            }))
            .on_action(cx.listener(|this, _: &crate::CopyFiles, window, cx| {
                this.command("Copy", window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &crate::CutFiles, window, cx| {
                    this.command("Cut", window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &crate::PasteFiles, window, cx| {
                this.command("Paste", window, cx)
            }))
            .on_action(cx.listener(|this, _: &crate::RenameItem, window, cx| {
                this.command("Rename", window, cx)
            }))
            .on_action(cx.listener(|this, _: &crate::RecycleItems, window, cx| {
                this.command("Delete", window, cx)
            }))
            .on_action(cx.listener(|this, _: &crate::DestroyItems, window, cx| {
                this.command("Permanent", window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &crate::NewItem, window, cx| this.command("New", window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &PreviousFile, _, cx| this.move_selection(-1, false, cx)),
            )
            .on_action(cx.listener(|this, _: &NextFile, _, cx| this.move_selection(1, false, cx)))
            .on_action(
                cx.listener(|this, _: &ExtendPrevious, _, cx| this.move_selection(-1, true, cx)),
            )
            .on_action(cx.listener(|this, _: &ExtendNext, _, cx| this.move_selection(1, true, cx)))
            .on_action(cx.listener(|this, _: &ClearSelection, window, cx| {
                if !cx.stop_active_drag(window) {
                    this.selection.clear();
                }
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &SelectAll, _, cx| {
                let pane = this.workspace.focused_mut();
                if pane.enumerating {
                    pane.selection.select_all(&pane.view.entries)
                } else {
                    pane.selection.select_projection(&pane.view)
                }
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &OpenSelected, _, cx| {
                if let Some(entry) = this.selection.cursor.clone()
                    && this.selection.contains(&entry)
                {
                    this.open_entry(&entry, cx);
                }
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .mx(Tokens::GUTTER)
                    .h(px(if compact { 42. } else { 68. }))
                    .flex_shrink_0()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(Tokens::HEADING)
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(if self.results.is_some() {
                                "Search results".into()
                            } else {
                                heading
                            }),
                    )
                    .child(
                        button(
                            "view-mode",
                            if self.options.grid { "Details" } else { "Grid" },
                            t,
                        )
                        .on_click(cx.listener(move |s, _, w, cx| {
                            if s.id != id {
                                s.other(w, cx)
                            }
                            s.options.grid = !s.options.grid;
                            s.scroll.scroll_to_item(0, ScrollStrategy::Top);
                            cx.notify()
                        })),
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
                    .on_mouse_down(
                        gpui::MouseButton::Right,
                        cx.listener(move |s, event: &gpui::MouseDownEvent, w, cx| {
                            if s.id != id || s.modal() {
                                return;
                            }
                            s.files_focus.focus(w);
                            s.selection.clear();
                            if event.modifiers.shift {
                                s.menu(event.position, w, cx);
                            } else {
                                s.native_menu(event.position, w, cx);
                            }
                            cx.notify();
                        }),
                    )
                    .rounded(Tokens::RADIUS)
                    .border_1()
                    .border_color(
                        if shell.id == id && (compact || self.files_focus.is_focused(window)) {
                            t.focus
                        } else {
                            t.border
                        },
                    )
                    .when(!self.options.grid, |table| {
                        table.child(
                            columns(
                                compact,
                                self.results.as_ref().map(|_| "Location".to_string()),
                                self.sort_button(SortColumn::Name, "name", "Name", t, cx),
                                self.sort_button(
                                    SortColumn::Modified,
                                    "modified",
                                    "Date modified",
                                    t,
                                    cx,
                                ),
                                self.sort_button(SortColumn::Kind, "kind", "Type", t, cx),
                                self.sort_button(SortColumn::Size, "size", "Size", t, cx),
                            )
                            .flex_shrink_0()
                            .bg(t.surface)
                            .border_b_1()
                            .border_color(t.border)
                            .text_size(Tokens::SMALL)
                            .text_color(t.muted),
                        )
                    })
                    .when(count == 0, |table| {
                        table.child(
                            div()
                                .flex()
                                .flex_1()
                                .items_center()
                                .justify_center()
                                .text_color(t.muted)
                                .child(self.empty_message()),
                        )
                    })
                    .when(count > 0, |table| {
                        table.child(
                            div()
                                .relative()
                                .flex()
                                .flex_1()
                                .min_h_0()
                                .child(
                                    uniform_list("local-entries", count, render_rows)
                                        .flex_1()
                                        .min_h_0()
                                        // GPUI converts wheel lines using the list's line height.
                                        .line_height(self.row_height())
                                        .track_scroll(self.scroll.clone()),
                                )
                                .child(
                                    div()
                                        .absolute()
                                        .right_0()
                                        .top_0()
                                        .bottom_0()
                                        .w(Tokens::SCROLLBAR)
                                        .child(
                                            Scrollbar::vertical(&self.scroll)
                                                .scrollbar_show(ScrollbarShow::Always),
                                        ),
                                ),
                        )
                    }),
            )
    }

    fn sort_button(
        &self,
        column: SortColumn,
        id: &'static str,
        label: &'static str,
        t: Tokens,
        cx: &mut Context<Shell>,
    ) -> impl IntoElement + use<> {
        button(id, label, t)
            .h(Tokens::ROW)
            .w_full()
            .justify_start()
            .when(self.options.sort.column == column, |header| {
                header.gap(px(4.0)).child(if self.options.sort.descending {
                    "↓"
                } else {
                    "↑"
                })
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.options.sort.toggle(column);
                this.project(cx);
            }))
    }

    fn empty_message(&self) -> &'static str {
        if self.results.is_some() {
            return "See search status above";
        }
        if self.projecting {
            return "Updating view…";
        }
        match self.load {
            LoadState::Loading => "Loading directory…",
            LoadState::Failed(_) => "Could not load directory",
            LoadState::Partial { .. } if self.view.total == 0 => "No readable entries",
            LoadState::Ready | LoadState::Partial { .. } if self.view.total == 0 => {
                "This directory is empty"
            }
            LoadState::Ready | LoadState::Partial { .. } => "No matching files",
            LoadState::Idle => "Choose a local folder",
        }
    }

    fn file_row(
        &self,
        shell: &Shell,
        compact: bool,
        entry: Arc<FileEntry>,
        t: Tokens,
        scale: f32,
        cx: &mut Context<Shell>,
    ) -> Stateful<Div> {
        let selected = self.selection.contains(&entry);
        let right = entry.clone();
        let cut = shell.writes.clipboard.as_ref().is_some_and(|b| {
            b.mode == anova_core::ClipboardMode::Cut
                && shell.writes.clipboard_version == anova_fs::sequence()
                && b.paths.contains(&entry.id.0)
        });
        let date = entry.modified.map_or_else(
            || "—".into(),
            |time| {
                let utc: DateTime<Utc> = time.into();
                utc.with_timezone(&Local)
                    .format("%Y-%m-%d %H:%M")
                    .to_string()
            },
        );
        let size = entry.size.map_or_else(|| "—".into(), format_size);
        let icon = if entry.kind.is_directory() {
            "▣"
        } else {
            "▤"
        };
        let grid = self.options.grid;
        let visual = shell.icons.get(
            &entry.id.0,
            scale,
            if grid { 72. } else { 16. },
            grid && entry.kind == anova_core::EntryKind::File,
            Some(&self.artwork),
            icon,
        );
        let display_name = entry.name.to_string_lossy().into_owned();
        let label = div().min_w_0().truncate().child(display_name.clone());
        let cell = if grid {
            div()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .w(gpui::relative(1. / 3.))
                .h(self.row_height())
                .gap_1()
                .child(visual)
                .child(label.w_full().text_center())
        } else {
            columns(
                compact,
                self.results
                    .as_ref()
                    .and_then(|_| entry.id.0.parent())
                    .map(|p| {
                        p.file_name().map_or_else(
                            || p.display().to_string(),
                            |n| format!("{} · {}", n.to_string_lossy(), p.display()),
                        )
                    }),
                div()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap(Tokens::GAP)
                    .child(div().text_color(t.accent).child(visual))
                    .child(label),
                date,
                entry.kind.label(),
                size,
            )
        };
        cell.id(ElementId::Path(Arc::from(entry.id.0.as_path())))
            .cursor_pointer()
            .tooltip(move |w, cx| {
                gpui_component::tooltip::Tooltip::new(display_name.clone()).build(w, cx)
            })
            .on_drag(
                crate::commands::Drag(if selected {
                    self.selection.snapshot()
                } else {
                    let mut single = anova_core::SelectionState::default();
                    single.select(entry.clone(), false);
                    single.snapshot()
                }),
                |_, _, _, cx| cx.new(|_| crate::commands::DragLabel),
            )
            .border_b_1()
            .border_color(t.border)
            .when(cut, |row| row.opacity(0.5))
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    if this.modal() || this.view.index(&right).is_none() {
                        return;
                    }
                    this.files_focus.focus(window);
                    if !this.selection.contains(&right) {
                        this.selection.select(right.clone(), false)
                    }
                    if event.modifiers.shift {
                        this.menu(event.position, window, cx)
                    } else {
                        this.native_menu(event.position, window, cx)
                    };
                    cx.notify();
                }),
            )
            .when(selected, |row| row.bg(t.selection))
            .when(self.selection.cursor.as_ref() == Some(&entry), |row| {
                row.border_color(t.focus)
            })
            .when(!selected, |row| row.hover(|style| style.bg(t.hover)))
            .on_click(
                cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                    this.files_focus.focus(window);
                    let Some(index) = this.view.index(&entry) else {
                        return;
                    };
                    let modifiers = event.modifiers();
                    this.select(index, modifiers.shift, modifiers.control);
                    if event.click_count() == 2 && !modifiers.shift && !modifiers.control {
                        this.open_entry(&entry, cx);
                    }
                    cx.notify();
                }),
            )
    }
}
impl Shell {
    pub(crate) fn browse_keys(
        &mut self,
        e: &gpui::KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = &e.keystroke;
        let mods = key.modifiers;
        if mods.control || mods.alt || mods.platform || self.tab_menu.is_some() {
            return;
        }
        if self.modal() {
            self.prompt_key(&key.key, mods.shift, w, cx);
            return;
        }
        if key.key == "tab" {
            self.tab_focus(mods.shift, w, cx);
        } else if self.files_focus.is_focused(w) {
            let page = (((f32::from(w.viewport_size().height) - 310.)
                / f32::from(self.row_height()))
            .max(1.) as isize)
                * self.columns() as isize;
            let step = match key.key.as_str() {
                "home" => isize::MIN,
                "end" => isize::MAX,
                "pageup" => -page,
                "pagedown" => page,
                "left" if self.options.grid => -1,
                "right" if self.options.grid => 1,
                _ => return,
            };
            self.move_selection(step, mods.shift, cx);
            cx.stop_propagation();
            w.prevent_default();
        }
    }

    pub(crate) fn tab_focus(&mut self, reverse: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.modal() {
            self.prompt_key("tab", reverse, w, cx);
            return;
        }
        let mut stops = vec![
            self.files_focus.clone(),
            self.address.read(cx).focus_handle(cx),
        ];
        if self.workspace.current().panes.len() == 1 {
            stops.push(self.search.read(cx).focus_handle(cx));
        }
        if self.find.owner == Some(self.id) {
            stops.extend(
                self.find
                    .fields
                    .iter()
                    .map(|field| field.read(cx).focus_handle(cx)),
            );
        }
        if self.preview.open() {
            stops.push(self.preview.focus.clone());
        }
        let Some(i) = stops.iter().position(|f| f.is_focused(w)) else {
            return;
        };
        let step = if reverse { stops.len() - 1 } else { 1 };
        stops[(i + step) % stops.len()].focus(w);
        cx.stop_propagation();
        w.prevent_default();
        cx.notify();
    }

    fn select(&mut self, index: usize, extend: bool, toggle: bool) {
        let Some(entry) = self.view.entries.get(index).cloned() else {
            return;
        };
        if extend {
            let anchor = self
                .selection
                .anchor
                .as_ref()
                .and_then(|entry| self.view.index(entry))
                .unwrap_or(index);
            let pane = self.workspace.focused_mut();
            if !toggle && !pane.enumerating {
                pane.selection.select_range(&pane.view, anchor, index);
            } else {
                pane.selection.range(
                    &pane.view.entries[anchor.min(index)..=anchor.max(index)],
                    entry,
                    toggle,
                );
            }
        } else {
            self.selection.select(entry, toggle);
        }
    }

    fn move_selection(&mut self, step: isize, extend: bool, cx: &mut Context<Self>) {
        let Some(last) = self.view.entries.len().checked_sub(1) else {
            return;
        };
        let index = self
            .selection
            .cursor
            .as_ref()
            .and_then(|entry| self.view.index(entry))
            .map_or(
                if step == isize::MAX || (step < 0 && step != isize::MIN) {
                    last
                } else {
                    0
                },
                |index| index.saturating_add_signed(step).min(last),
            );
        self.select(index, extend, false);
        self.scroll
            .scroll_to_item(index / self.columns(), ScrollStrategy::Center);
        cx.notify();
    }

    fn open_entry(&mut self, entry: &Arc<FileEntry>, cx: &mut Context<Self>) {
        if entry.kind.is_directory() {
            self.navigate(Navigation::Open(Location(entry.id.0.clone())), cx);
        } else if entry.kind == anova_core::EntryKind::File {
            if crate::zip::candidate(&entry.id.0) {
                self.browse_archive(entry.clone(), cx);
                return;
            }
            self.submit(
                "Open",
                if self.results.is_some() {
                    anova_core::FileOperation::OpenHit(entry.clone())
                } else {
                    anova_core::FileOperation::Open(entry.id.0.clone())
                },
                cx,
            );
        }
    }

    pub(crate) fn status(&self, t: Tokens) -> impl IntoElement {
        let state = match &self.load {
            LoadState::Loading => Some(("Loading directory…".into(), false)),
            LoadState::Partial { count, detail } => Some((
                format!("{count} entries could not be read · {detail}"),
                true,
            )),
            LoadState::Failed(error) => Some((error.clone(), true)),
            _ if self.projecting => Some(("Updating view…".into(), false)),
            _ => self.places_notice.clone().map(|text| (text, true)),
        };
        let state = self
            .listing_notice
            .clone()
            .map(|text| (text, true))
            .or(state);
        let sizes = if self.view.sized_files == 0 && self.view.files > 0 {
            "Size unavailable".into()
        } else if self.view.sized_files < self.view.files {
            format!("{} known", format_size(self.view.bytes))
        } else {
            format_size(self.view.bytes)
        };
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
            .child(format!(
                "{} items · {} files",
                self.view.entries.len(),
                self.view.files
            ))
            .child(format!("{} selected", self.selection.count()))
            .child(sizes)
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .children(state.map(|(text, error)| {
                        div()
                            .when(error, |notice| notice.text_color(t.error))
                            .child(text)
                    })),
            )
    }
}

fn format_size(bytes: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = KIB * 1024;
    const GIB: u64 = MIB * 1024;
    let (scale, unit) = match bytes {
        GIB.. => (GIB, "GiB"),
        MIB.. => (MIB, "MiB"),
        KIB.. => (KIB, "KiB"),
        _ => return format!("{bytes} B"),
    };
    format!("{:.1} {unit}", bytes as f64 / scale as f64)
}

fn columns(
    compact: bool,
    location: Option<String>,
    name: impl IntoElement,
    date: impl IntoElement,
    kind: impl IntoElement,
    size: impl IntoElement,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap(Tokens::GAP)
        .w_full()
        .h(Tokens::ROW)
        .pl(Tokens::GAP)
        .pr(Tokens::GAP + Tokens::SCROLLBAR)
        .child(div().flex_1().min_w_0().truncate().child(name))
        .children(location.map(|l| div().flex_1().min_w_0().truncate().child(l)))
        .when(!compact, |d| {
            d.child(div().w(px(140.0)).flex_shrink_0().truncate().child(date))
                .child(div().w(px(112.0)).flex_shrink_0().truncate().child(kind))
        })
        .child(
            div()
                .w(px(75.0))
                .flex_shrink_0()
                .truncate()
                .text_right()
                .child(size),
        )
}
