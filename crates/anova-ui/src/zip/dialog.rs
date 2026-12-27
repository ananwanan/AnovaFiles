use super::{Browser, Shell, Tokens, button};
use crate::i18n::tr;
use anova_core::{
    ArchiveGuard, ArchiveJob, Compression, FileEntry, FileOperation, SelectionSnapshot,
};
use gpui::{
    AppContext, Context, Entity, FocusHandle, PathPromptOptions, Window, div, prelude::*, px,
};
use gpui_component::input::{Input, InputEvent, InputState};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

pub(super) enum Prompt {
    Create {
        sources: SelectionSnapshot,
        count: usize,
        open: Option<Arc<FileEntry>>,
    },
    Extract(bool),
    Unlock,
    Volume,
    Filter,
    Message(String),
}

impl Prompt {
    fn labels(&self) -> (&'static str, &'static str) {
        match self {
            Self::Create { .. } => ("Create an archive", "Create"),
            Self::Extract(_) => ("Extract archive", "Extract"),
            Self::Unlock => ("Unlock archive", "Unlock for this view"),
            Self::Volume => ("Missing volume", "Retry"),
            Self::Filter => ("Filter this folder", "Filter"),
            Self::Message(_) => ("Archive details", "Close"),
        }
    }
}

/// One editor set per window. Replace the masked control's complete state on
/// dismissal so Undo in the next operation cannot restore a previous password.
pub(crate) struct Dialog {
    prompt: Option<Prompt>,
    focus: FocusHandle,
    path: Entity<InputState>,
    password: Entity<InputState>,
    volume: Entity<InputState>,
    level: u8,
    solid: bool,
    headers: bool,
    rar: Option<PathBuf>,
    external: bool,
    error: String,
    token: Arc<()>,
}

