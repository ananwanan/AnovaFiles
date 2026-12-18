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
    Stage,
    Folder,
}
pub(super) fn relative(root: &File, name: &str, mode: Mode) -> io::Result<File> {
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
        Mode::Folder => (0x100a0, 3, FILE_CREATE, FILE_DIRECTORY_FILE),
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
    let file = unsafe { File::from_raw_handle(handle) };
    if !matches!(mode, Mode::Stage | Mode::Folder) && file.metadata()?.file_attributes() & 1024 != 0
    {
        return Err(invalid("Reparse point refused"));
    }
    Ok(file)
}
pub(super) fn parents(path: &Path) -> io::Result<Vec<File>> {
    guard(path)?;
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
