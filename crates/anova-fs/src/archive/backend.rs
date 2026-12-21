//! Native archive readers emit untrusted metadata and bounded byte slices.
//! No codec receives an output path or permission to create filesystem objects.
use super::*;
use sevenz_rust2::{ArchiveReader, EncoderMethod, EntryDecision};
use std::io::Write;
use unrar_rs::{RarArchive, RarError};

pub(crate) const MAX_FILE: u64 = 8 << 30;
pub(crate) const MAX_JOB: u64 = 16 << 30;
pub(crate) const DICTIONARY_KIB: usize = 128 << 10;

pub(crate) struct Input {
    pub format: Format,
    pub details: Vec<Details>,
    pub members: Vec<Member>,
    pub(super) parts: Vec<Part>,
    reader: Reader,
}
enum Reader {
    Zip(File),
    Seven(Box<ArchiveReader<volumes::Joined>>),
    Rar(Box<RarArchive>),
}
fn seven_error(error: sevenz_rust2::Error) -> ProbeError {
    use sevenz_rust2::Error::*;
    match error {
        PasswordRequired => ProbeError::PasswordRequired,
        MaybeBadPassword(_) => ProbeError::WrongPassword,
        UnsupportedCompressionMethod(_) | Unsupported(_) => ProbeError::Unsupported("7z method"),
        MaxMemLimited { .. } | EntryLimitExceeded { .. } | TotalSizeLimitExceeded { .. } => {
            ProbeError::Limit("7z memory or size")
        }
        Io(e, _) => ProbeError::Read(e),
        _ => ProbeError::Invalid("damaged 7z or incorrect password"),
    }
}
fn rar_error(error: RarError) -> ProbeError {
    use RarError::*;
    match error {
        InvalidPassword | WrongPassword { .. } => ProbeError::WrongPassword,
        EncryptedArchive | EncryptedMember { .. } => ProbeError::PasswordRequired,
        Io(e) => ProbeError::Read(e),
        UnsupportedEncryption { .. } | UnsupportedEncryptionKdf { .. } => {
            ProbeError::Unsupported("RAR encryption")
        }
        UnsupportedFormat { .. } | UnsupportedCompression { .. } | UnsupportedFilter { .. } => {
            ProbeError::Unsupported("RAR method")
        }
        DictionaryTooLarge { .. } | ResourceLimit { .. } | AllocationFailed { .. } => {
            ProbeError::Limit("RAR decoder")
        }
        _ => ProbeError::Invalid("damaged RAR or incorrect password"),
    }
}

// Legacy RAR and encrypted 7z headers may fail the format check before
// a codec can distinguish a wrong key from damaged encrypted metadata.
fn header_error(error: ProbeError, supplied: bool) -> ProbeError {
    match error {
        ProbeError::Invalid(_) if supplied => ProbeError::WrongPassword,
        ProbeError::Read(ref e) if supplied && e.kind() == io::ErrorKind::InvalidData => {
            ProbeError::WrongPassword
        }
        other => other,
    }
}

fn name(raw: &str, dir: bool) -> Result<String, ProbeError> {
    let mut path = raw.replace('\\', "/");
    if dir && !path.ends_with('/') {
        path.push('/');
    }
    if (!dir && path.ends_with('/')) || path.contains(['\0', '\u{fffd}']) || path.is_empty() {
        return Err(ProbeError::Invalid("ambiguous member name"));
    }
    if path.len() > MAX_NAME || path.split('/').count() > 128 {
        return Err(ProbeError::Limit("member path"));
    }
    Ok(path)
}

