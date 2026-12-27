//! Creation pins every source, writes into exclusive staging and compares
//! decoded bytes against the still-open handles before publication.
use super::advanced::{Stage, Target, archive_error};
use super::*;
use crate::archive::{Format, Input, MAX_FILE, MAX_JOB, ProbeError};
use sevenz_rust2::{
    ArchiveEntry, ArchiveWriter, EncoderConfiguration, EncoderMethod, SourceReader,
    encoder_options::{AesEncoderOptions, Lzma2Options},
};
use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap},
    io::BufReader,
};

struct Source {
    name: String,
    file: File,
    stamp: FileStamp,
}
fn collect(
    task: &Task<'_>,
    paths: &BTreeSet<PathBuf>,
    checked: &HashMap<&Path, &FileEntry>,
    destination: &Path,
) -> io::Result<Vec<Source>> {
    let first = paths
        .first()
        .ok_or_else(|| invalid("Empty archive input"))?;
    let parent = first.parent().ok_or_else(|| invalid("Select siblings"))?;
    let chain = native::tool_parents(parent)?;
    let root = chain
        .last()
        .ok_or_else(|| invalid("Missing source parent"))?;
    native::check_case(root)?;
    let mut stack = Vec::new();
    let mut sources: Vec<Source> = Vec::new();
    let mut total = 0;
    if paths.len() > 4096 {
        return Err(invalid("Input count exceeded"));
    }
    for path in paths {
        if path.parent() != Some(parent) || destination.starts_with(path) {
            return Err(invalid("Use sibling inputs and an output outside them"));
        }
        stack.push((path.clone(), None::<usize>, leaf(path)?.to_owned()));
    }
    while let Some((path, id, mut name)) = stack.pop() {
        task.check()?;
        let folder = id.map_or(root, |i| &sources[i].file);
        let local = leaf(&path)?;
        let inspect = relative(folder, local, Mode::Inspect)?;
        native::exact_name(&inspect, local)?;
        let stamp = native::stamp(&inspect)?;
        let file = relative(
            folder,
            local,
            if stamp.directory {
                Mode::Parent
            } else {
                Mode::Source
            },
        )?;
        if native::stamp(&file)? != stamp {
            return Err(invalid("Input changed"));
        }
        if let Some(hit) = checked.get(path.as_path()) {
            validate_hit(hit, &Stamp::from_file(&file)?)?;
        }
        if stamp.directory {
            native::check_case(&file)?;
            name.push('/');
            for child in fs::read_dir(&path)? {
                task.check()?;
                if stack.len() + sources.len() + 1 >= 4096 {
                    return Err(invalid("Input count exceeded"));
                }
                let child = child?.path();
                let sub = format!("{name}{}", leaf(&child)?);
                if sub.split('/').count() > 32 || sub.encode_utf16().count() > 1024 {
                    return Err(invalid("Input path too deep"));
                }
                stack.push((child, Some(sources.len()), sub));
            }
        } else {
            if stamp.length > MAX_FILE || stamp.length > MAX_JOB - total {
                return Err(invalid("Input size limit"));
            }
            total += stamp.length;
        }
        sources.push(Source { name, file, stamp });
    }
    layout_paths(
        sources
            .iter()
            .enumerate()
            .map(|(i, m)| (i, m.name.as_bytes())),
        4096,
    )?;
    Ok(sources)
}
pub(super) fn pack(
    task: &mut Task<'_>,
    paths: BTreeSet<PathBuf>,
    checked: &HashMap<&Path, &FileEntry>,
    output: &Path,
    options: &Compression,
    password: Option<&str>,
) -> io::Result<()> {
    let base = output
        .parent()
        .ok_or_else(|| invalid("Enter an absolute output path"))?;
    let filename = leaf(output)?;
    let rar = options.rar_backend.is_some();
    if !filename
        .to_ascii_lowercase()
        .ends_with(if rar { ".rar" } else { ".7z" })
        || options.level > 9
        || options.volume_bytes.is_some_and(|n| n < 65536)
        || password == Some("")
        || options.encrypt_headers && password.is_none()
    {
        return Err(invalid(
            "Invalid archive extension, level, volume size or encryption settings",
        ));
    }
    validate_components(output)?;
    let chain = native::tool_parents(base)?;
    let root = chain
        .last()
        .ok_or_else(|| invalid("Missing output parent"))?;
    native::check_case(root)?;
    let expected = if options.volume_bytes.is_some() {
        Target::Volume
    } else {
        Target::inspect(root, filename)?
    };
    let sources = collect(task, &paths, checked, output)?;
    if sources.iter().any(|s| {
        s.stamp.directory
            && chain
                .iter()
                .any(|h| native::stamp(h).is_ok_and(|p| p.id == s.stamp.id))
    }) {
        return Err(invalid("Output inside source tree"));
    }
    task.result.progress.size = Some(
        sources
            .iter()
            .filter(|s| !s.stamp.directory)
            .map(|s| s.stamp.length)
            .sum(),
    );
    task.result.progress.current = Some(output.to_owned());
    let first = paths.first().ok_or_else(|| invalid("No sources"))?;
    let mut stage = Stage::new(root)?;
    let work = (|| {
        if let Some(program) = &options.rar_backend {
            if password.is_some()
                || options.volume_bytes.is_some()
                || sources.iter().any(|s| s.stamp.directory)
            {
                return Err(invalid(
                    "External RAR requires regular files, no password or split volumes",
                ));
            }
            external(task, program, options, &paths, stage.file()?)?;
        } else {
            seven(task, &sources, options, password, stage.file()?)?;
        }
        stage.file()?.sync_all()?;
        verify(task, &sources, stage.file()?, output, password, rar)?;
        task.check()?;
        if let Some(size) = options.volume_bytes {
            split(task, root, stage.file()?, output, size, first)?;
        } else {
            stage.publish(task, root, output, first, expected)?;
        }
        task.result.progress.items = 1;
        task.result.select = task.result.effects.last().cloned();
        Ok(())
    })();
    stage.cleanup(task, base);
    work
}

