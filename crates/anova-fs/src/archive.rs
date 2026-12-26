//! Worker-side archive catalogs. Classic ZIP follows APPNOTE 4.3.12 and 4.3.16.
//! Untrusted listing metadata only. Never use this as extraction authorization.
use std::io::{self, Read, Seek, SeekFrom};

mod backend;
pub(crate) mod classic;
mod volumes;
pub(crate) use backend::{Input, MAX_FILE, MAX_JOB};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Zip,
    SevenZip,
    Rar4,
    Rar5,
}

#[derive(Debug)]
pub struct Details {
    pub name: String,
    pub expanded: u64,
    pub compressed: Option<u64>,
    pub method: String,
    pub encrypted: bool,
    pub modified: Option<SystemTime>,
    pub crc: Option<u32>,
}

const MAX_ENTRIES: usize = 32_768;
const MAX_DIRECTORY: usize = 8 << 20;
const MAX_NAME: usize = 4096;

#[derive(Debug)]
pub enum ProbeError {
    PasswordRequired,
    WrongPassword,
    MissingVolume(PathBuf),
    SourceChanged,
    SourceUnavailable(io::Error),
    Truncated,
    Read(io::Error),
    Invalid(&'static str),
    Unsupported(&'static str),
    Limit(&'static str),
    Cancelled,
}
impl From<io::Error> for ProbeError {
    fn from(error: io::Error) -> Self {
        if error.kind() == io::ErrorKind::UnexpectedEof {
            Self::Truncated
        } else {
            Self::Read(error)
        }
    }
}

#[derive(Debug)]
pub struct Member {
    /// Position within this snapshot, including duplicate names.
    pub ordinal: usize,
    pub raw_name: Box<[u8]>,
    pub utf8: bool,
    pub dos_time: u32,
    pub method: u16,
    pub compressed: u32,
    pub expanded: u32,
    pub crc: u32,
    pub local: u32,
    pub flags: u16,
    pub attributes: u32,
    pub directory_offset: u32,
    pub extra: bool,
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
            dos_time: long(rest, 12),
            method: word(rest, 10),
            compressed,
            expanded,
            crc: long(rest, 16),
            local,
            flags,
            attributes: long(rest, 38),
            directory_offset: offset,
            extra: word(rest, 30) != 0,
        });
        rest = &rest[total..];
    }
    if !rest.is_empty() {
        return Err(Invalid("unexpected directory data"));
    }
    Ok(members)
}

use std::{
    collections::BTreeMap,
    fs::File,
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(Default, Debug)]
pub struct Node {
    pub parent: usize,
    pub name: String,
    pub directory: bool,
    pub ordinal: Option<usize>,
    pub children: Vec<usize>,
    pub by_size: Vec<usize>,
}

pub struct Snapshot {
    pub nodes: Vec<Node>,
    pub members: Vec<Member>,
    pub format: Format,
    pub volumes: usize,
    pub details: Vec<Details>,
    parts: Vec<Part>,
}

struct Part {
    source: same_file::Handle,
    path: PathBuf,
    stamp: (u64, SystemTime),
}

fn stamp(file: &File) -> io::Result<(u64, SystemTime)> {
    let m = file.metadata()?;
    Ok((m.len(), m.modified()?))
}

impl Snapshot {
    pub fn validate(&self) -> Result<(), ProbeError> {
        use ProbeError::*;
        for part in &self.parts {
            let now = same_file::Handle::from_path(&part.path).map_err(SourceUnavailable)?;
            if now != part.source
                || stamp(part.source.as_file())? != part.stamp
                || stamp(now.as_file())? != part.stamp
            {
                return Err(SourceChanged);
            }
        }
        Ok(())
    }

    pub fn open(path: &Path, stop: impl FnMut() -> bool) -> Result<Self, ProbeError> {
        Self::open_reporting(path, stop, |_, _| {})
    }
    pub fn open_reporting(
        path: &Path,
        stop: impl FnMut() -> bool,
        report: impl FnMut(usize, usize),
    ) -> Result<Self, ProbeError> {
        Self::open_secure(path, None, stop, report)
    }

