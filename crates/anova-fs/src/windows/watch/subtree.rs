use std::{
    cell::UnsafeCell,
    ffi::OsString,
    fs::File,
    io,
    os::windows::{ffi::OsStringExt, fs::OpenOptionsExt, io::AsRawHandle},
    path::{Component, Path, PathBuf},
};
use windows_sys::Win32::{Foundation::ERROR_IO_INCOMPLETE, Storage::FileSystem::*, System::IO::*};
const WORDS: usize = 16_384;
pub(crate) struct Subtree {
    file: File,
    buffer: Box<UnsafeCell<[u32; WORDS]>>,
    request: Box<UnsafeCell<OVERLAPPED>>,
    pending: bool,
}
impl Subtree {
    pub fn open(root: &Path) -> io::Result<Self> {
        let file = File::options()
            .access_mode(FILE_LIST_DIRECTORY)
            .custom_flags(
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OVERLAPPED,
            )
            .open(root)?;
        let mut watch = Self {
            file,
            buffer: Box::new(UnsafeCell::new([0; WORDS])),
            request: Box::new(UnsafeCell::new(OVERLAPPED::default())),
            pending: false,
        };
        watch.arm()?;
        Ok(watch)
    }
    fn arm(&mut self) -> io::Result<()> {
        let flags = FILE_NOTIFY_CHANGE_FILE_NAME
            | FILE_NOTIFY_CHANGE_DIR_NAME
            | FILE_NOTIFY_CHANGE_ATTRIBUTES
            | FILE_NOTIFY_CHANGE_SIZE
            | FILE_NOTIFY_CHANGE_LAST_WRITE
            | FILE_NOTIFY_CHANGE_CREATION;
        // SAFETY: the dedicated asynchronous directory handle, aligned buffer
        // and OVERLAPPED live at stable addresses until completion or Drop.
        unsafe {
            self.request.get().write(OVERLAPPED::default());
            if ReadDirectoryChangesW(
                self.file.as_raw_handle(),
                self.buffer.get().cast(),
                (WORDS * 4) as u32,
                1,
                flags,
                std::ptr::null_mut(),
                self.request.get(),
                None,
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
        }
        self.pending = true;
        Ok(())
    }
    // None means lost detail, including a zero-byte overflow completion.
    pub fn poll(&mut self) -> io::Result<Option<Vec<PathBuf>>> {
        let mut count = 0;
        // SAFETY: there is exactly one operation and the output count is live.
        if unsafe {
            GetOverlappedResult(self.file.as_raw_handle(), self.request.get(), &mut count, 0)
        } == 0
        {
            let e = io::Error::last_os_error();
            if e.raw_os_error() == Some(ERROR_IO_INCOMPLETE as i32) {
                return Ok(Some(vec![]));
            }
            return Err(e);
        }
        self.pending = false;
        // SAFETY: completion transferred ownership back to this worker.
        let data = unsafe { &*self.buffer.get() };
        let changes = parse(data, count as usize);
        self.arm()?;
        Ok(changes)
    }
}
impl Drop for Subtree {
    fn drop(&mut self) {
        if self.pending {
            let mut count = 0;
            // SAFETY: always drain completion, including cancellation races,
            // before the backing storage and directory handle can be released.
            unsafe {
                CancelIoEx(self.file.as_raw_handle(), self.request.get());
                GetOverlappedResult(self.file.as_raw_handle(), self.request.get(), &mut count, 1);
            }
        }
    }
}
fn parse(data: &[u32], mut bytes: usize) -> Option<Vec<PathBuf>> {
    let mut out = vec![];
    let mut offset = 0;
    loop {
        let record = data.get(offset..)?;
        if bytes < 12 || bytes > record.len() * 4 || out.len() >= 128 {
            return None;
        }
        let next = record[0] as usize;
        let len = record[2] as usize;
        if len == 0 || !len.is_multiple_of(2) || len > bytes - 12 {
            return None;
        }
        // Case aliases and missing halves of a rename need reconciliation.
        if !matches!(
            record[1],
            FILE_ACTION_ADDED | FILE_ACTION_REMOVED | FILE_ACTION_MODIFIED
        ) {
            return None;
        }
        let units: Vec<_> = record[3..]
            .iter()
            .flat_map(|x| [*x as u16, (*x >> 16) as u16])
            .take(len / 2)
            .collect();
        let p = PathBuf::from(OsString::from_wide(&units));
        if !p.components().all(|c| matches!(c, Component::Normal(_))) {
            return None;
        }
        out.push(p);
        if next == 0 {
            return Some(out);
        }
        if next < 12 + len || next > bytes || !next.is_multiple_of(4) {
            return None;
        }
        bytes -= next;
        offset += next / 4;
    }
}
#[test]
fn overflow_and_rename_require_reconciliation() {
    assert!(parse(&[], 0).is_none());
    assert!(parse(&[0, FILE_ACTION_RENAMED_NEW_NAME, 2, 97], 14).is_none());
    assert_eq!(
        parse(&[0, FILE_ACTION_ADDED, 2, 97], 14),
        Some(vec!["a".into()])
    );
    assert!(parse(&[0, FILE_ACTION_ADDED, 44, 97], 14).is_none());
}
