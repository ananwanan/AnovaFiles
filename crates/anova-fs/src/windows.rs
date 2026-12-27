use std::{
    ffi::OsString,
    fs::Metadata,
    io,
    os::windows::{ffi::OsStringExt, fs::MetadataExt},
    path::PathBuf,
};

use ::windows::Win32::{
    Storage::FileSystem::{
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_REPARSE_POINT,
        GetLogicalDriveStringsW,
    },
    System::Com::CoTaskMemFree,
    UI::Shell::{
        FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Pictures,
        FOLDERID_Profile, KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath,
    },
};
use anova_core::{Bookmark, EntryKind, FilesystemError, Location};

pub mod artwork;
pub(crate) mod clipboard;
pub(crate) mod document;
pub mod drops;
pub mod frame_trace;
pub mod interaction;
pub(crate) mod media;
pub(crate) mod watch;
pub fn bookmarks() -> Vec<Result<Bookmark, FilesystemError>> {
    let mut result: Vec<_> = [
        ("Home", FOLDERID_Profile),
        ("Desktop", FOLDERID_Desktop),
        ("Downloads", FOLDERID_Downloads),
        ("Documents", FOLDERID_Documents),
        ("Pictures", FOLDERID_Pictures),
    ]
    .into_iter()
    .map(|(label, folder)| {
        // SAFETY: The GUID lives for the call. The successful result is a
        // null-terminated UTF-16 allocation owned by the caller.
        let path = unsafe { SHGetKnownFolderPath(&folder, KF_FLAG_DONT_VERIFY, None) }
            .map_err(|error| FilesystemError::new(label, None, io::Error::other(error)))?;
        if path.is_null() {
            return Err(FilesystemError::new(
                label,
                None,
                io::Error::other("Missing known-folder path"),
            ));
        }
        // SAFETY: Read the valid string before releasing its shell allocation.
        let native = unsafe { OsString::from_wide(path.as_wide()) };
        // SAFETY: The shell assigned this allocation to the caller.
        unsafe { CoTaskMemFree(Some(path.0.cast())) };
        Ok(Bookmark {
            label: label.into(),
            location: Location(native.into()),
            drive: false,
        })
    })
    .collect();
    match drives() {
        Ok(drives) => result.extend(drives.into_iter().map(Ok)),
        Err(error) => result.push(Err(FilesystemError::new("List drives", None, error))),
    }
    result
}

fn drives() -> io::Result<Vec<Bookmark>> {
    // Drive-letter roots are four UTF-16 units each, plus the final terminator.
    let mut buffer = [0; 26 * 4 + 1];
    // SAFETY: The binding supplies the writable slice and its capacity.
    let written = unsafe { GetLogicalDriveStringsW(Some(&mut buffer)) } as usize;
    if written == 0 {
        return Err(io::Error::last_os_error());
    }
    if written >= buffer.len() {
        return Err(io::Error::other("Drive list exceeded its buffer"));
    }
    Ok(buffer[..written]
        .split(|unit| *unit == 0)
        .filter(|root| !root.is_empty())
        .map(|root| {
            let path = PathBuf::from(OsString::from_wide(root));
            Bookmark {
                label: path.display().to_string(),
                location: Location(path),
                drive: true,
            }
        })
        .collect())
}

pub fn classify(metadata: &Metadata) -> (EntryKind, bool) {
    let attributes = metadata.file_attributes();
    let directory = attributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0;
    let reparse = attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0;
    let kind = match (directory, reparse) {
        (true, true) => EntryKind::DirectoryLink,
        (true, false) => EntryKind::Directory,
        (false, true) => EntryKind::Link,
        (false, false) if metadata.is_file() => EntryKind::File,
        _ => EntryKind::Other,
    };
    (kind, attributes & FILE_ATTRIBUTE_HIDDEN.0 != 0)
}

