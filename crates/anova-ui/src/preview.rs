use crate::i18n::tr;
use crate::{Shell, Tokens};
use anova_core::preview::*;
use anova_fs::preview::Lane;
use gpui::{
    ClipboardItem, Context, FocusHandle, MouseButton, RenderImage, ScrollHandle, ScrollStrategy,
    UniformListScrollHandle, Window, div, img, prelude::*, px, uniform_list,
};
use std::sync::Arc;

pub struct Panel {
    pub visible: bool,
    pub quick: bool,
    pub width: u16,
    pub drag: bool,
    pub focus: FocusHandle,
    lane: Option<Lane>,
    active: Option<Request>,
    serial: u64,
    member: Option<Member>,
    state: State,
    image: Option<Arc<RenderImage>>,
    playing: bool,
    zoom: f32,
    column: usize,
    pan: ScrollHandle,
    scroll: UniformListScrollHandle,
    selection: Option<(usize, usize)>,
}
struct Member {
    owner: std::sync::Weak<()>,
    node: usize,
    cancel: Arc<std::sync::atomic::AtomicBool>,
}
impl Drop for Member {
    fn drop(&mut self) {
        self.cancel
            .store(true, std::sync::atomic::Ordering::Release);
    }
}
impl Panel {
    fn publish(
        &mut self,
        result: Result<Preview, Error>,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        if let Some(old) = self.image.take() {
            cx.drop_image(old, Some(window))
        }
        if !matches!(
            &result,
            Ok(Preview {
                content: Content::Image { .. } | Content::Media { playing: true, .. },
                ..
            })
        ) {
            self.playing = false
        }
        self.state = match result {
            Ok(mut preview) => {
                if let Content::Image {
                    width,
                    height,
                    bgra,
                } = &mut preview.content
                {
                    self.image = image::RgbaImage::from_raw(*width, *height, std::mem::take(bgra))
                        .map(|pixels| Arc::new(RenderImage::new([image::Frame::new(pixels)])));
                }
                State::Ready(preview)
            }
            Err(e) => State::Failed(e),
        };
    }
    pub(super) fn start_member(
        &mut self,
        owner: std::sync::Weak<()>,
        node: usize,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) -> Arc<std::sync::atomic::AtomicBool> {
        self.clear(window, cx);
        let cancel = Arc::default();
        self.member = Some(Member {
            owner,
            node,
            cancel: Arc::clone(&cancel),
        });
        self.quick = true;
        self.focus.focus(window);
        self.state = State::Loading;
        cancel
    }
    pub(super) fn finish_member(
        &mut self,
        cancel: &Arc<std::sync::atomic::AtomicBool>,
        result: Result<Preview, Error>,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        if self
            .member
            .as_ref()
            .is_some_and(|m| Arc::ptr_eq(cancel, &m.cancel))
        {
            self.publish(result, window, cx);
            cx.notify();
        }
    }
    pub(super) fn sync_member(
        &mut self,
        owner: &Arc<()>,
        node: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        if (self.active.is_some() || self.member.is_some())
            && self.member.as_ref().is_none_or(|m| {
                !self.quick || !m.owner.ptr_eq(&Arc::downgrade(owner)) || Some(m.node) != node
            })
        {
            self.clear(window, cx);
            self.quick = false;
        }
    }
    fn clear(&mut self, w: &mut Window, cx: &mut Context<Shell>) {
        self.member = None;
        if let Some(lane) = &mut self.lane {
            lane.cancel()
        }
        if let Some(old) = self.image.take() {
            cx.drop_image(old, Some(w))
        }
        self.serial = self.serial.wrapping_add(1);
        self.selection = None;
        self.playing = false;
        self.zoom = 0.;
        self.column = 0;
        self.pan = Default::default();
        self.scroll = Default::default();
        self.active = None;
        self.state = State::Idle;
    }
    pub fn open(&self) -> bool {
        self.visible || self.quick
    }
    pub fn new(w: &mut Window, cx: &mut Context<Shell>) -> Self {
        let lane = Lane::spawn(Default::default()).ok().map(|(lane, rx)| {
            cx.spawn_in(w, async move |shell, cx| {
                while let Ok((request, result)) = rx.recv().await {
                    if !matches!(
                        cx.update(|window, cx| shell.update(cx, |s, cx| {
                            let p = &mut s.preview;
                            if p.active.as_ref() != Some(&request) {
                                return;
                            }
                            p.publish(result, window, cx);
                            cx.notify()
                        })),
                        Ok(Ok(()))
                    ) {
                        break;
                    }
                }
            })
            .detach();
            lane
        });
        Self {
            visible: false,
            quick: false,
            width: 360,
            drag: false,
            focus: cx.focus_handle(),
            lane,
            active: None,
            serial: 0,
            member: None,
            state: State::Idle,
            image: None,
            playing: false,
            zoom: 0.,
            column: 0,
            pan: Default::default(),
            scroll: Default::default(),
            selection: None,
        }
    }
    fn select(&mut self, index: usize, extend: bool) {
        let anchor = if extend {
            self.selection.map_or(index, |s| s.0)
        } else {
            index
        };
        self.selection = Some((anchor, index))
    }
    fn key(&mut self, key: &gpui::Keystroke, cx: &mut Context<Shell>) {
        if key.key == "enter"
            && (self.playing
                || matches!(
                    self.state,
                    State::Ready(Preview {
                        content: Content::Media { .. },
                        ..
                    })
                ))
            && let Some(request) = &mut self.active
        {
            self.playing = !self.playing;
            self.serial = self.serial.wrapping_add(1);
            request.serial = self.serial;
            self.state = match self
                .lane
                .as_mut()
                .ok_or(Error::Unavailable)
                .and_then(|l| l.schedule(request.clone(), self.playing))
            {
                Ok(()) => State::Loading,
                Err(e) => {
                    self.playing = false;
                    State::Failed(e)
                }
            };
            cx.notify();
            return;
        }
        if let State::Ready(Preview {
            pages: Some(count), ..
        }) = &self.state
            && let Some(request) = &mut self.active
            && matches!(key.key.as_str(), "pageup" | "pagedown")
        {
            let next = if key.key == "pageup" {
                request.page.saturating_sub(1)
            } else {
                (request.page + 1).min(count - 1)
            };
            if next != request.page {
                self.serial = self.serial.wrapping_add(1);
                request.serial = self.serial;
                request.page = next;
                self.state = match self
                    .lane
                    .as_mut()
                    .ok_or(Error::Unavailable)
                    .and_then(|l| l.submit(request.clone()))
                {
                    Ok(()) => State::Loading,
                    Err(e) => State::Failed(e),
                };
                cx.notify()
            }
            return;
        }
        match &self.state {
            State::Ready(Preview {
                content: Content::Text { body, lines, .. },
                ..
            }) => {
                if matches!(key.key.as_str(), "left" | "right") {
                    self.column = if key.key == "left" {
                        self.column.saturating_sub(8)
                    } else {
                        (self.column + 8).min(body.len())
                    };
                    cx.notify();
                    return;
                }
                let row = self.selection.map_or(0, |s| s.1);
                let next = match key.key.as_str() {
                    "c" if key.modifiers.control => {
                        if let Some((a, b)) = self.selection {
                            cx.write_to_clipboard(ClipboardItem::new_string(
                                body[lines[a.min(b)]
                                    ..lines.get(a.max(b) + 1).copied().unwrap_or(body.len())]
                                    .to_owned(),
                            ))
                        }
                        return;
                    }
                    "up" => row.saturating_sub(1),
                    "down" => row + 1,
                    "pageup" => row.saturating_sub(20),
                    "pagedown" => row + 20,
                    "home" => 0,
                    "end" => lines.len() - 1,
                    _ => return,
                }
                .min(lines.len() - 1);
                self.select(next, key.modifiers.shift);
                self.scroll.scroll_to_item(next, ScrollStrategy::Center)
            }
            _ => {
                let mut pos = self.pan.offset();
                match key.key.as_str() {
                    "0" => self.zoom = 0.,
                    "1" => self.zoom = 1.,
                    "=" | "+" => self.zoom = (self.zoom.max(1.) * 1.25).min(8.),
                    "-" => {
                        self.zoom = (if self.zoom == 0. { 1. } else { self.zoom } * 0.8).max(0.05)
                    }
                    "left" => pos.x += px(48.),
                    "right" => pos.x -= px(48.),
                    "up" => pos.y += px(48.),
                    "down" => pos.y -= px(48.),
                    _ => return,
                }
                self.pan.set_offset(pos)
            }
        }
        cx.notify()
    }
}
impl Shell {
    pub fn toggle_preview(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.modal() {
            return;
        }
        self.preview.quick = false;
        self.preview.visible = !self.preview.visible;
        if !self.preview.visible && self.preview.focus.is_focused(w) {
            self.files_focus.focus(w)
        }
        cx.notify()
    }
    pub fn preview_size(&self, w: &Window) -> f32 {
        if !self.preview.open() {
            return 0.;
        }
        let available = f32::from(w.viewport_size().width) - crate::panes::inset(w);
        (self.preview.width as f32).min(
            available
                * if self.workspace.current().panes.len() == 2 {
                    0.36
                } else {
                    0.54
                },
        )
    }
    pub fn sync_preview(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.preview.member.is_some() {
            self.preview.quick = false;
            self.preview.clear(w, cx);
        }
        if self.preview.quick
            && (!self.preview.focus.is_focused(w) || self.modal() || self.selection.count() != 1)
        {
            self.preview.quick = false;
            if !self.modal() && !self.preview.visible && self.preview.focus.is_focused(w) {
                self.files_focus.focus(w)
            }
        }
        let next = if self.preview.open() && self.pending.is_none() && !self.enumerating {
            self.selection.single().map(|entry| {
                (
                    Request {
                        pane: self.id,
                        generation: self.generation,
                        serial: self.preview.serial,
                        page: self.preview.active.as_ref().map_or(0, |r| r.page),
                        path: entry.id.0.clone(),
                    },
                    entry.kind == anova_core::EntryKind::File,
                )
            })
        } else {
            None
        };
        self.apply_preview(next, w, cx)
    }
    #[cfg(windows)]
    pub fn tool_preview(
        &mut self,
        path: Option<std::path::PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.preview.quick = path.is_some();
        let request = path.map(|path| {
            (
                Request {
                    pane: self.id,
                    generation: self.generation,
                    serial: self.preview.serial,
                    page: 0,
                    path,
                },
                true,
            )
        });
        self.apply_preview(request, w, cx)
    }
    fn apply_preview(
        &mut self,
        next: Option<(Request, bool)>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let p = &mut self.preview;
        if p.active.as_ref() == next.as_ref().map(|v| &v.0) {
            return;
        }
        p.clear(w, cx);
        if let Some((mut request, file)) = next {
            request.serial = p.serial;
            request.page = 0;
            p.active = Some(request.clone());
            p.state = if !file {
                State::Failed(Error::Unsupported)
            } else {
                match p
                    .lane
                    .as_mut()
                    .ok_or(Error::Unavailable)
                    .and_then(|lane| lane.submit(request))
                {
                    Ok(()) => State::Loading,
                    Err(e) => State::Failed(e),
                }
            }
        }
    }
    pub fn preview_panel(&self, t: Tokens, w: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = &self.preview;
        let focused = p.focus.is_focused(w);
        let mut panel = div()
            .id("preview")
            .track_focus(&p.focus)
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(t.surface)
            .border_l_1()
            .border_color(if focused { t.focus } else { t.border })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, _, w, cx| {
                    s.preview.focus.focus(w);
                    cx.notify()
                }),
            )
            .on_key_down(cx.listener(|s, e: &gpui::KeyDownEvent, w, cx| {
                if !s.modal() {
                    if e.keystroke.key == "escape"
                        || (s.preview.quick && e.keystroke.key == "space")
                    {
                        #[cfg(windows)]
                        if s.tools.active {
                            s.tool("Back to results", w, cx);
                            return;
                        }
                        s.preview.quick = false;
                        s.files_focus.focus(w);
                        cx.notify()
                    } else {
                        s.preview.key(&e.keystroke, cx)
                    }
                }
            }))
            .child(
                div()
                    .p_2()
                    .text_color(if focused { t.accent } else { t.muted })
                    .child(if p.quick {
                        tr("Quick Look   ·   Escape to return")
                    } else {
                        tr("Preview   ·   Alt+F6")
                    }),
            );
        panel = match &p.state {
            State::Idle => panel.child(tr("Select one file")),
            State::Loading => panel.child(tr("Loading…")),
            State::Failed(e) => panel.child(ui_format!(
                "Preview unavailable · {}",
                "无法预览 · {}",
                tr(&format!("{e:?}"))
            )),
            State::Ready(preview) => match &preview.content {
                Content::Media {
                    video,
                    playing,
                    elapsed_ms,
                } => {
                    let label = if *video {
                        tr("MP4 · Silent video")
                    } else {
                        tr("WAV · Audio")
                    };
                    panel
                        .child(div().p_2().child(ui_format!(
                            "{label} · {} bytes",
                            "{label} · {} 字节",
                            preview.bytes
                        )))
                        .child(div().p_2().text_color(t.accent).child(if *playing {
                            ui_format!(
                                "Playing · {elapsed_ms} ms · Enter to stop",
                                "正在播放 · {elapsed_ms} 毫秒 · 按 Enter 停止"
                            )
                        } else {
                            tr("Enter to preview up to 5 seconds").to_string()
                        }))
                }
                Content::Text {
                    body,
                    lines,
                    encoding,
                    truncated,
                } => {
                    let body = body.clone();
                    let lines = lines.clone();
                    let count = lines.len();
                    let selection = p.selection;
                    let mut header = ui_format!(
                        "{encoding} · {} bytes{}",
                        "{encoding} · {} 字节{}",
                        preview.bytes,
                        if *truncated { tr(" · Truncated") } else { "" }
                    );
                    if p.column > 0 {
                        header.push_str(&format!(" · +{} B", p.column));
                    }
                    if body.is_empty() {
                        panel.child(tr("Empty file"))
                    } else {
                        let column = p.column;
                        let rows = cx.processor(move |_, range: std::ops::Range<usize>, _, cx| {
                            range
                                .map(|i| {
                                    let line = &body
                                        [lines[i]..lines.get(i + 1).copied().unwrap_or(body.len())];
                                    let start = line.floor_char_boundary(column.min(line.len()));
                                    let end =
                                        line.floor_char_boundary((start + 1024).min(line.len()));
                                    let mut text =
                                        line[start..end].trim_end().replace('\t', "    ");
                                    if end < line.len() {
                                        text.push('…')
                                    }
                                    let selected = selection
                                        .is_some_and(|(a, b)| (a.min(b)..=a.max(b)).contains(&i));
                                    let choose =
                                        cx.listener(move |s, e: &gpui::MouseDownEvent, _, cx| {
                                            s.preview.select(i, e.modifiers.shift);
                                            cx.notify()
                                        });
                                    div()
                                        .id(("line", i))
                                        .flex()
                                        .h(px(21.))
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .when(selected, |d| d.bg(t.selection))
                                        .on_mouse_down(MouseButton::Left, choose)
                                        .child(
                                            div()
                                                .w(px(60.))
                                                .flex_shrink_0()
                                                .text_color(t.muted)
                                                .child(format!("{:>7}", i + 1)),
                                        )
                                        .child(
                                            div().font_family("Consolas").child(highlight(text, t)),
                                        )
                                })
                                .collect()
                        });
                        let list = uniform_list(("preview-lines", p.serial as usize), count, rows)
                            .track_scroll(p.scroll.clone())
                            .line_height(px(21.))
                            .flex_1()
                            .min_h_0();
                        panel
                            .child(div().px_2().text_color(t.muted).child(header))
                            .child(list)
                            .child(
                                div()
                                    .p_2()
                                    .text_color(t.muted)
                                    .child(tr("Shift+Click range   ·   Ctrl+C copy")),
                            )
                    }
                }
                Content::Image { width, height, .. } => {
                    if let (Some(count), Some(request)) = (preview.pages, &p.active) {
                        panel = panel.child(div().px_2().child(ui_format!(
                            "Page {} / {count}   ·   PgUp / PgDn",
                            "第 {} 页，共 {count} 页   ·   PgUp / PgDn",
                            request.page + 1
                        )));
                    }
                    let scale = w.scale_factor();
                    panel = panel
                        .child(div().px_2().child(ui_format!(
                            "{width} × {height} · {} bytes",
                            "{width} × {height} · {} 字节",
                            preview.bytes
                        )))
                        .child(div().p_2().text_color(t.muted).child(if p.playing {
                            tr("Silent video   ·   Enter to stop")
                        } else {
                            tr("0 Fit   1 Actual   +/− Zoom   Arrows Pan")
                        }));
                    if let Some(image) = &p.image {
                        let image = img(image.clone()).object_fit(gpui::ObjectFit::Contain);
                        if p.zoom == 0. {
                            panel.child(image.flex_1().min_h_0().w_full())
                        } else {
                            panel.child(
                                div()
                                    .id("pan")
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_scroll()
                                    .track_scroll(&p.pan)
                                    .child(
                                        image
                                            .w(px(*width as f32 * p.zoom / scale))
                                            .h(px(*height as f32 * p.zoom / scale)),
                                    ),
                            )
                        }
                    } else {
                        panel.child(tr("Invalid image"))
                    }
                }
            },
        };
        #[cfg(windows)]
        if self.tools.active {
            return div().flex().flex_1().min_h_0().child(panel);
        }
        div()
            .flex()
            .flex_shrink_0()
            .w(px(self.preview_size(w)))
            .child(
                div()
                    .id("preview-divider")
                    .w(px(6.))
                    .bg(t.border)
                    .cursor_col_resize()
                    .hover(|d| d.bg(t.accent))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|s, _, _, _| s.preview.drag = true),
                    ),
            )
            .child(panel)
    }
}

