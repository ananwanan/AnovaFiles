//! Each native lookup consumes one validated component relative to a pinned directory.
#![allow(unsafe_code)]
use super::*;
use std::{
    os::windows::io::{AsRawHandle, FromRawHandle},
    ptr,
};
use windows_sys::{
    Wdk::{Foundation::OBJECT_ATTRIBUTES, Storage::FileSystem::*},
    Win32::{
        Foundation::{RtlNtStatusToDosError, UNICODE_STRING},
        Storage::FileSystem::FILE_STANDARD_INFO,
        System::IO::IO_STATUS_BLOCK,
    },
};

fn status(code: i32) -> io::Result<()> {
    if code < 0 {
        // SAFETY: Pure conversion of the returned NT status.
        return Err(io::Error::from_raw_os_error(
            unsafe { RtlNtStatusToDosError(code) } as i32,
        ));
    }
    Ok(())
}
pub(super) enum Mode {
    Parent,
    Source,
    Inspect,
    Rename,
    VerifiedMove,
    RecycleRead,
    Stage,
    Folder,
    NewDirectory,
    NewFile,
}
pub(super) fn relative(root: &File, name: &str, mode: Mode) -> io::Result<File> {
    let file = open_leaf(root, name, &mode)?;
    // FILE_CREATE fails for any prior entry, including a reparse point.
    if !matches!(
        mode,
        Mode::Stage | Mode::Folder | Mode::NewDirectory | Mode::NewFile
    ) && file.metadata()?.file_attributes() & 1024 != 0
    {
        return Err(invalid("Reparse point refused"));
    }
    Ok(file)
}

