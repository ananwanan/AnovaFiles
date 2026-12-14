use crate::{PaneId, RequestId};
use std::{path::PathBuf, sync::Arc};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Request {
    pub pane: PaneId,
    pub generation: RequestId,
    pub serial: u64,
    pub page: u32,
    pub path: PathBuf,
}
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub text: usize,
    pub cache: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            text: 2 << 20,
            cache: 128 << 20,
        }
    }
}
#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    Io(std::io::ErrorKind),
    Unsupported,
    Binary,
    Changed,
    Cancelled,
    TooLarge,
    Corrupt,
    Unavailable,
}
impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e.kind())
    }
}
#[derive(Debug, Clone)]
pub enum Content {
    Media {
        video: bool,
        playing: bool,
        elapsed_ms: u64,
    },
    Text {
        body: Arc<str>,
        lines: Arc<[usize]>,
        encoding: &'static str,
        truncated: bool,
    },
    Image {
        width: u32,
        height: u32,
        bgra: Vec<u8>,
    },
}
#[derive(Debug, Clone)]
pub struct Preview {
    pub bytes: u64,
    pub pages: Option<u32>,
    pub content: Content,
}
pub enum State {
    Idle,
    Loading,
    Ready(Preview),
    Failed(Error),
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Provider {
    Text,
    Pdf,
    Media(bool),
    Image,
}
impl Provider {
    pub fn detect(input: &[u8]) -> Self {
        if input.starts_with(b"RIFF") && input.get(8..12) == Some(b"WAVE") {
            return Self::Media(false);
        }
        if input.get(4..8) == Some(b"ftyp")
            && matches!(
                input.get(8..12),
                Some(b"isom" | b"mp41" | b"mp42" | b"avc1")
            )
        {
            return Self::Media(true);
        }
        if input.starts_with(b"%PDF-") {
            return Self::Pdf;
        }
        if input.starts_with(b"\x89PNG")
            || input.starts_with(b"\xff\xd8")
            || (input.starts_with(b"BM") && input.get(6..10) == Some(&[0; 4]))
            || (input.starts_with(b"RIFF") && input.get(8..12) == Some(b"WEBP"))
        {
            Self::Image
        } else {
            Self::Text
        }
    }
}