impl Input {
    pub(crate) fn open(
        path: &Path,
        password: Option<&str>,
        open: impl FnMut(&Path) -> io::Result<File>,
        mut stop: impl FnMut() -> bool,
    ) -> Result<Self, ProbeError> {
        if stop() {
            return Err(ProbeError::Cancelled);
        }
        let mut set = volumes::Set {
            path,
            open,
            parts: Vec::new(),
        };
        let mut file = set.next(false)?;
        let mut magic = [0; 8];
        file.read_exact(&mut magic)?;
        file.rewind()?;
        let mut members = Vec::new();
        let mut details = Vec::new();
        let (reader, format) = if magic.starts_with(b"7z\xbc\xaf\x27\x1c") {
            let joined = set.seven(file, &mut stop)?;
            let mut r = ArchiveReader::new_with_memory_limit(
                joined,
                password.unwrap_or_default().into(),
                DICTIONARY_KIB,
            )
            .map_err(|e| header_error(seven_error(e), password.is_some()))?;
            r.set_thread_count(1);
            let a = r.archive();
            if a.files.len() > MAX_ENTRIES {
                return Err(ProbeError::Limit("7z entry count"));
            }
            for (i, f) in a.files.iter().enumerate() {
                if stop() {
                    return Err(ProbeError::Cancelled);
                }
                let attr = f.windows_attributes;
                if f.is_anti_item
                    || attr & 0x448 != 0
                    || !matches!(attr >> 28, 0 | 4 | 8)
                    || (f.is_directory && f.size != 0)
                {
                    return Err(ProbeError::Unsupported("7z link or special entry"));
                }
                let block = a.stream_map.file_block_index[i].and_then(|n| a.blocks.get(n));
                let method = block
                    .map(|b| {
                        b.coders
                            .iter()
                            .map(|c| {
                                EncoderMethod::by_id(c.encoder_method_id())
                                    .map_or("Unknown", |m| m.name())
                            })
                            .collect::<Vec<_>>()
                            .join("+")
                    })
                    .unwrap_or_default();
                let modified = (f.has_last_modified_date
                    && u64::from(f.last_modified_date) <= i64::MAX as u64)
                    .then(|| SystemTime::from(f.last_modified_date));
                details.push(Details {
                    name: name(&f.name, f.is_directory)?,
                    expanded: f.size,
                    compressed: (!a.is_solid && f.compressed_size > 0).then_some(f.compressed_size),
                    encrypted: a.is_file_encrypted(i),
                    method,
                    modified,
                    crc: f.has_crc.then_some(f.crc as u32),
                });
            }
            (Reader::Seven(Box::new(r)), Format::SevenZip)
        } else if magic.starts_with(b"Rar!\x1a\x07") {
            // Bound aggregate header I/O even for long series of tiny RAR records.
            let budget =
                std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(MAX_DIRECTORY * 2));
            let metered = |file| Metered(file, budget.clone());
            let mut r = match password {
                Some(p) => RarArchive::open_with_password(metered(file), p),
                None => RarArchive::open(metered(file)),
            }
            .map_err(|e| header_error(rar_error(e), password.is_some()))?;
            let mut limits = unrar_rs::Limits::default();
            limits.max_unpacked_size = MAX_FILE;
            limits.max_dict_size = (DICTIONARY_KIB as u64) << 10;
            limits.max_ppmd_arena_size = limits.max_dict_size;
            r.set_limits(limits);
            r.set_verify(true);
            while r.more_volumes() {
                if stop() {
                    return Err(ProbeError::Cancelled);
                }
                let i = set.parts.len();
                r.add_volume(i, Box::new(metered(set.next(false)?)))
                    .map_err(rar_error)?;
                if !r.has_volume(i) {
                    return Err(ProbeError::Invalid("unexpected RAR volume number"));
                }
            }
            budget.store(usize::MAX, std::sync::atomic::Ordering::Relaxed);
            if !r.has_volume(0) {
                return Err(ProbeError::Invalid("open the first RAR volume"));
            }
            if r.len() > MAX_ENTRIES {
                return Err(ProbeError::Limit("RAR entry count"));
            }
            let format = match r.format() {
                unrar_rs::ArchiveFormat::Rar4 => Format::Rar4,
                unrar_rs::ArchiveFormat::Rar5 => Format::Rar5,
                _ => return Err(ProbeError::Unsupported("RAR version")),
            };
            for (i, m) in r.entries().enumerate() {
                if stop() {
                    return Err(ProbeError::Cancelled);
                }
                let special = match m.host_os {
                    unrar_rs::HostOs::Windows => m.attributes.0 & 0x448 != 0,
                    _ => !matches!(m.attributes.0 & 0o170000, 0 | 0o100000 | 0o040000),
                };
                if special
                    || m.is_hardlink
                    || m.is_symlink
                    || m.is_file_copy
                    || r.member_redirection(i).map_err(rar_error)?.is_some()
                {
                    return Err(ProbeError::Unsupported("RAR link or special entry"));
                }
                let expanded = m
                    .unpacked_size
                    .ok_or(ProbeError::Unsupported("unknown RAR member size"))?;
                if m.is_directory && expanded != 0 {
                    return Err(ProbeError::Invalid("RAR directory size"));
                }
                details.push(Details {
                    name: name(&m.raw_name, m.is_directory)?,
                    expanded,
                    compressed: (!r.is_solid()).then_some(m.compressed_size),
                    method: format!("{:?}", m.compression.method),
                    encrypted: m.is_encrypted,
                    modified: m.mtime,
                    crc: m.crc32.filter(|_| !m.data_hash_uses_mac),
                });
            }
            (Reader::Rar(Box::new(r)), format)
        } else {
            // Keep M8's structural end-record check, including empty ZIP archives.
            members = probe_zip(&mut file, &mut stop)?;
            details.extend(members.iter().map(|m| Details {
                name: display(&m.raw_name),
                expanded: m.expanded.into(),
                compressed: Some(m.compressed.into()),
                method: match m.method {
                    0 => "Store".into(),
                    8 => "Deflate".into(),
                    n => format!("ZIP method {n}"),
                },
                encrypted: false,
                modified: None,
                crc: Some(m.crc),
            }));
            (Reader::Zip(file), Format::Zip)
        };
        if details.iter().map(|m| m.name.len()).sum::<usize>() > MAX_DIRECTORY {
            return Err(ProbeError::Limit("member names"));
        }
        if password.is_none() && details.iter().any(|m| m.encrypted) {
            return Err(ProbeError::PasswordRequired);
        }
        Ok(Self {
            format,
            members,
            reader,
            parts: set.parts,
            details,
        })
    }
    pub(crate) fn nodes(&self, stop: impl FnMut() -> bool) -> Result<Vec<Node>, ProbeError> {
        build_nodes(
            self.details.iter().enumerate().map(|(i, m)| {
                self.members
                    .get(i)
                    .map_or(m.name.as_bytes(), |z| z.raw_name.as_ref())
            }),
            |i| self.details[i].expanded,
            stop,
        )
    }

    /// The empty slice denotes verified end of member. Solid dependencies may
    /// also be emitted for a single target. Send those to the bit bucket.
    pub(crate) fn visit(
        &mut self,
        target: Option<usize>,
        mut emit: impl FnMut(usize, &[u8]) -> Result<(), ProbeError>,
    ) -> Result<(), ProbeError> {
        let mut total = 0u64;
        for m in &self.details {
            if m.expanded > MAX_FILE || m.expanded > MAX_JOB - total {
                return Err(ProbeError::Limit("expanded size"));
            }
            total += m.expanded;
        }
        let mut done = vec![false; self.details.len()];
        let mut finish = |i: usize| {
            if std::mem::replace(&mut done[i], true) {
                Err(ProbeError::Invalid("duplicate ordinal"))
            } else {
                Ok(())
            }
        };
        match &mut self.reader {
            Reader::Zip(f) => {
                let strict = classic::catalog(|| false, f)?;
                for m in &strict {
                    let i = m.ordinal;
                    if target.is_some_and(|n| n != i) {
                        continue;
                    }
                    let mut failure = None;
                    let result = classic::decode(f, m, |data| {
                        if !data.is_empty()
                            && let Err(e) = emit(i, data)
                        {
                            failure = Some(e);
                            return Err(io::Error::other("ZIP output stopped"));
                        }
                        Ok(())
                    });
                    if let Some(e) = failure {
                        return Err(e);
                    }
                    result?;
                    emit(i, &[])?;
                    finish(i)?;
                }
            }
            Reader::Seven(r) => {
                // The codec visits block streams before unassociated empty entries.
                // Map references to ordinals, never look up by a non-unique name.
                let ids: std::collections::HashMap<_, _> = r
                    .archive()
                    .files
                    .iter()
                    .enumerate()
                    .map(|(i, f)| (std::ptr::from_ref(f), i))
                    .collect();
                let blocks = r.archive().stream_map.file_block_index.clone();
                let mut failure = None;
                let mut buf = vec![0; 65536];
                let result = r.for_each_entries_with_decision(|f, src| {
                    let Some(&i) = ids.get(&std::ptr::from_ref(f)) else {
                        return Err(io::Error::other("7z ordinal").into());
                    };
                    if let Some(t) = target
                        && blocks.get(t) != blocks.get(i)
                    {
                        return Ok(EntryDecision::SkipBlock);
                    }
                    let mut remaining = f.size;
                    loop {
                        let n = src.read(&mut buf)?;
                        remaining = remaining
                            .checked_sub(n as u64)
                            .ok_or_else(|| io::Error::other("expanded size exceeded"))?;
                        if n == 0 && remaining != 0 {
                            return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
                        }
                        if let Err(e) = emit(i, &buf[..n]) {
                            failure = Some(e);
                            return Ok(EntryDecision::Stop);
                        }
                        if n == 0 {
                            break;
                        }
                    }
                    if let Err(e) = finish(i) {
                        failure = Some(e);
                        return Ok(EntryDecision::Stop);
                    }
                    Ok(if target == Some(i) {
                        EntryDecision::Stop
                    } else {
                        EntryDecision::Continue
                    })
                });
                if let Some(e) = failure {
                    return Err(e);
                }
                result.map_err(seven_error)?;
            }
            Reader::Rar(r) => {
                for (i, m) in self.details.iter().enumerate() {
                    if target.is_some_and(|t| i != t && !r.is_solid()) {
                        continue;
                    }
                    if !m.name.ends_with('/') {
                        let mut sink = Output {
                            emit: &mut emit,
                            i,
                            remaining: m.expanded,
                            failure: None,
                        };
                        let result = r.by_index(i).map_err(rar_error)?.copy_to(&mut sink);
                        if let Some(e) = sink.failure {
                            return Err(e);
                        }
                        result.map_err(rar_error)?;
                        if sink.remaining != 0 {
                            return Err(ProbeError::Truncated);
                        }
                    }
                    emit(i, &[])?;
                    finish(i)?;
                    if target == Some(i) {
                        break;
                    }
                }
            }
        }
        if target.map_or_else(|| done.contains(&false), |i| done.get(i) != Some(&true)) {
            return Err(ProbeError::Invalid("incomplete verification"));
        }
        Ok(())
    }
}