    pub fn open_secure(
        path: &Path,
        password: Option<&str>,
        mut stop: impl FnMut() -> bool,
        mut report: impl FnMut(usize, usize),
    ) -> Result<Self, ProbeError> {
        let mut input = Input::open(path, password, |p| File::open(p), &mut stop)?;
        if let Some(i) = input
            .details
            .iter()
            .position(|m| m.encrypted && m.expanded > 0)
        {
            input
                .visit(Some(i), |_, _| {
                    if stop() {
                        Err(ProbeError::Cancelled)
                    } else {
                        Ok(())
                    }
                })
                .map_err(|e| match e {
                    // RAR4 has no independent password check. A wrong key can
                    // decode to invalid tables or an impossible dictionary size.
                    // Retry without relaxing the decoder's resource limits.
                    ProbeError::Invalid(_) | ProbeError::Limit("RAR decoder")
                        if input.format == Format::Rar4 =>
                    {
                        ProbeError::WrongPassword
                    }
                    e => e,
                })?;
        }
        let mut processed = 0usize;
        let nodes = input.nodes(|| {
            if processed <= input.details.len() && processed.is_multiple_of(512) {
                report(processed, input.details.len());
            }
            processed += 1;
            stop()
        })?;
        let snapshot = Self {
            nodes,
            format: input.format,
            volumes: input.parts.len(),
            details: input.details,
            members: input.members,
            parts: input.parts,
        };
        snapshot.validate()?;
        Ok(snapshot)
    }

    /// Returns a bounded, verified payload. No member is launched or written to disk.
    pub fn preview(
        &self,
        ordinal: usize,
        password: Option<&str>,
        mut stop: impl FnMut() -> bool,
    ) -> Result<Vec<u8>, ProbeError> {
        self.validate()?;
        let m = self
            .details
            .get(ordinal)
            .ok_or(ProbeError::Invalid("member"))?;
        if m.name.ends_with('/') || m.expanded > 2 << 20 {
            return Err(ProbeError::Limit("Preview requires one file up to 2 MiB"));
        }
        let path = &self.parts.first().ok_or(ProbeError::SourceChanged)?.path;
        let mut input = Input::open(path, password, |p| File::open(p), &mut stop)?;
        self.validate()?;
        if input.parts.len() != self.parts.len()
            || input
                .parts
                .iter()
                .zip(&self.parts)
                .any(|(a, b)| a.source != b.source || a.stamp != b.stamp)
        {
            return Err(ProbeError::SourceChanged);
        }
        let mut bytes = Vec::with_capacity(m.expanded as usize);
        input.visit(Some(ordinal), |i, data| {
            if stop() {
                return Err(ProbeError::Cancelled);
            }
            if i == ordinal {
                if data.len() > (2 << 20) - bytes.len() {
                    return Err(ProbeError::Limit("preview"));
                }
                bytes.extend_from_slice(data);
            }
            Ok(())
        })?;
        self.validate()?;
        Ok(bytes)
    }
}

fn display(raw: &[u8]) -> String {
    match std::str::from_utf8(raw) {
        Ok(s)
            if !s.chars().any(|c| {
                c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
            }) =>
        {
            s.into()
        }
        _ => format!("[bytes {raw:02X?}]"),
    }
}

#[cfg(test)]
fn index(members: &[Member], stop: impl FnMut() -> bool) -> Result<Vec<Node>, ProbeError> {
    build_nodes(
        members.iter().map(|m| m.raw_name.as_ref()),
        |i| u64::from(members[i].expanded),
        stop,
    )
}

