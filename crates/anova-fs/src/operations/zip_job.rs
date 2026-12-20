use super::*;
use crate::archive::{Member, probe_zip};
use std::io::{Seek, SeekFrom};

use native::{Mode, relative};

const MEMBER: u64 = 64 << 20;
const JOB: u64 = 256 << 20;
fn leaf(path: &Path) -> io::Result<&str> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| invalid("Unsupported ZIP filename"))?;
    name_ok(name)?;
    Ok(name)
}
// Parent indices refer only to directories created by this job. Zero is the new root.
#[derive(Default)]
struct Layout {
    directories: Vec<(usize, String)>,
    files: Vec<(usize, String, usize)>,
}
fn layout(rows: &[Member]) -> io::Result<Layout> {
    use std::collections::{HashMap, HashSet};
    let mut paths = HashMap::new();
    let mut explicit = HashSet::new();
    let mut result = Layout::default();
    for m in rows {
        let raw = std::str::from_utf8(&m.raw_name).map_err(|_| invalid("Expected UTF-8"))?;
        if raw.encode_utf16().count() > 1024 {
            return Err(invalid("ZIP path too long"));
        }
        let mut parts = raw.strip_suffix('/').unwrap_or(raw).split('/').peekable();
        let mut parent = 0;
        let mut depth = 0;
        while let Some(name) = parts.next() {
            depth += 1;
            if depth > 32 {
                return Err(invalid("ZIP depth limit"));
            }
            name_ok(name)?;
            let folder = parts.peek().is_some() || raw.ends_with('/');
            let key = (parent, name.to_uppercase());
            if parts.peek().is_none() && !explicit.insert(key.clone()) {
                return Err(invalid("Duplicate ZIP path"));
            }
            if let Some(&(previous, id)) = paths.get(&key) {
                if previous != name || !folder || id == 0 {
                    return Err(invalid("ZIP file, directory or case collision"));
                }
                parent = id;
            } else if folder {
                if result.directories.len() >= 256 {
                    return Err(invalid("Too many ZIP directories"));
                }
                result.directories.push((parent, name.to_owned()));
                parent = result.directories.len();
                paths.insert(key, (name, parent));
            } else {
                paths.insert(key, (name, 0));
                result.files.push((parent, name.to_owned(), m.ordinal));
            }
        }
    }
    Ok(result)
}
fn destination<'a>(
    id: usize,
    base: &'a Path,
    root: &'a File,
    dirs: &'a [(PathBuf, File)],
) -> io::Result<(&'a Path, &'a File)> {
    if id == 0 {
        return Ok((base, root));
    }
    let (path, handle) = dirs
        .get(id - 1)
        .ok_or_else(|| invalid("Missing ZIP parent"))?;
    Ok((path, handle))
}
fn catalog(task: &Task<'_>, file: &mut File) -> io::Result<Vec<Member>> {
    let rows = probe_zip(&mut *file, || task.cancelled())
        .map_err(|e| invalid(&format!("ZIP directory: {e:?}")))?;
    if rows.is_empty() || rows.len() > 256 {
        return Err(invalid("Expected 1-256 ZIP files"));
    }

    let mut total = 0;
    let mut offset = 0;
    for m in &rows {
        let name = std::str::from_utf8(&m.raw_name).map_err(|_| invalid("Expected UTF-8"))?;
        let directory = name.ends_with('/');
        if (!m.utf8 && !name.is_ascii())
            || m.extra
            || m.flags & !0x800 != 0
            || !matches!(m.method, 0 | 8)
            || (directory && (!matches!(m.attributes >> 28, 0 | 4) || m.expanded != 0))
            || (!directory && (!matches!(m.attributes >> 28, 0 | 8) || m.attributes & 0x10 != 0))
            || m.attributes & 0x448 != 0
        {
            return Err(invalid("Duplicate, special or unsupported ZIP member"));
        }
        total += u64::from(m.expanded);
        if total > JOB
            || u64::from(m.expanded) > MEMBER
            || u64::from(m.compressed) > MEMBER
            || m.expanded > m.compressed.saturating_mul(100)
            || (m.method == 0 && m.expanded != m.compressed)
        {
            return Err(invalid("ZIP size or ratio limit"));
        }
        if offset != u64::from(m.local) {
            return Err(invalid("Non-contiguous ZIP"));
        }
        file.seek(SeekFrom::Start(offset))?;
        let mut h = [0; 30];
        file.read_exact(&mut h)?;
        let mut raw = vec![0; name.len()];
        file.read_exact(&mut raw)?;
        if &h[..4] != b"PK\x03\x04"
            || h[6..8] != m.flags.to_le_bytes()
            || h[8..10] != m.method.to_le_bytes()
            || h[14..18] != m.crc.to_le_bytes()
            || h[18..22] != m.compressed.to_le_bytes()
            || h[22..26] != m.expanded.to_le_bytes()
            || h[26..30] != (name.len() as u32).to_le_bytes()
            || raw != name.as_bytes()
        {
            return Err(invalid("Local ZIP header mismatch"));
        }
        offset += 30 + name.len() as u64 + u64::from(m.compressed);
        if offset > u64::from(m.directory_offset) {
            return Err(invalid("Overlapping ZIP data"));
        }
    }
    if offset != u64::from(rows[0].directory_offset) {
        return Err(invalid("Unsupported ZIP gap"));
    }
    Ok(rows)
}
fn stream(
    task: &mut Task<'_>,
    mut input: impl Read,
    mut out: impl Write,
    size: u64,
    progress: bool,
) -> io::Result<u32> {
    let mut hash = crc32fast::Hasher::new();
    let mut buf = [0; 65536];
    let mut remaining = size;
    loop {
        task.check()?;
        let n = input.read(&mut buf)?;
        if n == 0 {
            break;
        }
        remaining = remaining
            .checked_sub(n as u64)
            .ok_or_else(|| invalid("Expanded size exceeded"))?;
        hash.update(&buf[..n]);
        out.write_all(&buf[..n])?;
        if progress {
            task.result.progress.bytes += n as u64;
            task.publish(false)
        }
    }
    if remaining != 0 {
        return Err(invalid("Truncated ZIP data"));
    }
    Ok(hash.finalize())
}
fn decode(
    task: &mut Task<'_>,
    file: &mut File,
    m: &Member,
    out: impl Write,
    progress: bool,
) -> io::Result<()> {
    file.seek(SeekFrom::Start(
        u64::from(m.local) + 30 + m.raw_name.len() as u64,
    ))?;
    let data = file.take(u64::from(m.compressed));
    let size = u64::from(m.expanded);
    let crc = if m.method == 0 {
        stream(task, data, out, size, progress)?
    } else {
        use flate2::{Decompress, FlushDecompress, Status};
        let mut decoder = Decompress::new(false);
        let mut data = io::BufReader::new(data);
        let mut hash = crc32fast::Hasher::new();
        let mut buf = [0; 65536];
        let mut out = out;
        loop {
            use io::BufRead;
            task.check()?;
            let (before, produced) = (decoder.total_in(), decoder.total_out());
            let status = decoder
                .decompress(data.fill_buf()?, &mut buf, FlushDecompress::None)
                .map_err(io::Error::other)?;
            let consumed = (decoder.total_in() - before) as usize;
            data.consume(consumed);
            let n = (decoder.total_out() - produced) as usize;
            if decoder.total_out() > size {
                return Err(invalid("Deflate exceeds expanded size"));
            }
            hash.update(&buf[..n]);
            out.write_all(&buf[..n])?;
            if progress {
                task.result.progress.bytes += n as u64;
                task.publish(false)
            }
            if status == Status::StreamEnd {
                break;
            }
            if consumed + n == 0 {
                return Err(invalid("Incomplete Deflate stream"));
            }
        }
        if decoder.total_in() != u64::from(m.compressed) || decoder.total_out() != size {
            return Err(invalid("Deflate length mismatch"));
        }
        hash.finalize()
    };
    if crc != m.crc {
        return Err(invalid("ZIP CRC mismatch"));
    }
    Ok(())
}
fn encode(task: &mut Task<'_>, sources: &mut [(String, File)], out: &mut File) -> io::Result<()> {
    let mut central = Vec::new();
    let mut total = 0;
    for (name, src) in sources.iter_mut() {
        let len = src.metadata()?.len();
        total += len;
        if len > MEMBER || total > JOB {
            return Err(invalid("ZIP input too large"));
        }
        let pos = out.stream_position()?;
        let mut h = [0u8; 30];
        h[..4].copy_from_slice(b"PK\x03\x04");
        h[4] = 20;
        h[7] = 8;
        h[12] = 33;
        h[18..22].copy_from_slice(&(len as u32).to_le_bytes());
        h[22..26].copy_from_slice(&(len as u32).to_le_bytes());
        h[26..28].copy_from_slice(&(name.len() as u16).to_le_bytes());
        out.write_all(&h)?;
        out.write_all(name.as_bytes())?;
        let crc = stream(task, src, &mut *out, len, true)?;
        h[14..18].copy_from_slice(&crc.to_le_bytes());
        out.seek(SeekFrom::Start(pos + 14))?;
        out.write_all(&crc.to_le_bytes())?;
        out.seek(SeekFrom::End(0))?;
        central.extend_from_slice(b"PK\x01\x02\x14\0");
        central.extend_from_slice(&h[4..]);
        central.extend_from_slice(&[0; 10]);
        central.extend_from_slice(&(pos as u32).to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let start = out.stream_position()? as u32;
    out.write_all(&central)?;
    out.write_all(b"PK\x05\x06\0\0\0\0")?;
    for _ in 0..2 {
        out.write_all(&(sources.len() as u16).to_le_bytes())?
    }
    out.write_all(&(central.len() as u32).to_le_bytes())?;
    out.write_all(&start.to_le_bytes())?;
    out.write_all(&[0; 2])?;
    out.sync_all()?;
    let rows = catalog(task, out)?;
    layout(&rows)?;
    if rows.len() != sources.len() {
        return Err(invalid("ZIP count mismatch"));
    }
    for (m, (name, src)) in rows.iter().zip(sources) {
        if m.raw_name.as_ref() != name.as_bytes() {
            return Err(invalid("ZIP verification failed"));
        }
        src.rewind()?;
        let expected = stream(task, src, io::sink(), m.expanded.into(), false)?;
        if expected != m.crc {
            return Err(invalid("Source changed"));
        }
        decode(task, out, m, io::sink(), false)?;
    }
    Ok(())
}
impl Task<'_> {
    pub(super) fn zip_job(
        &mut self,
        snapshot: SelectionSnapshot,
        unpack: bool,
    ) -> Result<(), OperationError> {
        self.zip_with_sync(snapshot, unpack, File::sync_all)
    }
    fn zip_with_sync(
        &mut self,
        snapshot: SelectionSnapshot,
        unpack: bool,
        sync: impl Fn(&File) -> io::Result<()>,
    ) -> Result<(), OperationError> {
        let paths = self.prepare(&snapshot)?;
        let first = paths
            .first()
            .ok_or_else(|| OperationError::new("ZIP", None, invalid("Empty selection")))?;
        let result = (|| {
            if paths.len() > 256
                || (unpack
                    && (paths.len() != 1 || !leaf(first)?.to_ascii_lowercase().ends_with(".zip")))
            {
                return Err(invalid("Invalid ZIP selection"));
            }
            let parent = first.parent().ok_or_else(|| invalid("Missing directory"))?;
            let chain = native::parents(parent)?;
            let root = chain.last().ok_or_else(|| invalid("Missing root"))?;
            let mut sources = Vec::new();
            for path in &paths {
                self.check()?;
                if path.parent() != Some(parent) {
                    return Err(invalid("Select files in one folder"));
                }
                let name = leaf(path)?;
                sources.push((name.to_owned(), relative(root, name, Mode::Source)?));
            }
            let mut stages = Vec::new();
            let folder;
            let mut dirs = Vec::new();
            let (target, base, rows, plan) = if unpack {
                let rows = catalog(self, &mut sources[0].1)?;
                let plan = layout(&rows)?;
                for row in &rows {
                    if row.raw_name.ends_with(b"/") {
                        decode(self, &mut sources[0].1, row, io::sink(), false)?
                    }
                }
                let name = format!("{}.extracted", leaf(first)?);
                folder = relative(root, &name, Mode::Folder)?;
                (&folder, parent.join(name), rows, plan)
            } else {
                (
                    root,
                    parent.to_owned(),
                    vec![],
                    Layout {
                        directories: vec![],
                        files: vec![(0, format!("{}.zip", leaf(first)?), 0)],
                    },
                )
            };
            let work = (|| {
                for (parent, name) in &plan.directories {
                    self.check()?;
                    let (path, handle) = destination(*parent, &base, target, &dirs)?;
                    dirs.push((path.join(name), relative(handle, name, Mode::Folder)?));
                }
                for (i, (_, name, ordinal)) in plan.files.iter().enumerate() {
                    self.check()?;
                    name_ok(name)?;
                    let tmp = format!(
                        ".anova-{:x}-{i}.tmp",
                        SystemTime::now()
                            .duration_since(SystemTime::UNIX_EPOCH)
                            .map_err(io::Error::other)?
                            .as_nanos()
                    );
                    let file = relative(target, &tmp, Mode::Stage)?;
                    stages.push((tmp, Some(file)));
                    let out = stages[i]
                        .1
                        .as_mut()
                        .ok_or_else(|| invalid("Missing stage"))?;
                    if unpack {
                        decode(self, &mut sources[0].1, &rows[*ordinal], &mut *out, true)?;
                    } else {
                        encode(self, &mut sources, out)?
                    }
                    sync(out)?;
                }
                for ((parent, name, _), (_, slot)) in plan.files.iter().zip(&mut stages) {
                    let (path, handle) = destination(*parent, &base, target, &dirs)?;
                    self.check()?;
                    native::publish(
                        slot.as_ref().ok_or_else(|| invalid("Missing output"))?,
                        handle,
                        name,
                    )?;
                    slot.take();
                    self.result.effects.push(path.join(name));
                }
                Ok(())
            })();
            for (tmp, file) in stages {
                if let Some(file) = file
                    && let Err(e) = native::discard(&file)
                {
                    self.result
                        .errors
                        .push(context("Clean ZIP stage", &base.join(&tmp), e));
                    self.result.effects.push(base.join(tmp));
                }
            }
            let rollback = work.is_err() && self.result.effects.is_empty();
            for (path, dir) in dirs.into_iter().rev() {
                if rollback {
                    if let Err(e) = native::discard(&dir) {
                        self.result
                            .errors
                            .push(context("Clean ZIP directory", &path, e));
                        self.result.effects.push(path);
                    }
                } else {
                    self.result.effects.push(path)
                }
            }
            if unpack {
                if work.is_err() && self.result.effects.is_empty() {
                    if let Err(e) = native::discard(target) {
                        self.result
                            .errors
                            .push(context("Clean ZIP directory", &base, e));
                        self.result.effects.push(base);
                    }
                } else {
                    self.result.effects.push(base);
                }
            }
            self.result.select = self.result.effects.last().cloned();
            work
        })();
        self.record(
            first,
            if unpack { "Extract ZIP" } else { "Create ZIP" },
            result,
        );
        Ok(())
    }
}

#[test]
fn staging_failure_or_late_collision_preserves_unrelated_files() {
    let tmp = tempfile::tempdir().unwrap();
    let input = tmp.path().join("source.zip");
    let external = tempfile::tempdir().unwrap();
    let sentinel = external.path().join("outside");
    fs::write(&sentinel, b"unchanged").unwrap();
    fs::write(
        &input,
        include_bytes!("../../../../docs/validation/m8/tree.zip"),
    )
    .unwrap();
    let mut selection = SelectionState::default();
    selection.select(
        Arc::new(FileEntry {
            identity: None,
            id: EntryId(input.clone()),
            name: "source.zip".into(),
            kind: EntryKind::File,
            size: None,
            modified: None,
            hidden: false,
        }),
        true,
    );
    for unpack in [true, false] {
        let (events, _rx) = async_channel::bounded(1);
        let mut task = Task::isolated(&events);
        task.zip_with_sync(selection.snapshot(), unpack, |_| {
            // The source handle must exclude writers until publication.
            assert!(File::options().write(true).open(&input).is_err());
            Err(io::Error::from_raw_os_error(112))
        })
        .unwrap();
        assert_eq!(task.result.errors.len(), 1);
        assert!(task.result.effects.is_empty());
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
        assert_eq!(fs::read(&sentinel).unwrap(), b"unchanged");
    }

    // A competing creator wins after staging but before the native rename.
    let target = tmp.path().join("source.zip.zip");
    let (events, _rx) = async_channel::bounded(1);
    let mut task = Task::isolated(&events);
    task.zip_with_sync(selection.snapshot(), false, |stage| {
        stage.sync_all()?;
        File::create_new(&target)?.write_all(b"competitor")
    })
    .unwrap();
    assert_eq!(task.result.errors.len(), 1);
    assert!(task.result.effects.is_empty());
    assert_eq!(fs::read(target).unwrap(), b"competitor");
    assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 2);
    assert_eq!(fs::read(sentinel).unwrap(), b"unchanged");
}