struct Output<'a, F> {
    emit: &'a mut F,
    i: usize,
    remaining: u64,
    failure: Option<ProbeError>,
}
impl<F: FnMut(usize, &[u8]) -> Result<(), ProbeError>> Write for Output<'_, F> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.failure.is_some() {
            return Err(io::Error::other("RAR output stopped"));
        }
        self.remaining = self
            .remaining
            .checked_sub(buf.len() as u64)
            .ok_or_else(|| io::Error::other("expanded size exceeded"))?;
        for chunk in buf.chunks(65536) {
            if let Err(e) = (self.emit)(self.i, chunk) {
                self.failure = Some(e);
                return Err(io::Error::other("RAR output stopped"));
            }
        }
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct Metered(File, std::sync::Arc<std::sync::atomic::AtomicUsize>);
impl Seek for Metered {
    fn seek(&mut self, offset: SeekFrom) -> io::Result<u64> {
        self.0.seek(offset)
    }
}
impl Read for Metered {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        use std::sync::atomic::Ordering;
        let left = self.1.load(Ordering::Relaxed);
        if left == usize::MAX {
            return self.0.read(buf);
        }
        if left == 0 {
            return Err(io::Error::other("RAR header budget exceeded"));
        }
        let n = buf.len().min(left);
        let n = self.0.read(&mut buf[..n])?;
        self.1.fetch_sub(n, Ordering::Relaxed);
        Ok(n)
    }
}