fn methods(level: u8, password: Option<&str>) -> Vec<EncoderConfiguration> {
    let mut methods = Vec::new();
    if let Some(p) = password {
        let mut aes = AesEncoderOptions::new(p.into());
        aes.num_cycles_power = 19;
        methods.push(aes.into());
    }
    if level == 0 {
        methods.push(EncoderMethod::COPY.into());
    } else {
        let mut options = Lzma2Options::from_level(level.into());
        if level > 6 {
            options.set_dictionary_size(8 << 20);
        }
        methods.push(options.into());
    }
    methods
}
struct Tracked<'a, 'b, 'c> {
    file: BufReader<&'a File>,
    task: &'a RefCell<&'b mut Task<'c>>,
}
impl Read for Tracked<'_, '_, '_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut task = self.task.borrow_mut();
        task.check()?;
        let n = self.file.read(buf)?;
        task.result.progress.bytes += n as u64;
        task.publish(false);
        Ok(n)
    }
}
fn encode_error(e: sevenz_rust2::Error) -> io::Error {
    match e {
        sevenz_rust2::Error::Io(e, _) => e,
        _ => invalid("7z encoding failed"),
    }
}
fn seven(
    task: &mut Task<'_>,
    sources: &[Source],
    options: &Compression,
    password: Option<&str>,
    out: &File,
) -> io::Result<()> {
    let mut writer = ArchiveWriter::new(out).map_err(encode_error)?;
    writer.set_encrypt_header(options.encrypt_headers);
    let progress = RefCell::new(task);
    let mut entries = Vec::new();
    let mut readers = Vec::new();
    for s in sources {
        progress.borrow().check()?;
        let mut row = if s.stamp.directory {
            ArchiveEntry::new_directory(s.name.trim_end_matches('/'))
        } else {
            ArchiveEntry::new_file(&s.name)
        };
        row.last_modified_date = s
            .file
            .metadata()?
            .modified()?
            .try_into()
            .map_err(|_| invalid("Invalid timestamp"))?;
        row.has_last_modified_date = true;
        if s.stamp.directory || s.stamp.length == 0 {
            writer
                .push_archive_entry::<&File>(row, None)
                .map_err(encode_error)?;
        } else {
            let source = Tracked {
                file: BufReader::new(&s.file),
                task: &progress,
            };
            if options.solid {
                entries.push(row);
                readers.push(SourceReader::new(source));
            } else {
                writer.set_content_methods(methods(options.level, password));
                writer
                    .push_archive_entry(row, Some(source))
                    .map_err(encode_error)?;
            }
        }
    }
    if !entries.is_empty() {
        writer.set_content_methods(methods(options.level, password));
        writer
            .push_archive_entries(entries, readers)
            .map_err(encode_error)?;
    }
    // Generate independent salt and IV for the encrypted header.
    writer.set_content_methods(methods(options.level, password));
    writer.finish()?;
    Ok(())
}
fn verify(
    task: &Task<'_>,
    sources: &[Source],
    mut file: &File,
    path: &Path,
    password: Option<&str>,
    rar: bool,
) -> io::Result<()> {
    file.rewind()?;
    let mut input = Input::open(
        path,
        password,
        |p| {
            if p == path {
                file.try_clone()
            } else {
                Err(invalid("Unexpected extra volume"))
            }
        },
        || task.check().is_err(),
    )
    .map_err(archive_error)?;
    if matches!(input.format, Format::Rar4 | Format::Rar5) != rar
        || input.details.len() != sources.len()
    {
        return Err(invalid("Output format or count mismatch"));
    }
    let mut names: HashMap<_, _> = sources.iter().map(|s| (s.name.as_str(), s)).collect();
    let mut ordered = Vec::new();
    for m in &input.details {
        let src = names
            .remove(m.name.as_str())
            .ok_or_else(|| invalid("Unexpected output name"))?;
        if !src.stamp.directory
            && (src.stamp.length != m.expanded
                || (password.is_some() && m.expanded > 0 && !m.encrypted))
        {
            return Err(invalid("Output length or encryption mismatch"));
        }
        if !src.stamp.directory {
            (&src.file).rewind()?;
        }
        ordered.push(&src.file);
    }
    let mut buf = vec![0; 65536];
    input
        .visit(None, |i, data| {
            task.check()?;
            if !data.is_empty() {
                let expected = &mut buf[..data.len()];
                ordered[i].read_exact(expected)?;
                if expected != data {
                    return Err(ProbeError::Invalid("output content mismatch"));
                }
            }
            Ok(())
        })
        .map_err(archive_error)?;
    for s in sources {
        if native::stamp(&s.file)? != s.stamp {
            return Err(invalid("Source changed during compression"));
        }
    }
    Ok(())
}