// Opens the leaf itself. Both callers must reject a reparse point on the
// returned handle before using its data or traversing any children.
fn open_leaf(root: &File, name: &str, mode: &Mode) -> io::Result<File> {
    name_ok(name)?;
    let mut wide: Vec<_> = name.encode_utf16().collect();
    let len = (wide.len() * 2) as u16;
    let mut string = UNICODE_STRING {
        Length: len,
        MaximumLength: len,
        Buffer: wide.as_mut_ptr(),
    };
    let attrs = OBJECT_ATTRIBUTES {
        Length: size_of::<OBJECT_ATTRIBUTES>() as u32,
        RootDirectory: root.as_raw_handle(),
        ObjectName: &mut string,
        Attributes: 0x40,
        ..Default::default()
    };
    let (access, share, create, kind) = match mode {
        // Traverse and read attributes. Deny deletion while descendants are in use.
        Mode::Parent => (0xa0, 3, FILE_OPEN, FILE_DIRECTORY_FILE),
        Mode::Source => (0x80000000, 1, FILE_OPEN, FILE_NON_DIRECTORY_FILE),
        // New items do not need the deletion rights of rollback stages.
        Mode::NewFile => (0x40000000, 0, FILE_CREATE, FILE_NON_DIRECTORY_FILE),
        Mode::NewDirectory => (0xa0, 3, FILE_CREATE, FILE_DIRECTORY_FILE),
        Mode::Folder => (0x100a0, 3, FILE_CREATE, FILE_DIRECTORY_FILE),
        Mode::Inspect => (0x80, 7, FILE_OPEN, 0),
        Mode::VerifiedMove => (0x80010000, 1, FILE_OPEN, FILE_NON_DIRECTORY_FILE),
        Mode::RecycleRead => (0x80000000, 5, FILE_OPEN, 0),
        Mode::Rename => (0x10080, 1, FILE_OPEN, 0),
        Mode::Stage => (0xc0010000, 0, FILE_CREATE, FILE_NON_DIRECTORY_FILE),
    };
    let mut handle = ptr::null_mut();
    // SAFETY: All buffers and root remain live for the synchronous call. No EA or allocation buffer.
    status(unsafe {
        NtCreateFile(
            &mut handle,
            access | 0x100000,
            &attrs,
            &mut IO_STATUS_BLOCK::default(),
            ptr::null(),
            0,
            share,
            create,
            kind | FILE_OPEN_REPARSE_POINT | FILE_SYNCHRONOUS_IO_NONALERT,
            ptr::null(),
            0,
        )
    })?;
    // SAFETY: Successful FILE_OPEN or FILE_CREATE transferred one owned handle.
    Ok(unsafe { File::from_raw_handle(handle) })
}
pub(super) fn parents(path: &Path) -> io::Result<Vec<File>> {
    guard(path)?;
    pin_chain(path)
}
pub(super) fn batch_parents(path: &Path) -> io::Result<Vec<File>> {
    if path.parent().is_some() {
        guard(path)?;
    }
    pin_chain(path)
}
// Tool inputs may originate in an untrusted manifest. Check component
// syntax without metadata probes, then descend relative to pinned handles.
// A path-based probe of a deeper ancestor could itself traverse a junction.
pub(super) fn tool_parents(path: &Path) -> io::Result<Vec<File>> {
    local(path)?;
    if path.parent().is_some() {
        validate_components(path)?;
    }
    pin_chain(path)
}
fn pin_chain(path: &Path) -> io::Result<Vec<File>> {
    let mut parts = path.components();
    if !matches!(parts.next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)))
        || parts.next() != Some(Component::RootDir)
    {
        return Err(invalid("ZIP requires a drive path"));
    }
    let mut chain = vec![
        File::options()
            .access_mode(0x1000a0)
            .share_mode(3)
            .custom_flags(0x02200000)
            .open(
                path.ancestors()
                    .last()
                    .ok_or_else(|| invalid("Missing volume"))?,
            )?,
    ];
    for part in parts {
        let next = relative(
            chain.last().ok_or_else(|| invalid("Missing parent"))?,
            part.as_os_str()
                .to_str()
                .ok_or_else(|| invalid("Unsupported parent"))?,
            Mode::Parent,
        )?;
        chain.push(next)
    }
    Ok(chain)
}
pub(super) fn publish(file: &File, root: &File, name: &str) -> io::Result<()> {
    name_ok(name)?;
    let wide: Vec<_> = name.encode_utf16().collect();
    let bytes = std::mem::offset_of!(FILE_RENAME_INFORMATION, FileName) + wide.len() * 2;
    // NT requires at least the padded struct size even for a one-character name.
    let bytes = bytes.max(size_of::<FILE_RENAME_INFORMATION>());
    let mut buf = [0u64; 70];
    let info = buf.as_mut_ptr().cast::<FILE_RENAME_INFORMATION>();
    // SAFETY: Aligned zeroed storage fits the header and at most 255 UTF-16 units.
    // The zero flags forbid replacement. Both handles remain owned by the caller.
    unsafe {
        (*info).RootDirectory = root.as_raw_handle();
        (*info).FileNameLength = (wide.len() * 2) as u32;
        ptr::copy_nonoverlapping(
            wide.as_ptr(),
            ptr::addr_of_mut!((*info).FileName).cast(),
            wide.len(),
        );
        status(NtSetInformationFile(
            file.as_raw_handle(),
            &mut IO_STATUS_BLOCK::default(),
            info.cast(),
            bytes as u32,
            FileRenameInformation,
        ))
    }
}
pub(super) fn discard(file: &File) -> io::Result<()> {
    let info = FILE_DISPOSITION_INFORMATION { DeleteFile: true };
    // SAFETY: The fixed-size structure lives through this synchronous handle-only operation.
    status(unsafe {
        NtSetInformationFile(
            file.as_raw_handle(),
            &mut IO_STATUS_BLOCK::default(),
            (&raw const info).cast(),
            size_of_val(&info) as u32,
            FileDispositionInformation,
        )
    })
}

#[test]
fn pinned_directory_cannot_be_swapped_or_redirected() {
    let temp = tempfile::tempdir().unwrap();
    let external = tempfile::tempdir().unwrap();
    let sentinel = external.path().join("keep");
    fs::write(&sentinel, b"unchanged").unwrap();
    let chain = parents(temp.path()).unwrap();
    let parent = chain.last().unwrap();
    let folder = relative(parent, "output", Mode::Folder).unwrap();
    let stage = relative(&folder, "temporary", Mode::Stage).unwrap();
    assert!(fs::rename(temp.path().join("output"), temp.path().join("moved")).is_err());
    assert!(publish(&stage, &folder, "../keep").is_err());
    assert!(publish(&stage, &folder, sentinel.to_str().unwrap()).is_err());
    discard(&stage).unwrap();
    drop(stage);
    discard(&folder).unwrap();
    drop(folder);
    assert_eq!(fs::read(sentinel).unwrap(), b"unchanged");
}

pub(crate) fn local(path: &Path) -> io::Result<()> {
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return Err(invalid("Expected local drive"));
    };
    let Prefix::Disk(letter) = prefix.kind() else {
        return Err(invalid("Expected local drive"));
    };
    let volume = [letter as u16, 58, 92, 0];
    // SAFETY: volume is a nul-terminated drive root.
    if !matches!(
        unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(volume.as_ptr()) },
        2 | 3
    ) {
        return Err(invalid("Requires a local fixed or removable drive"));
    }
    Ok(())
}