fn password_field(w: &mut Window, cx: &mut Context<InputState>) -> InputState {
    InputState::new(w, cx)
        .masked(true)
        .placeholder(tr("Password"))
}
// The underlying masked editor still supports clipboard commands.
fn secret_input(password: &Entity<InputState>) -> impl IntoElement + use<> {
    div()
        .capture_action(|_: &gpui_component::input::Copy, _, cx| cx.stop_propagation())
        .capture_action(|_: &gpui_component::input::Cut, _, cx| cx.stop_propagation())
        .child(Input::new(password))
}
fn rar_backend() -> Option<PathBuf> {
    std::env::var_os("ANOVA_RAR_EXE")
        .map(PathBuf::from)
        .filter(|p| {
            p.is_absolute()
                && p.file_name()
                    .is_some_and(|n| n.eq_ignore_ascii_case("rar.exe"))
        })
}
fn split_size(value: &str) -> Result<Option<u64>, &'static str> {
    if value.trim().is_empty() {
        return Ok(None);
    }
    value
        .trim()
        .parse::<u64>()
        .ok()
        .filter(|v| *v > 0)
        .and_then(|v| v.checked_mul(1 << 20))
        .map(Some)
        .ok_or("Enter a positive whole number of MiB, or leave Split empty.")
}
fn output_path(value: &str, extension: Option<&str>) -> Result<PathBuf, &'static str> {
    let p = PathBuf::from(value);
    if !p.is_absolute()
        || p.components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err("Choose an absolute path without '..'.");
    }
    if let Some(ext) = extension
        && !p.extension().is_some_and(|s| s.eq_ignore_ascii_case(ext))
    {
        return Err("The filename extension must match the selected format.");
    }
    Ok(p)
}
fn archive_guard(browser: &Browser) -> Option<ArchiveGuard> {
    let data = browser.snapshot.clone()?;
    Some(Arc::new(move || {
        data.validate()
            .map_err(|_| std::io::Error::other("Archive changed. Reopen it before continuing."))
    }))
}
impl Dialog {
    pub(crate) fn operation_error(
        &mut self,
        error: &anova_core::OperationError,
        w: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        let message = if error.source.kind() == std::io::ErrorKind::StorageFull
            || matches!(error.source.raw_os_error(), Some(39 | 112))
        {
            tr("Insufficient disk space. Check completed files and free space before trying again.")
                .into()
        } else {
            crate::i18n::file_error(error)
        };
        self.show(Prompt::Message(message), Path::new(""), w, cx)
    }
    pub(crate) fn new(w: &mut Window, cx: &mut Context<Shell>) -> Self {
        let path = cx.new(|cx| InputState::new(w, cx).placeholder(tr("Absolute path")));
        let password = cx.new(|cx| password_field(w, cx));
        let volume =
            cx.new(|cx| InputState::new(w, cx).placeholder(tr("Split size in MiB · optional")));
        for field in [&path, &password, &volume] {
            cx.subscribe_in(field, w, |s, _, e, w, cx| {
                if matches!(e, InputEvent::PressEnter { .. }) && s.archive.active() {
                    s.confirm_archive(w, cx);
                }
            })
            .detach();
        }
        Self {
            prompt: None,
            focus: cx.focus_handle(),
            path,
            password,
            volume,
            level: 5,
            solid: false,
            headers: false,
            rar: rar_backend(),
            external: false,
            error: String::new(),
            token: Arc::new(()),
        }
    }
    pub(crate) fn active(&self) -> bool {
        self.prompt.is_some()
    }
    pub(crate) fn description(&self) -> Option<(&'static str, String)> {
        let prompt = self.prompt.as_ref()?;
        let (title, action) = prompt.labels();
        let hint = match prompt {
            Prompt::Unlock => tr("Password required. Input is masked."),
            Prompt::Volume => tr("Select the first part."),
            Prompt::Extract(_) => tr("Enter the destination folder."),
            Prompt::Create { .. } => tr("Enter a destination and filename."),
            Prompt::Filter => tr("Enter part of a name."),
            Prompt::Message(message) => message,
        };
        Some((
            title,
            ui_format!(
                "{hint} {} with Enter. Escape to cancel.",
                "{hint}按 Enter {}，按 Esc 取消。",
                tr(action)
            ),
        ))
    }
    pub(crate) fn close(&mut self, w: &mut Window, cx: &mut Context<Shell>) {
        self.token = Arc::new(());
        self.prompt = None;
        self.password
            .update(cx, |state, cx| *state = password_field(w, cx));
        self.error.clear();
        cx.notify();
    }
    fn set_path(&self, path: &Path, w: &mut Window, cx: &mut Context<Shell>) {
        // Never silently substitute a lossy pathname for the operation target.
        self.path.update(cx, |state, cx| {
            state.set_value(path.to_str().unwrap_or_default().to_owned(), w, cx)
        });
    }
    pub(super) fn show(
        &mut self,
        prompt: Prompt,
        path: &Path,
        w: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        self.close(w, cx);
        self.level = 5;
        self.solid = false;
        self.headers = false;
        self.external = false;
        self.set_path(path, w, cx);
        self.volume.update(cx, |s, cx| s.set_value("", w, cx));
        match prompt {
            Prompt::Unlock => self.password.update(cx, |s, cx| s.focus(w, cx)),
            Prompt::Message(_) => self.focus.focus(w),
            _ => self.path.update(cx, |s, cx| s.focus(w, cx)),
        }
        self.prompt = Some(prompt);
        cx.notify()
    }
    fn create(
        &self,
        sources: SelectionSnapshot,
        cx: &Context<Shell>,
    ) -> Result<ArchiveJob, &'static str> {
        let destination = output_path(
            &self.path.read(cx).value(),
            Some(if self.external { "rar" } else { "7z" }),
        )?;
        let value = self.password.read(cx).value().to_string();
        let password = (!value.is_empty()).then_some(value);
        if self.headers && password.is_none() {
            return Err("Enter a password to encrypt filenames.");
        }
        if password
            .as_ref()
            .is_some_and(|p| p.contains('\0') || p.encode_utf16().count() > 255)
        {
            return Err("Use up to 255 UTF-16 units without a null character.");
        }
        let volume_bytes = split_size(&self.volume.read(cx).value())?;
        let rar_backend = if self.external {
            if password.is_some() || self.headers || volume_bytes.is_some() {
                return Err("Password and split options require built-in 7z creation.");
            }
            Some(
                self.rar
                    .clone()
                    .ok_or("Configure ANOVA_RAR_EXE with a licensed Rar.exe first.")?,
            )
        } else {
            None
        };
        let options = Compression {
            level: self.level,
            solid: self.solid,
            encrypt_headers: self.headers,
            volume_bytes,
            rar_backend,
        };
        Ok(ArchiveJob::Create {
            sources,
            destination,
            options,
            password,
        })
    }
}
impl Shell {
    pub(crate) fn create_archive(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let count = self.selection.count();
        if count == 0 || self.pending.is_some() || self.source.is_none() {
            self.archive.show(
                Prompt::Message(tr("Select files or folders in a loaded location first.").into()),
                Path::new(""),
                w,
                cx,
            );
            return;
        }
        let snapshot = self.selection.snapshot().checked(self.results.is_some());
        let open = self
            .selection
            .single()
            .filter(|f| f.kind == anova_core::EntryKind::File)
            .cloned();
        let mut path = self
            .history
            .current()
            .map(|l| l.0.join("Archive.7z"))
            .unwrap_or_default();
        if let Some(first) = self.selection.single() {
            let mut name = first.name.clone();
            name.push(".7z");
            path = first.id.0.with_file_name(name);
        }
        self.archive.show(
            Prompt::Create {
                sources: snapshot,
                count,
                open,
            },
            &path,
            w,
            cx,
        );
    }
    pub(super) fn extract_archive(
        &mut self,
        selected: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.zip.snapshot.is_none() || selected && self.zip.selected.is_empty() {
            return;
        }
        let mut name = self.zip.path.as_os_str().to_owned();
        name.push(".extracted");
        self.archive
            .show(Prompt::Extract(selected), Path::new(&name), w, cx);
    }
    pub(super) fn test_archive(&mut self, cx: &mut Context<Self>) {
        if let Some(guard) = archive_guard(&self.zip) {
            let job = ArchiveJob::Test {
                source: self.zip.path.clone(),
                guard,
                password: self.zip.password.clone(),
            };
            self.submit_archive("Test archive", job, cx);
        }
    }
    fn submit_archive(&mut self, label: &'static str, job: ArchiveJob, cx: &mut Context<Self>) {
        self.writes.center = true;
        self.submit(label, FileOperation::Archive(Box::new(job)), cx);
    }
    fn cancel_archive(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.archive.prompt, Some(Prompt::Unlock | Prompt::Volume)) {
            self.zip.retire(cx);
        }
        self.archive.close(w, cx);
        self.files_focus.focus(w);
    }
    fn confirm_archive(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.conflict() {
            return;
        }
        let Some(prompt) = &self.archive.prompt else {
            return;
        };
        let path = self.archive.path.read(cx).value().to_string();
        let error = match prompt {
            Prompt::Create { sources, .. } => match self.archive.create(sources.clone(), cx) {
                Ok(job) => {
                    let label = if self.archive.external {
                        "Create RAR"
                    } else {
                        "Create 7z"
                    };
                    self.submit_archive(label, job, cx);
                    None
                }
                Err(e) => Some(e),
            },
            Prompt::Extract(selected) => {
                let selected = *selected;
                match (output_path(&path, None), archive_guard(&self.zip)) {
                    (Err(e), _) => Some(e),
                    (_, None) => Some("Archive changed. Close this dialog and reload."),
                    (_, _) if selected && self.zip.selected.is_empty() => {
                        Some("The selection changed. Select the entries again.")
                    }
                    (Ok(destination), Some(guard)) => {
                        let job = ArchiveJob::Extract {
                            source: self.zip.path.clone(),
                            guard,
                            destination,
                            selected: selected.then(|| self.zip.selected.clone()),
                            password: self.zip.password.clone(),
                        };
                        self.submit_archive("Extract archive", job, cx);
                        None
                    }
                }
            }
            Prompt::Volume => match output_path(&path, None) {
                Ok(p) => {
                    self.open_archive(p, None, None, cx);
                    None
                }
                Err(e) => Some(e),
            },
            Prompt::Unlock => {
                let password = self.archive.password.read(cx).value().to_string();
                if password.is_empty()
                    || password.contains('\0')
                    || password.encode_utf16().count() > 255
                {
                    Some("Enter a password of up to 255 UTF-16 units without a null character.")
                } else {
                    self.open_archive(
                        self.zip.path.clone(),
                        self.zip.hit.clone(),
                        Some(password),
                        cx,
                    );
                    None
                }
            }
            Prompt::Filter => {
                if path.len() > 1024 {
                    Some("Filter exceeds 1024 UTF-8 bytes.")
                } else {
                    self.filter_archive(path, cx);
                    None
                }
            }
            Prompt::Message(_) => None,
        };
        if let Some(e) = error {
            self.archive.error = tr(e).into();
            cx.notify();
            return;
        }
        self.archive.close(w, cx);
        self.files_focus.focus(w);
    }
    fn choose_archive_path(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let file = matches!(self.archive.prompt, Some(Prompt::Volume));
        let create = matches!(self.archive.prompt, Some(Prompt::Create { .. }));
        let old = PathBuf::from(self.archive.path.read(cx).value().as_ref());
        let token = Arc::downgrade(&self.archive.token);
        let response = cx.prompt_for_paths(PathPromptOptions {
            files: file,
            directories: !file,
            multiple: false,
            prompt: Some(
                if file {
                    tr("Select the first volume")
                } else {
                    tr("Select a folder")
                }
                .into(),
            ),
        });
        cx.spawn_in(w, async move |shell, cx| {
            let answer = response.await;
            let _ = cx.update(|w, cx| {
                shell.update(cx, |s, cx| {
                    if token.strong_count() == 0 {
                        return;
                    }
                    match answer {
                        Ok(Ok(Some(paths))) => {
                            if let Some(mut p) = paths.into_iter().next() {
                                if create && let Some(name) = old.file_name() {
                                    p.push(name)
                                }
                                s.archive.set_path(&p, w, cx);
                            }
                        }
                        Ok(Ok(None)) => {}
                        _ => {
                            s.archive.error =
                                tr("Picker unavailable. Enter an absolute path.").into();
                            cx.notify()
                        }
                    }
                })
            });
        })
        .detach();
    }
    fn archive_option(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) {
        let d = &mut self.archive;
        d.error.clear();
        match key {
            "Cancel" => self.cancel_archive(w, cx),
            "Confirm" => self.confirm_archive(w, cx),
            "Choose" => self.choose_archive_path(w, cx),
            "Open" => {
                if let Some(Prompt::Create {
                    open: Some(entry), ..
                }) = &d.prompt
                {
                    let hit = entry.clone();
                    d.close(w, cx);
                    self.browse_archive(hit, cx);
                    self.files_focus.focus(w);
                }
            }
            "Here" => {
                if let Some(parent) = self.workspace.focused().zip.path.parent() {
                    d.set_path(parent, w, cx)
                }
            }
            "Other" => {
                let t = self.workspace.current();
                if let Some(loc) = t
                    .panes
                    .get(1 - t.side)
                    .filter(|p| !p.zip.active)
                    .and_then(|p| p.history.current())
                {
                    d.set_path(&loc.0, w, cx)
                }
            }
            "Level" => d.level = (d.level + 1) % if d.external { 6 } else { 10 },
            "Solid" => d.solid = !d.solid,
            "Headers" => d.headers = !d.headers,
            "Format" if d.rar.is_some() => {
                d.external = !d.external;
                d.level = 5;
                d.password
                    .update(cx, |state, cx| *state = password_field(w, cx));
                d.headers = false;
                d.solid = false;
                d.volume.update(cx, |s, cx| s.set_value("", w, cx));
                let mut path = PathBuf::from(d.path.read(cx).value().as_ref());
                path.set_extension(if d.external { "rar" } else { "7z" });
                d.set_path(&path, w, cx);
            }
            _ => {}
        }
        cx.notify()
    }
    pub(crate) fn archive_dialog(&self, t: Tokens, cx: &mut Context<Self>) -> gpui::AnyElement {
        let d = &self.archive;
        let mut card = div()
            .id("archive-dialog")
            .tab_group()
            .track_focus(&d.focus)
            .key_context("ArchiveDialog")
            .on_action(cx.listener(|s, _: &crate::DismissPrompt, w, cx| s.cancel_archive(w, cx)))
            .on_key_down(cx.listener(|s, e: &gpui::KeyDownEvent, w, cx| {
                if e.keystroke.key == "enter" && s.archive.focus.is_focused(w) {
                    s.confirm_archive(w, cx)
                }
            }))
            .w(px(600.))
            .max_w_full()
            .max_h_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .rounded(Tokens::RADIUS)
            .border_1()
            .border_color(t.border)
            .bg(t.panel);
        let cmd = |key: &'static str, text: &'static str| {
            button(key, text, t)
                .tab_index(0)
                .focus(|d| d.bg(t.focus).text_color(t.canvas))
                .on_click(cx.listener(move |s, _, w, cx| s.archive_option(key, w, cx)))
        };
        let Some(prompt) = &d.prompt else {
            return div().into_any_element();
        };
        let (title, action) = prompt.labels();
        card = card.child(div().text_size(Tokens::HEADING).child(tr(title)));
        match prompt {
            Prompt::Create { count, open, .. } => {
                card = card
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(ui_format!(
                                "{count} selected · {}",
                                "已选择 {count} 项 · {}",
                                if d.external { "RAR" } else { "7z" }
                            ))
                            .when(open.is_some(), |b| b.child(cmd("Open", "Open as archive")))
                            .when(d.rar.is_some(), |b| {
                                b.child(cmd(
                                    "Format",
                                    if d.external {
                                        "Switch to 7z"
                                    } else {
                                        "Switch to RAR"
                                    },
                                ))
                            }),
                    )
                    .child(tr("Destination and filename"))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(div().flex_1().child(Input::new(&d.path)))
                            .child(cmd("Choose", "Folder…")),
                    );
                let level = match (d.external, d.level) {
                    (_, 0) => tr("Store").to_string(),
                    (true, n) => format!("RAR · {n}"),
                    (false, n) => format!("LZMA2 · {n}"),
                };
                card = card.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(cmd("Level", "Change level"))
                        .child(level)
                        .child(cmd("Solid", if d.solid { "Solid ✓" } else { "Solid" })),
                );
                if d.external {
                    card = card.child(ui_format!("Using {}. Select regular files only. External creation does not accept passwords.", "使用 {}。只能选择普通文件，外部创建工具不支持密码。",
                        d.rar.as_deref().unwrap_or(Path::new("")).display()
                    ));
                } else {
                    let password = div()
                        .flex()
                        .gap_2()
                        .child(div().flex_1().child(secret_input(&d.password)))
                        .child(cmd(
                            "Headers",
                            if d.headers {
                                "Encrypt names ✓"
                            } else {
                                "Encrypt names"
                            },
                        ));
                    card = card
                        .child(Input::new(&d.volume))
                        .child(tr("Optional encryption"))
                        .child(password);
                    if d.rar.is_none() {
                        let note = tr(
                            "RAR creation requires ANOVA_RAR_EXE pointing to a licensed Rar.exe.",
                        );
                        card = card.child(
                            div()
                                .text_size(Tokens::SMALL)
                                .text_color(t.muted)
                                .child(note),
                        );
                    }
                }
            }
            Prompt::Extract(selected) => {
                let tab = self.workspace.current();
                card = card
                    .child(if *selected {
                        ui_format!(
                            "Extract {} selected items and their descendants.",
                            "解压所选的 {} 个项目及其所有子项。",
                            self.zip.selected.len()
                        )
                    } else {
                        tr("Extract all entries.").to_string()
                    })
                    .child(tr("Destination folder"))
                    .child(Input::new(&d.path))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(cmd("Choose", "Choose…"))
                            .child(cmd("Here", "Extract here"))
                            .when(
                                tab.panes.get(1 - tab.side).is_some_and(|p| {
                                    !p.zip.active && p.history.current().is_some()
                                }),
                                |b| b.child(cmd("Other", "Other pane")),
                            ),
                    )
                    .child(tr(
                        "Review conflicts in Tasks. Cancel to leave remaining files untouched.",
                    ));
            }
            Prompt::Unlock => {
                card = card
                    .child(self.zip.message.clone())
                    .child(secret_input(&d.password))
                    .child(tr("This view and its submitted jobs keep the password in memory until closed or finished."));
            }
            Prompt::Volume => {
                card = card
                    .child(self.zip.message.clone())
                    .child(tr("Put all parts together, then select the first volume."))
                    .child(Input::new(&d.path))
                    .child(cmd("Choose", "Select volume…"));
            }
            Prompt::Filter => {
                card = card
                    .child(tr("Match part of a name. Leave blank to clear."))
                    .child(Input::new(&d.path));
            }
            Prompt::Message(message) => card = card.child(message.clone()),
        }
        card = card
            .when(!d.error.is_empty(), |b| {
                b.child(div().text_color(t.error).child(d.error.clone()))
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .when(!matches!(prompt, Prompt::Message(_)), |b| {
                        b.child(cmd("Cancel", "Cancel"))
                    })
                    .child(cmd("Confirm", action).bg(t.selection)),
            );
        div()
            .size_full()
            .bg(t.canvas)
            .text_color(t.text)
            .text_size(Tokens::TEXT)
            .flex()
            .items_center()
            .justify_center()
            .p_4()
            .child(card)
            .into_any_element()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn output_and_split_validation() {
        assert_eq!(split_size(" 128 "), Ok(Some(128 << 20)));
        assert_eq!(split_size(""), Ok(None));
        for invalid in ["-1", "0", "3.1", "18446744073709551615"] {
            assert!(split_size(invalid).is_err());
        }
        let p = std::env::temp_dir().join("Example.7Z");
        assert_eq!(output_path(p.to_str().unwrap(), Some("7z")), Ok(p.clone()));
        assert!(output_path(p.to_str().unwrap(), Some("rar")).is_err());
        assert!(output_path("..\\target.7z", Some("7z")).is_err());
    }
}