fn split(
    task: &mut Task<'_>,
    root: &File,
    mut file: &File,
    output: &Path,
    size: u64,
    first: &Path,
) -> io::Result<()> {
    let base = output
        .parent()
        .ok_or_else(|| invalid("Missing volume parent"))?;
    let count = file.metadata()?.len().div_ceil(size);
    if count > 256 {
        return Err(invalid("Choose a larger volume size (256 volumes maximum)"));
    }
    let mut stages = Vec::new();
    let work = (|| {
        file.rewind()?;
        let mut buf = vec![0; 65536];
        let mut check = vec![0; 65536];
        for index in 1..=count {
            let path = output.with_file_name(format!("{}.{index:03}", leaf(output)?));
            match relative(root, leaf(&path)?, Mode::Inspect) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
                Ok(_) => return Err(invalid("Volume destination occupied")),
            }
            stages.push((path, Stage::new(root)?));
            let mut part = stages[index as usize - 1].1.file()?;
            let mut remaining = size;
            while remaining != 0 {
                task.check()?;
                let n = file.read(&mut buf[..remaining.min(65536) as usize])?;
                if n == 0 {
                    break;
                }
                part.write_all(&buf[..n])?;
                remaining -= n as u64;
            }
            part.sync_all()?;
            part.rewind()?;
        }
        file.rewind()?;
        for (_, stage) in &stages {
            let mut part = stage.file()?;
            loop {
                task.check()?;
                let n = part.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                file.read_exact(&mut check[..n])?;
                if buf[..n] != check[..n] {
                    return Err(invalid("Volume verification failed"));
                }
            }
        }
        if file.stream_position()? != file.metadata()?.len() {
            return Err(invalid("Short volume set"));
        }
        // Publish the discoverable first part last.
        for (path, stage) in stages.iter_mut().rev() {
            stage.publish(task, root, path, first, Target::Volume)?;
        }
        Ok(())
    })();
    for (_, stage) in stages {
        stage.cleanup(task, base);
    }
    work
}