macro_rules! file_info {
    ($file:expr,$class:ident,$ty:ty) => {{
        let mut data = <$ty>::default();
        // SAFETY: Each query below pairs a fixed information class with its matching
        // initialized output structure, valid through this synchronous call.
        if unsafe {
            GetFileInformationByHandleEx(
                $file.as_raw_handle(),
                $class,
                (&raw mut data).cast(),
                size_of_val(&data) as u32,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        data
    }};
}
// Copy and byte equality operate on the unnamed data stream only. Query
// the already checked handle so a path swap cannot hide additional data.
pub(super) fn require_unnamed(file: &File) -> io::Result<()> {
    use ::windows::Win32::System::SystemServices::FILE_NAMED_STREAMS;
    use windows_sys::Win32::{
        Foundation::{
            STATUS_BUFFER_OVERFLOW, STATUS_BUFFER_TOO_SMALL, STATUS_INVALID_INFO_CLASS,
            STATUS_INVALID_PARAMETER, STATUS_NOT_IMPLEMENTED, STATUS_NOT_SUPPORTED,
        },
        Storage::FileSystem::GetVolumeInformationByHandleW,
    };
    let unsupported = || {
        io::Error::new(
            io::ErrorKind::Unsupported,
            "Skipped item with named data streams. Use a stream-aware transfer instead",
        )
    };
    // One default stream fits. A larger list cannot be copied safely.
    #[repr(align(8))]
    struct Buffer([u16; 32]);
    let mut buffer = Buffer([0; 32]);
    let mut ios = IO_STATUS_BLOCK::default();
    // SAFETY: The handle is synchronous and remains live through the query.
    // Both output buffers are aligned, initialized and sized in bytes.
    let code = unsafe {
        NtQueryInformationFile(
            file.as_raw_handle(),
            &mut ios,
            buffer.0.as_mut_ptr().cast(),
            size_of_val(&buffer.0) as u32,
            FileStreamInformation,
        )
    };
    match code {
        STATUS_BUFFER_OVERFLOW | STATUS_BUFFER_TOO_SMALL => return Err(unsupported()),
        STATUS_INVALID_PARAMETER
        | STATUS_NOT_IMPLEMENTED
        | STATUS_NOT_SUPPORTED
        | STATUS_INVALID_INFO_CLASS => {
            // An unsupported query is conclusive only on a volume that
            // explicitly reports no support for named streams.
            let mut flags = 0;
            // SAFETY: Only the filesystem flags output is requested.
            if unsafe {
                GetVolumeInformationByHandleW(
                    file.as_raw_handle(),
                    ptr::null_mut(),
                    0,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    &mut flags,
                    ptr::null_mut(),
                    0,
                )
            } != 0
                && flags & FILE_NAMED_STREAMS == 0
            {
                return Ok(());
            }
        }
        _ => {}
    }
    status(code)?;
    if ios.Information == 0 && file.metadata()?.is_dir() {
        return Ok(());
    }
    const NAME: usize = std::mem::offset_of!(FILE_STREAM_INFORMATION, StreamName);
    if ios.Information < NAME || ios.Information > size_of_val(&buffer.0) {
        return Err(invalid("Incomplete stream information"));
    }
    // SAFETY: The aligned 64-byte buffer contains the fixed header.
    // Read the variable-length name from the backing array below.
    let header = unsafe { &*buffer.0.as_ptr().cast::<FILE_STREAM_INFORMATION>() };
    let length = header.StreamNameLength as usize;
    if header.NextEntryOffset != 0
        || (length != 0
            && (length != 14
                || NAME + length > ios.Information
                || !buffer.0[NAME / 2..(NAME + length) / 2]
                    .iter()
                    .copied()
                    .eq("::$DATA".encode_utf16())))
    {
        return Err(unsupported());
    }
    Ok(())
}

pub(super) fn change_time(file: &File) -> io::Result<i64> {
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_BASIC_INFO, FileBasicInfo, GetFileInformationByHandleEx,
    };
    Ok(file_info!(file, FileBasicInfo, FILE_BASIC_INFO).ChangeTime)
}
pub(super) fn stamp(file: &File) -> io::Result<FileStamp> {
    attributes(file, None).map(|(stamp, _)| stamp)
}

fn attributes(file: &File, length: Option<u64>) -> io::Result<(FileStamp, u32)> {
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_BASIC_INFO, FILE_ID_INFO, FileBasicInfo, FileIdInfo, GetFileInformationByHandleEx,
    };
    let id = file_info!(file, FileIdInfo, FILE_ID_INFO);
    let basic = file_info!(file, FileBasicInfo, FILE_BASIC_INFO);
    if id.FileId.Identifier == [0; 16] || basic.FileAttributes & 1024 != 0 {
        return Err(invalid("Unreliable identity or reparse point"));
    }
    let stamp = FileStamp {
        id: ObjectId(id.VolumeSerialNumber, id.FileId.Identifier),
        created: basic.CreationTime,
        modified: basic.LastWriteTime,
        changed: basic.ChangeTime,
        length: match length {
            Some(n) => n,
            None => file.metadata()?.len(),
        },
        directory: basic.FileAttributes & 16 != 0,
    };
    Ok((stamp, basic.FileAttributes))
}

