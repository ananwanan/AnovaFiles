use std::{ffi::OsString, fmt, io, path::PathBuf, time::SystemTime};

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct EntryId(pub PathBuf);

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Location(pub PathBuf);

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum EntryKind {
    Directory,
    DirectoryLink,
    File,
    Link,
    Other,
}

impl EntryKind {
    pub fn is_directory(self) -> bool {
        matches!(self, Self::Directory | Self::DirectoryLink)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Directory => "Folder",
            Self::DirectoryLink => "Folder link",
            Self::File => "File",
            Self::Link => "Link",
            Self::Other => "Other",
        }
    }
}

#[derive(Debug)]
pub struct FileEntry {
    /// Indexed snapshots carry a volume and file number for mutation preflight.
    /// Selection and sorting continue to use the native path.
    pub identity: Option<(u32, u64)>,
    pub id: EntryId,
    pub name: OsString,
    pub kind: EntryKind,
    pub size: Option<u64>,
    pub modified: Option<SystemTime>,
    pub hidden: bool,
}

#[derive(Debug)]
pub struct FilesystemError {
    pub operation: &'static str,
    pub path: Option<PathBuf>,
    pub source: io::Error,
}

impl FilesystemError {
    pub fn new(operation: &'static str, path: Option<PathBuf>, source: io::Error) -> Self {
        Self {
            operation,
            path,
            source,
        }
    }
}

impl fmt::Display for FilesystemError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.operation)?;
        if let Some(path) = &self.path {
            write!(f, " ({})", path.display())?;
        }
        write!(f, ": {}", self.source)
    }
}

impl std::error::Error for FilesystemError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.source)
    }
}

#[derive(Debug)]
pub struct Bookmark {
    pub label: String,
    pub location: Location,
    pub drive: bool,
}

pub trait Filesystem {
    fn bookmarks(&self) -> Vec<Result<Bookmark, FilesystemError>>;

    fn open(
        &self,
        location: &Location,
    ) -> Result<impl Iterator<Item = Result<FileEntry, FilesystemError>>, FilesystemError>;
}
