#[derive(Clone, Copy, Default)]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}
use gpui::{Hsla, Pixels, px, rgb};

#[derive(Clone, Copy)]
pub struct Tokens {
    pub canvas: Hsla,
    pub surface: Hsla,
    pub panel: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub disabled: Hsla,
    pub border: Hsla,
    pub accent: Hsla,
    pub selection: Hsla,
    pub hover: Hsla,
    pub focus: Hsla,
    pub error: Hsla,
}

impl Tokens {
    pub const GUTTER: Pixels = px(16.0);
    pub const GAP: Pixels = px(8.0);
    pub const TEXT: Pixels = px(13.0);
    pub const SMALL: Pixels = px(12.0);
    pub const HEADING: Pixels = px(23.0);
    pub const TOOL: Pixels = px(32.0);
    pub const ROW: Pixels = px(36.0);
    pub const SCROLLBAR: Pixels = px(16.0);
    pub const RADIUS: Pixels = px(5.0);

    pub fn new(mode: ThemeMode) -> Self {
        let colors = match mode {
            ThemeMode::Dark => [
                0x151a23, 0x1c2330, 0x191f2a, 0xe9eef8, 0xaebbd0, 0x8290a4, 0x333e50, 0xa9c3ff,
                0x293f66, 0x263243, 0x88adff, 0xffafa8,
            ],
            ThemeMode::Light => [
                0xffffff, 0xf0f3f9, 0xf6f8fc, 0x192334, 0x4a586b, 0x657289, 0xd4dce8, 0x2550a5,
                0xdbe7ff, 0xe8eef8, 0x3765bf, 0x9a2820,
            ],
        };
        let [
            canvas,
            surface,
            panel,
            text,
            muted,
            disabled,
            border,
            accent,
            selection,
            hover,
            focus,
            error,
        ] = colors.map(|color| rgb(color).into());
        Self {
            canvas,
            surface,
            panel,
            text,
            muted,
            disabled,
            border,
            accent,
            selection,
            hover,
            focus,
            error,
        }
    }
}
