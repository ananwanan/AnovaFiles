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