fn external_stage(work: &Path) -> io::Result<(Parent, File)> {
    let parent = Parent::pin(work)?;
    let stage = relative(parent.root()?, leaf(work)?, Mode::Folder)?;
    Ok((parent, stage))
}

fn external(
    task: &mut Task<'_>,
    program: &Path,
    options: &Compression,
    paths: &BTreeSet<PathBuf>,
    mut output: &File,
) -> io::Result<()> {
    use std::{
        os::windows::process::CommandExt,
        process::{Command, Stdio},
        time::Duration,
    };
    if !program.is_absolute()
        || !leaf(program)?.eq_ignore_ascii_case("rar.exe")
        || options.level > 5
    {
        return Err(invalid("Choose an installed Rar.exe and level 0-5"));
    }
    let dir = program
        .parent()
        .ok_or_else(|| invalid("Invalid RAR executable"))?;
    let chain = native::tool_parents(dir)?;
    let parent = chain.last().ok_or_else(|| invalid("Executable parent"))?;
    let pinned = relative(parent, leaf(program)?, Mode::Source)?;
    native::exact_name(&pinned, leaf(program)?)?;
    let id = windows_core::GUID::new()?.to_u128();
    let work = std::env::temp_dir().join(format!("anova-rar-{id:032x}"));
    let (_parents, location) = external_stage(&work)?;
    let result = (|| {
        let path = work.join("result.rar");
        let mut cmd = Command::new(program);
        cmd.current_dir(dir)
            .env_remove("RAR")
            .args(["a", "-cfg-", "-ep", "-o-", "-idq", "-p-"])
            .arg(format!("-m{}", options.level))
            .arg(if options.solid { "-s" } else { "-s-" })
            .arg("--")
            .arg(&path)
            .args(paths)
            .creation_flags(0x08000000)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut child = cmd.spawn()?;
        loop {
            if let Err(e) = task.check() {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e);
            }
            if let Some(exit) = child.try_wait()? {
                if !exit.success() {
                    return Err(invalid("External RAR creation failed"));
                }
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let mut result = relative(&location, "result.rar", Mode::VerifiedMove)?;
        let len = result.metadata()?.len();
        if len > MAX_JOB + (128 << 20) {
            return Err(invalid("External archive size limit"));
        }
        stream(task, &mut result, &mut output, len, true)?;
        native::discard(&result)?;
        Ok(())
    })();
    if let Err(e) = native::discard(&location) {
        task.result
            .errors
            .push(context("Inspect external RAR staging directory", &work, e));
    }
    result
}

#[test]
fn checked_creation_and_exclusive_external_stage() -> io::Result<()> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("source");
    fs::write(&path, "content")?;
    let original = stamp(&path)?;
    let entry = FileEntry {
        id: EntryId(path.clone()),
        name: "source".into(),
        kind: EntryKind::File,
        hidden: false,
        size: Some(original.len),
        modified: Some(original.modified),
        identity: Some(original.id),
    };
    let checked = HashMap::from([(path.as_path(), &entry)]);
    let output = root.path().join("out.7z");
    let paths = BTreeSet::from([path.clone()]);
    let (tx, _rx) = async_channel::bounded(1);
    let task = Task::isolated(&tx);
    drop(collect(&task, &paths, &checked, &output)?);
    let old = root.path().join("old");
    fs::rename(&path, &old)?;
    fs::copy(&old, &path)?;
    fs::File::options()
        .write(true)
        .open(&path)?
        .set_modified(original.modified)?;
    assert!(collect(&task, &paths, &checked, &output).is_err());
    assert!(!output.try_exists()?);

    let work = root.path().join("external");
    let (_parents, stage) = external_stage(&work)?;
    assert!(external_stage(&work).is_err());
    assert!(fs::rename(&work, root.path().join("moved")).is_err());
    let foreign = work.join("foreign");
    fs::write(&foreign, "unrelated")?;
    assert!(native::discard(&stage).is_err());
    assert_eq!(fs::read(&foreign)?, b"unrelated");
    fs::remove_file(&foreign)?;
    native::discard(&stage)?;
    drop(stage);
    assert!(!work.try_exists()?);
    Ok(())
}
