#[cfg(windows)]
#[allow(unsafe_code)]
mod windows;
#[cfg(windows)]
pub use windows::artwork;
#[cfg(windows)]
pub use windows::clipboard::sequence;
mod worker;

pub use worker::*;

use std::{fs, path::Path, path::PathBuf};

use anova_core::{Bookmark, EntryId, EntryKind, FileEntry, Filesystem, FilesystemError, Location};

pub struct LocalFilesystem;

impl Filesystem for LocalFilesystem {
    fn bookmarks(&self) -> Vec<Result<Bookmark, FilesystemError>> {
        #[cfg(windows)]
        return windows::bookmarks();
        #[cfg(not(windows))]
        Vec::new()
    }

    fn open(
        &self,
        location: &Location,
    ) -> Result<impl Iterator<Item = Result<FileEntry, FilesystemError>>, FilesystemError> {
        let directory = &location.0;
        let entries = fs::read_dir(directory).map_err(|source| {
            FilesystemError::new("Open directory", Some(directory.clone()), source)
        })?;
        let directory = directory.clone();
        Ok(entries.map(move |entry| {
            let entry = entry.map_err(|source| {
                FilesystemError::new("Read directory entry", Some(directory.clone()), source)
            })?;
            read_entry(entry)
        }))
    }
}

#[cfg(windows)]
fn classify(_: &Path, metadata: &fs::Metadata) -> (EntryKind, bool) {
    windows::classify(metadata)
}

#[cfg(not(windows))]
fn classify(path: &Path, metadata: &fs::Metadata) -> (EntryKind, bool) {
    let kind = if metadata.is_symlink() {
        EntryKind::Link
    } else if metadata.is_dir() {
        EntryKind::Directory
    } else if metadata.is_file() {
        EntryKind::File
    } else {
        EntryKind::Other
    };
    let hidden = path
        .file_name()
        .is_some_and(|name| name.as_encoded_bytes().starts_with(b"."));
    (kind, hidden)
}

pub fn address_path(path: PathBuf) -> Result<Location, FilesystemError> {
    if !path.is_absolute() {
        return Err(FilesystemError::new(
            "Enter an absolute folder path",
            Some(path),
            std::io::ErrorKind::InvalidInput.into(),
        ));
    }
    Ok(Location(path))
}

fn read_entry(entry: fs::DirEntry) -> Result<FileEntry, FilesystemError> {
    let path = entry.path();
    let metadata = fs::symlink_metadata(&path).map_err(|source| {
        FilesystemError::new("Read entry metadata", Some(path.clone()), source)
    })?;
    let (kind, hidden) = classify(&path, &metadata);
    Ok(FileEntry {
        id: EntryId(path),
        name: entry.file_name(),
        kind,
        size: (kind == EntryKind::File).then_some(metadata.len()),
        modified: metadata.modified().ok(),
        hidden,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_entry_removed_between_iteration_and_metadata() -> std::io::Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("vanishing file");
        fs::write(&path, [])?;
        let entry = fs::read_dir(directory.path())?.next().unwrap()?;
        fs::remove_file(&path)?;
        let error = read_entry(entry).unwrap_err();
        assert_eq!(error.path, Some(path));
        assert_eq!(error.source.kind(), std::io::ErrorKind::NotFound);
        Ok(())
    }
}
#[cfg(windows)]
mod operations;
#[cfg(windows)]
pub mod storage;
#[cfg(windows)]
mod tasks;
#[cfg(windows)]
pub use tasks::*;
