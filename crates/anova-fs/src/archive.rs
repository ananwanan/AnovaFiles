//! Worker-side classic ZIP directory probe (PKWARE APPNOTE 4.3.12, 4.3.16).
//! Untrusted listing metadata only. Never use this as extraction authorization.
use std::io::{self, Read, Seek, SeekFrom};

const MAX_ENTRIES: usize = 32_768;
const MAX_DIRECTORY: usize = 8 << 20;
const MAX_NAME: usize = 4096;

#[derive(Debug)]
pub enum ProbeError {
    Read(io::Error),
    Invalid(&'static str),
    Unsupported(&'static str),
    Limit(&'static str),
    Cancelled,
}
impl From<io::Error> for ProbeError {
    fn from(error: io::Error) -> Self {
        Self::Read(error)
    }
}

#[derive(Debug)]
pub struct Member {
    /// Position within this snapshot, including duplicate names.
    pub ordinal: usize,
    pub raw_name: Box<[u8]>,
    pub utf8: bool,
    pub method: u16,
    pub compressed: u32,
    pub expanded: u32,
}

fn word(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}
fn long(b: &[u8], at: usize) -> u32 {
    u32::from(word(b, at)) | (u32::from(word(b, at + 2)) << 16)
}

/// Call on a worker with a single open handle. No member payload is decoded.
/// The caller must discard this entire snapshot if the source changes.
pub fn probe_zip(
    mut input: impl Read + Seek,
    mut cancelled: impl FnMut() -> bool,
) -> Result<Vec<Member>, ProbeError> {
    use ProbeError::*;
    if cancelled() {
        return Err(Cancelled);
    }
    let length = input.seek(SeekFrom::End(0))?;
    let size = length.min(22 + u64::from(u16::MAX));
    let mut tail = vec![0; size as usize];
    input.seek(SeekFrom::Start(length - size))?;
    input.read_exact(&mut tail)?;
    let mut markers = tail.windows(22).enumerate().filter(|(i, b)| {
        b.starts_with(b"PK\x05\x06") && i + 22 + usize::from(word(b, 20)) == tail.len()
    });
    let (index, end) = markers.next().ok_or(Invalid("missing end record"))?;
    if markers.next().is_some() {
        return Err(Invalid("ambiguous end record"));
    }
    if long(end, 4) != 0 || word(end, 8) != word(end, 10) {
        return Err(Unsupported("multipart"));
    }
    let count = word(end, 10);
    let bytes = long(end, 12);
    let offset = long(end, 16);
    if count == u16::MAX || bytes == u32::MAX || offset == u32::MAX {
        return Err(Unsupported("ZIP64"));
    }
    let count = usize::from(count);
    let bytes = bytes as usize;
    if count > MAX_ENTRIES || bytes > MAX_DIRECTORY {
        return Err(Limit("central directory"));
    }
    if bytes < 46 * count || u64::from(offset) + bytes as u64 != length - size + index as u64 {
        return Err(Invalid("directory extent"));
    }
    input.seek(SeekFrom::Start(u64::from(offset)))?;
    let mut data = vec![0; bytes];
    for chunk in data.chunks_mut(65536) {
        if cancelled() {
            return Err(Cancelled);
        }
        input.read_exact(chunk)?;
    }
    let mut rest = data.as_slice();
    let mut members = Vec::with_capacity(count);
    for ordinal in 0..count {
        if cancelled() {
            return Err(Cancelled);
        }
        if rest.len() < 46 || !rest.starts_with(b"PK\x01\x02") {
            return Err(Invalid("member header"));
        }
        let flags = word(rest, 8);
        if flags & 0x2041 != 0 {
            return Err(Unsupported("encryption"));
        }
        if word(rest, 34) != 0 {
            return Err(Unsupported("multipart"));
        }
        let compressed = long(rest, 20);
        let expanded = long(rest, 24);
        let local = long(rest, 42);
        if [compressed, expanded, local].contains(&u32::MAX) {
            return Err(Unsupported("ZIP64"));
        }
        if u64::from(local) + 30 + u64::from(compressed) > u64::from(offset) {
            return Err(Invalid("member extent"));
        }
        let n = usize::from(word(rest, 28));
        let total = 46 + n + usize::from(word(rest, 30)) + usize::from(word(rest, 32));
        if n == 0 || total > rest.len() {
            return Err(Invalid("member lengths"));
        }
        let name = &rest[46..46 + n];
        if n > MAX_NAME || name.split(|b| matches!(b, b'/' | b'\\')).count() > 128 {
            return Err(Limit("member path"));
        }
        let utf8 = flags & 0x800 != 0;
        if name.contains(&0) || (utf8 && std::str::from_utf8(name).is_err()) {
            return Err(Invalid("member name"));
        }
        members.push(Member {
            ordinal,
            raw_name: name.into(),
            utf8,
            method: word(rest, 10),
            compressed,
            expanded,
        });
        rest = &rest[total..];
    }
    if !rest.is_empty() {
        return Err(Invalid("unexpected directory data"));
    }
    Ok(members)
}
