use crate::{Shell, i18n::tr};
use anova_fs::accessibility::{Bridge, FILES_ID, Region, Role};
use gpui::{Context, Focusable, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

impl Shell {
    pub(crate) fn accessibility_bridge(w: &mut Window) -> Option<Bridge> {
        let RawWindowHandle::Win32(handle) = HasWindowHandle::window_handle(&w).ok()?.as_raw()
        else {
            return None;
        };
        match Bridge::attach(handle.hwnd.get()) {
            Ok(bridge) => Some(bridge),
            Err(error) => {
                eprintln!("Windows UI Automation unavailable: {error}");
                None
            }
        }
    }

    pub(crate) fn publish_accessibility(&self, w: &Window, cx: &Context<Self>) {
        let Some(bridge) = self.accessibility.as_ref() else {
            return;
        };
        let mut regions = Vec::new();
        let mut region = |id, role, name: &str, status: String, focused| {
            regions.push(Region {
                id,
                role,
                name: name.into(),
                status,
                focused,
            });
        };
        if let Some((name, hint)) = self.dialog_description() {
            let hint = tr(hint);
            let status = self.writes.prompt_choice.map_or_else(
                || hint.to_owned(),
                |label| ui_format!("{}. {hint}", "{}。{hint}", tr(label)),
            );
            region(10, Role::Dialog, tr(name), status, true);
        } else if let Some((name, hint)) = self.archive.description() {
            region(11, Role::Dialog, tr(name), hint, true);
        } else if self.tools.active {
            region(
                12,
                Role::Group,
                tr("File tools"),
                tr("Tab to move through commands. Escape to return.").into(),
                true,
            );
        } else if self.batch.active() {
            region(
                13,
                Role::Group,
                tr("Batch rename"),
                tr("Control+Enter to apply. Escape to cancel.").into(),
                true,
            );
        } else if self.zip.active {
            region(
                14,
                Role::List,
                tr("Archive contents"),
                self.zip.title(),
                true,
            );
        } else {
            let tab = self.workspace.current();
            region(
                1,
                Role::Edit,
                tr("Address"),
                self.address.read(cx).value().to_string(),
                self.address.read(cx).focus_handle(cx).is_focused(w),
            );
            if tab.panes.len() == 1 {
                region(
                    2,
                    Role::Edit,
                    tr("Filter"),
                    self.search.read(cx).value().to_string(),
                    self.search.read(cx).focus_handle(cx).is_focused(w),
                );
            }
            if self.find.owner == Some(self.id) {
                for (i, (field, label)) in self
                    .find
                    .fields
                    .iter()
                    .zip([
                        "Filename",
                        "Search root",
                        "Extension",
                        "Minimum bytes",
                        "Maximum bytes",
                        "From date",
                        "To date",
                    ])
                    .enumerate()
                {
                    region(
                        20 + i as i32,
                        Role::Edit,
                        tr(label),
                        field.read(cx).value().to_string(),
                        field.read(cx).focus_handle(cx).is_focused(w),
                    );
                }
            }
            let cursor = self
                .selection
                .cursor
                .as_ref()
                .and_then(|e| self.view.index(e));
            let selected = cursor
                .and_then(|i| self.view.entries.get(i))
                .map(|e| e.name.to_string_lossy())
                .unwrap_or_default();
            let status = ui_format!(
                "{} items, {} selected. {}",
                "{} 个项目，已选中 {} 项。{}",
                self.view.entries.len(),
                self.selection.count(),
                if self.enumerating {
                    tr("Loading")
                } else if self.projecting {
                    tr("Updating")
                } else {
                    ""
                }
            );
            let title = tr(if self.results.is_some() {
                "Search results"
            } else if tab.panes.len() == 1 {
                "Files"
            } else if tab.side == 0 {
                "Left files"
            } else {
                "Right files"
            });
            let name = if selected.is_empty() {
                title.to_owned()
            } else {
                ui_format!("{title}, {selected}", "{title}，{selected}")
            };
            let files_focused = self.files_focus.is_focused(w);
            region(
                FILES_ID,
                Role::List,
                &name,
                status,
                files_focused && cursor.is_none(),
            );
            // Expose a virtual slice around the cursor. A bare List is announced
            // as empty by Narrator even when its description includes a count.
            const WINDOW: usize = 17;
            let count = self.view.entries.len();
            let first = cursor
                .unwrap_or_default()
                .saturating_sub(WINDOW / 2)
                .min(count.saturating_sub(WINDOW));
            for i in first..count.min(first + WINDOW) {
                let Ok(position) = i32::try_from(i + 1) else {
                    break;
                };
                let row = &self.view.entries[i];
                let selected = self.selection.contains(row);
                region(
                    -position,
                    Role::Row {
                        position,
                        count: i32::try_from(count).unwrap_or(i32::MAX),
                        selected,
                    },
                    &row.name.to_string_lossy(),
                    tr(if selected { "Selected" } else { "Not selected" }).into(),
                    files_focused && cursor == Some(i),
                );
            }
            if self.preview.open() {
                region(
                    4,
                    Role::Document,
                    tr(if self.preview.quick {
                        "Quick Look"
                    } else {
                        "Preview"
                    }),
                    selected.to_string(),
                    self.preview.focus.is_focused(w),
                );
            }
            if self.writes.center {
                region(
                    5,
                    Role::Status,
                    tr("Tasks and recovery"),
                    self.task_description(),
                    false,
                );
            }
        }
        bridge.publish(regions);
    }
}
