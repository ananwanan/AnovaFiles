//! A multipart set is opened by deterministic sibling names only. No archive
//! metadata is used as a disk path. Keep every volume open for identity checks.
use super::*;

const MAX_PARTS: usize = 256;

pub(super) struct Set<'a, F> {
    pub parts: Vec<Part>,
    pub path: &'a Path,
    pub open: F,
}
impl<F: FnMut(&Path) -> io::Result<File>> Set<'_, F> {
    pub fn next(&mut self, seven: bool) -> Result<File, ProbeError> {
        let index = self.parts.len();
        if index >= MAX_PARTS {
            return Err(ProbeError::Limit("volume count"));
        }
        let path = if index == 0 {
            self.path.into()
        } else {
            next(self.path, index, seven)?
        };
        let file = (self.open)(&path).map_err(|e| {
            if index > 0 && e.kind() == io::ErrorKind::NotFound {
                ProbeError::MissingVolume(path.clone())
            } else {
                ProbeError::SourceUnavailable(e)
            }
        })?;
        let meta = file.metadata()?;
        if !meta.is_file() {
            return Err(ProbeError::Invalid("volume must be a regular file"));
        }
        let source = same_file::Handle::from_file(file.try_clone()?)?;
        if self.parts.iter().any(|v| v.source == source) {
            return Err(ProbeError::Invalid("duplicate volume"));
        }
        self.parts.push(Part {
            source,
            path,
            stamp: stamp(&file)?,
        });
        Ok(file)
    }

    pub fn seven(
        &mut self,
        mut file: File,
        stop: &mut impl FnMut() -> bool,
    ) -> Result<Joined, ProbeError> {
        let mut head = [0; 32];
        file.read_exact(&mut head)?;
        if crc32fast::hash(&head[12..]) != long(&head, 8) {
            return Err(ProbeError::Invalid("7z start header checksum"));
        }
        let offset =
            u64::from_le_bytes(head[12..20].try_into().map_err(|_| ProbeError::Truncated)?);
        let size = u64::from_le_bytes(head[20..28].try_into().map_err(|_| ProbeError::Truncated)?);
        if size > MAX_DIRECTORY as u64 {
            return Err(ProbeError::Limit("7z header size"));
        }
        let len = 32u64
            .checked_add(offset)
            .and_then(|n| n.checked_add(size))
            .ok_or(ProbeError::Limit("archive length"))?;
        let mut files = Vec::new();
        let mut end = 0u64;
        loop {
            if stop() {
                return Err(ProbeError::Cancelled);
            }
            let n = file.metadata()?.len();
            if n == 0 {
                return Err(ProbeError::Truncated);
            }
            let base = end;
            end = end
                .checked_add(n)
                .ok_or(ProbeError::Limit("archive length"))?;
            files.push((base, file));
            if end >= len {
                break;
            }
            file = self.next(true)?;
        }
        if end != len {
            return Err(ProbeError::Invalid("7z archive extent"));
        }
        Ok(Joined { files, len, pos: 0 })
    }
}

fn next(path: &Path, index: usize, seven: bool) -> Result<PathBuf, ProbeError> {
    if seven {
        if path.extension().and_then(|s| s.to_str()) != Some("001") {
            return Err(ProbeError::Truncated);
        }
        return Ok(path.with_extension(format!("{:03}", index + 1)));
    }
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or(ProbeError::Unsupported("volume name"))?;
    if let Some((_, num)) = stem.to_ascii_lowercase().rsplit_once(".part")
        && !num.is_empty()
        && num.len() <= 8
        && num.bytes().all(|b| b.is_ascii_digit())
    {
        let prefix = &stem[..stem.len() - num.len()];
        let numbered =
            |n: usize| path.with_file_name(format!("{prefix}{n:0w$}.rar", w = num.len()));
        if num.parse::<usize>() != Ok(1) {
            return Err(ProbeError::MissingVolume(numbered(1)));
        }
        return Ok(numbered(index + 1));
    }
    let letter = char::from(b'r' + ((index - 1) / 100) as u8);
    Ok(path.with_extension(format!("{letter}{:02}", (index - 1) % 100)))
}

/// Seekable view over binary-split .7z.001 etc. No concatenation on disk.
pub(super) struct Joined {
    files: Vec<(u64, File)>,
    len: u64,
    pos: u64,
}
impl Seek for Joined {
    fn seek(&mut self, whence: SeekFrom) -> io::Result<u64> {
        self.pos = match whence {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::Current(n) => self.pos.checked_add_signed(n),
            SeekFrom::End(n) => self.len.checked_add_signed(n),
        }
        .ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.pos)
    }
}
impl Read for Joined {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.pos >= self.len {
            return Ok(0);
        }
        let i = self.files.partition_point(|(start, _)| *start <= self.pos) - 1;
        let (start, file) = &mut self.files[i];
        file.seek(SeekFrom::Start(self.pos - *start))?;
        let n = file.read(buf)?;
        self.pos += n as u64;
        Ok(n)
    }
}

#[test]
fn sibling_volume_names() {
    for (first, next_name) in [
        ("a.part1.rar", "a.part2.rar"),
        ("a.part01.rar", "a.part02.rar"),
        ("a.Part001.rar", "a.Part002.rar"),
        ("a.rar", "a.r00"),
        ("a.7z.001", "a.7z.002"),
    ] {
        assert_eq!(
            next(Path::new(first), 1, first.ends_with("001")).unwrap(),
            Path::new(next_name)
        );
    }
}