fn build_nodes<'a>(
    members: impl Iterator<Item = &'a [u8]>,
    size: impl Fn(usize) -> u64,
    mut stop: impl FnMut() -> bool,
) -> Result<Vec<Node>, ProbeError> {
    use ProbeError::*;
    let mut dirs = BTreeMap::new();
    let mut nodes = vec![Node {
        directory: true,
        ..Node::default()
    }];
    for (ordinal, raw) in members.enumerate() {
        if stop() {
            return Err(Cancelled);
        }
        if raw.contains(&b'\\') || raw.contains(&b':') {
            return Err(Invalid("unsafe member path"));
        }
        let mut parent = 0;
        let mut parts = raw
            .strip_suffix(b"/")
            .unwrap_or(raw)
            .split(|b| *b == b'/')
            .peekable();
        while let Some(part) = parts.next() {
            if matches!(part, b"" | b"." | b"..") {
                return Err(Invalid("unsafe member path"));
            }
            let last = parts.peek().is_none();
            let directory = !last || raw.ends_with(b"/");
            if directory && let Some(&id) = dirs.get(&(parent, part)) {
                parent = id;
                if last && nodes[parent].ordinal.is_none() {
                    nodes[parent].ordinal = Some(ordinal)
                }
                continue;
            }
            if nodes.len() >= 65536 {
                return Err(Limit("directory nodes"));
            }
            let id = nodes.len();
            if directory {
                dirs.insert((parent, part), id);
            }
            nodes[parent].children.push(id);
            nodes.push(Node {
                parent,
                name: display(part),
                directory,
                ordinal: last.then_some(ordinal),
                ..Node::default()
            });
            parent = id;
        }
    }
    for i in 0..nodes.len() {
        if stop() {
            return Err(Cancelled);
        }
        if nodes[i].children.is_empty() {
            continue;
        }
        let mut ids = std::mem::take(&mut nodes[i].children);
        ids.sort_unstable_by_key(|&j| (!nodes[j].directory, &nodes[j].name, j));
        let mut sizes = ids.clone();
        sizes.sort_by_key(|&j| (!nodes[j].directory, nodes[j].ordinal.map(&size)));
        nodes[i].children = ids;
        nodes[i].by_size = sizes;
    }
    Ok(nodes)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tree(names: &[&[u8]]) -> Result<Vec<Node>, ProbeError> {
        let entries: Vec<_> = names
            .iter()
            .enumerate()
            .map(|(ordinal, name)| Member {
                ordinal,
                raw_name: (*name).into(),
                utf8: false,
                dos_time: 0,
                method: 0,
                compressed: 0,
                expanded: 0,
                crc: 0,
                local: 0,
                flags: 0,
                attributes: 0,
                directory_offset: 0,
                extra: false,
            })
            .collect();
        index(&entries, || false)
    }
    #[test]
    fn merge_without_collapsing_files() {
        let nodes = tree(&[b"a/b/c", b"a/", b"a", b"a", b"empty/", b"\xff"]).unwrap();
        assert_eq!(nodes[0].children.len(), 5);
        assert_eq!(nodes[1].ordinal, Some(1));
        assert_eq!(nodes[2].ordinal, None);
        assert_eq!(nodes[3].parent, 2);
        assert_ne!(nodes[4].ordinal, nodes[5].ordinal);
        assert!(nodes[6].directory && nodes[6].children.is_empty());
        assert!(nodes[7].name.contains("FF"));
    }
    #[test]
    fn reject_ambiguous_paths() {
        for path in ["../x", "/x", "a//b", "C:x", "a/./b", r"\server\x", "a:b"] {
            assert!(tree(&[path.as_bytes()]).is_err());
        }
    }
}

#[test]
#[ignore = "run through docs/validation/m8/scale.py"]
fn catalog_scale() {
    use std::time::Instant;
    let dir = PathBuf::from(std::env::var_os("ANOVA_ZIP_SCALE").unwrap());
    for n in [100, 1000, 10000, 30000, 32768, 32769] {
        let path = dir.join(n.to_string());
        let start = Instant::now();
        let mut first = None;
        let snapshot = Snapshot::open_reporting(
            &path,
            || false,
            |_, _| {
                first.get_or_insert_with(|| start.elapsed());
            },
        );
        println!("{n} first progress {first:?}");
        let total = start.elapsed();
        if n > MAX_ENTRIES {
            assert!(matches!(snapshot, Err(ProbeError::Limit(_))));
            println!("{n} rejected {total:?}");
            continue;
        }
        let s = snapshot.unwrap();
        assert_eq!(s.members.len(), n);
        let start = Instant::now();
        let nodes = index(&s.members, || false).unwrap();
        let build = start.elapsed();
        let start = Instant::now();
        for i in 0..10000 {
            std::hint::black_box(&nodes[nodes[0].children[i % 100]].children);
        }
        let lookup = start.elapsed();
        let mut calls = 0;
        let mut cancelled = None;
        assert!(matches!(
            Snapshot::open(&path, || {
                calls += 1;
                if calls == 50 {
                    cancelled = Some(Instant::now());
                    true
                } else {
                    false
                }
            }),
            Err(ProbeError::Cancelled)
        ));
        println!(
            "{n} open {total:?} reindex {build:?} 10k lookups {lookup:?} cancel {:?}",
            cancelled.unwrap().elapsed()
        );
    }
}