// Highlight visible slices only. Never scan a whole file during layout.
fn highlight(text: String, t: Tokens) -> gpui::StyledText {
    let mut spans = Vec::new();
    let mut pos = 0;
    while pos < text.len() {
        let rest = &text[pos..];
        let start = pos;
        let color = match rest.as_bytes()[0] {
            b'#' | b'/' if rest.starts_with('#') || rest.starts_with("//") => {
                pos = text.len();
                t.muted
            }
            b'"' | b'\'' => {
                let quote = rest.as_bytes()[0];
                pos += 1;
                while pos < text.len() {
                    let byte = text.as_bytes()[pos];
                    pos += 1;
                    if byte == quote {
                        break;
                    }
                    if byte == b'\\' && pos < text.len() {
                        pos += 1
                    }
                }
                t.accent
            }
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
                pos += rest
                    .bytes()
                    .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
                    .count();
                if !matches!(
                    &text[start..pos],
                    "fn" | "let"
                        | "mut"
                        | "pub"
                        | "use"
                        | "impl"
                        | "struct"
                        | "enum"
                        | "const"
                        | "var"
                        | "function"
                        | "class"
                        | "def"
                        | "import"
                        | "if"
                        | "else"
                        | "match"
                        | "while"
                        | "for"
                        | "return"
                        | "true"
                        | "false"
                        | "null"
                        | "async"
                        | "await"
                ) {
                    continue;
                }
                t.focus
            }
            b'0'..=b'9' => {
                pos += rest.bytes().take_while(u8::is_ascii_digit).count();
                t.accent
            }
            _ => {
                pos += rest.chars().next().map_or(1, char::len_utf8);
                continue;
            }
        };
        spans.push((
            start..pos,
            gpui::HighlightStyle {
                color: Some(color),
                ..Default::default()
            },
        ))
    }
    gpui::StyledText::new(text).with_highlights(spans)
}