use ::windows::{
    Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::*,
        System::Com::*,
        UI::{Shell::*, WindowsAndMessaging::SW_SHOWNORMAL},
    },
    core::{PCWSTR, w},
};
use std::{
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle},
    path::Path,
};

fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain([0]).collect()
}
pub fn rename(a: &Path, b: &Path, replace: bool) -> io::Result<()> {
    let from = wide(
        &std::fs::canonicalize(a.parent().ok_or(io::ErrorKind::InvalidInput)?)?
            .join(a.file_name().ok_or(io::ErrorKind::InvalidInput)?),
    );
    let to = wide(
        &std::fs::canonicalize(b.parent().ok_or(io::ErrorKind::InvalidInput)?)?
            .join(b.file_name().ok_or(io::ErrorKind::InvalidInput)?),
    );
    // SAFETY: both buffers are terminated and live for the call.
    unsafe {
        MoveFileExW(
            PCWSTR(from.as_ptr()),
            PCWSTR(to.as_ptr()),
            if replace {
                MOVEFILE_REPLACE_EXISTING
            } else {
                MOVE_FILE_FLAGS(0)
            },
        )
    }
    .map_err(|e| io::Error::from_raw_os_error(e.code().0 & 0xffff))
}
pub fn identity(p: &Path) -> io::Result<(u32, u64)> {
    let f = std::fs::OpenOptions::new()
        .access_mode(0)
        .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).0)
        .open(p)?;
    handle_identity(&f)
}
pub fn handle_identity(f: &std::fs::File) -> io::Result<(u32, u64)> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the owned file outlives the call and info is writable.
    unsafe { GetFileInformationByHandle(HANDLE(f.as_raw_handle()), &mut info) }?;
    Ok((
        info.dwVolumeSerialNumber,
        (info.nFileIndexHigh as u64) << 32 | info.nFileIndexLow as u64,
    ))
}
struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: paired with successful initialization on this thread.
        unsafe { CoUninitialize() }
    }
}
pub fn shell(p: &Path, recycle: bool) -> io::Result<()> {
    let path = wide(p);
    // SAFETY: this serial worker owns its STA. All COM objects drop before the
    // apartment guard. Shell arguments are terminated and borrowed synchronously.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let _apt = Apartment;
        if !recycle {
            let status = ShellExecuteW(
                None,
                w!("open"),
                PCWSTR(path.as_ptr()),
                None,
                None,
                SW_SHOWNORMAL,
            )
            .0 as isize;
            return if status <= 32 {
                Err(io::Error::other(format!("Shell open failed ({status})")))
            } else {
                Ok(())
            };
        }
        if path.len() < 4
            || path[1] != 58
            || path[2] != 92
            || path.len() > 260
            || GetDriveTypeW(PCWSTR([path[0], 58, 92, 0].as_ptr())) != 3
        {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "Recycle requires a fixed local drive and a Shell-compatible path",
            ));
        }
        let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(path.as_ptr()), None)?;
        let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
        op.SetOperationFlags(FOFX_RECYCLEONDELETE | FOF_ALLOWUNDO | FOF_NO_UI | FOFX_EARLYFAILURE)?;
        op.DeleteItem(&item, None)?;
        op.PerformOperations()?;
        if op.GetAnyOperationsAborted()?.as_bool()
            || match std::fs::symlink_metadata(p) {
                Ok(_) => true,
                Err(e) if e.kind() == io::ErrorKind::NotFound => false,
                Err(e) => return Err(e),
            }
        {
            return Err(io::Error::other("Shell could not recycle item"));
        }
    }
    Ok(())
}
pub(crate) mod everything;

pub(crate) fn capacity(root: &Path) -> io::Result<(u64, u64)> {
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let path = wide(root);
    let (mut total, mut free) = (0, 0);
    // SAFETY: path is NUL terminated and both writable outputs live through the call.
    if unsafe { GetDiskFreeSpaceExW(path.as_ptr(), std::ptr::null_mut(), &mut total, &mut free) }
        == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok((total, free))
}