pub(super) struct Inspection {
    pub stamp: FileStamp,
    pub attrs: u32,
    pub allocation: Option<(u64, u32)>,
}

pub(super) fn inspect_child(parent: &File, name: &str) -> io::Result<Inspection> {
    // The scan already needs FileBasicInfo, including the reparse flag.
    // Check it in inspect instead of querying metadata twice per leaf.
    inspect(&open_leaf(parent, name, &Mode::Inspect)?)
}

pub(super) fn inspect(file: &File) -> io::Result<Inspection> {
    let standard = standard_info(file).ok();
    let length = standard
        .as_ref()
        .filter(|s| !s.Directory)
        .and_then(|s| u64::try_from(s.EndOfFile).ok());
    let (stamp, attrs) = attributes(file, length)?;
    Ok(Inspection {
        stamp,
        attrs,
        allocation: standard.and_then(|s| allocation_for(file, attrs, s).ok()),
    })
}
pub(super) fn check_case(root: &File) -> io::Result<()> {
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_CASE_SENSITIVE_INFO, FileCaseSensitiveInfo, GetFileInformationByHandleEx,
    };
    if file_info!(root, FileCaseSensitiveInfo, FILE_CASE_SENSITIVE_INFO).Flags != 0 {
        return Err(invalid("Case-sensitive directories are unsupported"));
    }
    Ok(())
}
pub(super) fn exact_name(file: &File, expected: &str) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{GetFinalPathNameByHandleW, VOLUME_NAME_NONE};
    if expected.eq_ignore_ascii_case("$Recycle.Bin")
        || expected.eq_ignore_ascii_case("System Volume Information")
    {
        return Err(invalid("Protected source"));
    }
    let mut buffer = vec![0u16; 512];
    let n = loop {
        // SAFETY: The normalized name is written into a live array sized in UTF-16 units.
        let n = unsafe {
            GetFinalPathNameByHandleW(
                file.as_raw_handle(),
                buffer.as_mut_ptr(),
                buffer.len() as u32,
                VOLUME_NAME_NONE,
            )
        } as usize;
        if n >= buffer.len() && n <= 32768 && buffer.len() == 512 {
            buffer.resize(n + 1, 0);
            continue;
        }
        break n;
    };
    if n == 0 {
        return Err(io::Error::last_os_error());
    }
    if n >= buffer.len()
        || !buffer[..n].rsplit(|&u| u == 92).next().is_some_and(|s| {
            s.iter()
                .copied()
                .eq(std::ffi::OsStr::new(expected).encode_wide())
        })
    {
        return Err(invalid("Source alias or name changed"));
    }
    Ok(())
}
pub(super) fn allocation(file: &File) -> io::Result<(u64, u32)> {
    allocation_for(
        file,
        file.metadata()?.file_attributes(),
        standard_info(file)?,
    )
}
fn standard_info(file: &File) -> io::Result<FILE_STANDARD_INFO> {
    use windows_sys::Win32::Storage::FileSystem::{FileStandardInfo, GetFileInformationByHandleEx};
    Ok(file_info!(file, FileStandardInfo, FILE_STANDARD_INFO))
}
fn allocation_for(file: &File, attrs: u32, data: FILE_STANDARD_INFO) -> io::Result<(u64, u32)> {
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_COMPRESSION_INFO, FileCompressionInfo, GetFileInformationByHandleEx,
    };
    let bytes = if attrs & (0x200 | 0x800) != 0 && attrs & 16 == 0 {
        file_info!(file, FileCompressionInfo, FILE_COMPRESSION_INFO).CompressedFileSize
    } else {
        data.AllocationSize
    };
    Ok((
        bytes
            .try_into()
            .map_err(|_| invalid("Invalid allocation"))?,
        data.NumberOfLinks,
    ))
}
