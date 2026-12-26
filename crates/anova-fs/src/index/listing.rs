//! Directory snapshots for the Windows filename index only. Mutating commands
//! still have to open and revalidate each selected object.
#![allow(unsafe_code)]
use super::*;
use anova_core::FilesystemError;
use std::{mem::offset_of, os::windows::io::AsRawHandle};
use windows_sys::Win32::{
    Foundation::{
        ERROR_INVALID_FUNCTION, ERROR_INVALID_PARAMETER, ERROR_NO_MORE_FILES, ERROR_NOT_SUPPORTED,
    },
    Storage::FileSystem::{
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_BOTH_DIR_INFO, FILE_LIST_DIRECTORY,
        FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, FileIdBothDirectoryInfo,
        GetFileInformationByHandleEx,
    },
};

const BUFFER: usize = 64 * 1024;
const NAME: usize = offset_of!(FILE_ID_BOTH_DIR_INFO, FileName);

pub(super) struct Directory {
    pub(super) path: PathBuf,
    file: File,
    pub(super) metadata: fs::Metadata,
    volume: u32,
    buffer: Vec<u64>,
    offset: Option<usize>,
    fallback: Option<fs::ReadDir>,
}

impl Directory {
    pub(super) fn open(path: &Path, expected: (u32, u64)) -> Result<Self> {
        let context = |e| FilesystemError::new("Open indexed folder", Some(path.into()), e);
        // Keep the ancestor stack open without delete sharing. A renamed
        // folder or a new junction cannot take the place of a live frame.
        let file = File::options()
            .access_mode(FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
            .map_err(context)?;
        let metadata = file.metadata().map_err(context)?;
        if crate::classify(path, &metadata).0 != EntryKind::Directory
            || crate::windows::handle_identity(&file).map_err(context)? != expected
        {
            return Err(context(io::Error::other("Directory changed during scan")).into());
        }
        Ok(Self {
            path: path.into(),
            file,
            metadata,
            volume: expected.0,
            buffer: Vec::new(),
            offset: None,
            fallback: None,
        })
    }

    pub(super) fn next_record(&mut self) -> Result<Option<Record>> {
        self.read().map_err(|e| {
            FilesystemError::new(
                "Read indexed folder",
                Some(self.path.clone()),
                io::Error::other(e),
            )
            .into()
        })
    }

    fn read(&mut self) -> Result<Option<Record>> {
        loop {
            if let Some(iter) = &mut self.fallback {
                let Some(item) = iter.next() else {
                    return Ok(None);
                };
                let entry = item?;
                return Record::read(&entry.path(), entry.metadata()?).map(Some);
            }
            if self.offset.is_none() {
                let first = self.buffer.is_empty();
                self.buffer.resize(BUFFER / 8, 0);
                // SAFETY: the directory handle and 8-byte aligned, writable
                // storage remain live for the synchronous enumeration call.
                if unsafe {
                    GetFileInformationByHandleEx(
                        self.file.as_raw_handle(),
                        FileIdBothDirectoryInfo,
                        self.buffer.as_mut_ptr().cast(),
                        BUFFER as u32,
                    )
                } == 0
                {
                    let e = io::Error::last_os_error();
                    match e.raw_os_error().map(|v| v as u32) {
                        Some(ERROR_NO_MORE_FILES) => return Ok(None),
                        Some(
                            ERROR_INVALID_FUNCTION | ERROR_NOT_SUPPORTED | ERROR_INVALID_PARAMETER,
                        ) if first => {
                            // Never restart an already partially consumed listing.
                            self.fallback = Some(fs::read_dir(&self.path)?);
                            continue;
                        }
                        _ => return Err(e.into()),
                    }
                }
                self.offset = Some(0);
            }
            let offset = self.offset.take().ok_or("Missing directory record")?;
            let (entry, name) = decode_entry(&self.buffer[offset / 8..])?;
            if entry.NextEntryOffset != 0 {
                self.offset = Some(offset + entry.NextEntryOffset as usize);
            }
            if name == "." || name == ".." {
                continue;
            }
            if matches!(entry.FileId, 0 | -1) {
                let path = self.path.join(name);
                return Record::read(&path, fs::symlink_metadata(&path)?).map(Some);
            }
            // A reparse point from the enumeration is always a leaf. For
            // directories, open() checks this ID before reading any children.
            let kind = match (
                entry.FileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0,
                entry.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0,
            ) {
                (false, false) => EntryKind::File,
                (true, false) => EntryKind::Directory,
                (false, true) => EntryKind::Link,
                (true, true) => EntryKind::DirectoryLink,
            };
            return Ok(Some(Record {
                name,
                kind,
                object: (self.volume, entry.FileId as u64),
                attributes: entry.FileAttributes,
                bytes: entry.EndOfFile.try_into()?,
                modified: entry.LastWriteTime.try_into()?,
                created: entry.CreationTime.try_into()?,
            }));
        }
    }
}

fn decode_entry(words: &[u64]) -> Result<(&FILE_ID_BOTH_DIR_INFO, OsString)> {
    let bytes = size_of_val(words);
    if bytes < size_of::<FILE_ID_BOTH_DIR_INFO>() {
        return Err("Short directory record".into());
    }
    // SAFETY: the initialized, aligned buffer fits the integer-only header.
    let entry = unsafe { &*words.as_ptr().cast::<FILE_ID_BOTH_DIR_INFO>() };
    let next = entry.NextEntryOffset as usize;
    let len = entry.FileNameLength as usize;
    if len == 0
        || !len.is_multiple_of(2)
        || len > bytes - NAME
        || (next != 0
            && (!next.is_multiple_of(8)
                || next < NAME + len
                || next > bytes - size_of::<FILE_ID_BOTH_DIR_INFO>()))
    {
        return Err("Invalid directory record extent".into());
    }
    // SAFETY: NAME is UTF-16 aligned and the complete counted name lies
    // inside this record. No terminator or valid Unicode is assumed.
    let wide =
        unsafe { std::slice::from_raw_parts(words.as_ptr().byte_add(NAME).cast::<u16>(), len / 2) };
    if wide.iter().any(|c| matches!(c, 0 | 47 | 58 | 92)) {
        return Err("Invalid directory entry name".into());
    }
    Ok((entry, OsString::from_wide(wide)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_truncated_overlapping_and_invalid_directory_records() -> Result<()> {
        let mut words = [0u64; 32];
        let fill = |buffer: &mut [u64; 32], next: u32, len: u32, unit: u16| {
            // SAFETY: the aligned 256-byte fixture fits the whole fixed
            // header including its first UTF-16 unit. Nothing else aliases it.
            let header = unsafe { &mut *buffer.as_mut_ptr().cast::<FILE_ID_BOTH_DIR_INFO>() };
            header.NextEntryOffset = next;
            header.FileNameLength = len;
            header.FileName[0] = unit;
        };
        let stride = size_of::<FILE_ID_BOTH_DIR_INFO>() as u32;
        fill(&mut words, stride, 2, 0xd800);
        assert_eq!(decode_entry(&words)?.1, OsString::from_wide(&[0xd800]));
        assert!(decode_entry(&words[..8]).is_err());
        for (next, len) in [
            (0, 0),
            (0, 3),
            (0, 256),
            (8, 2),
            (stride, 20),
            (stride + 1, 2),
            (248, 2),
            (256, 2),
            (u32::MAX, 2),
        ] {
            fill(&mut words, next, len, 65);
            assert!(decode_entry(&words).is_err(), "offset={next}, len={len}");
        }
        for invalid in [0, 47, 58, 92] {
            fill(&mut words, 0, 2, invalid);
            assert!(decode_entry(&words).is_err());
        }
        Ok(())
    }
}
