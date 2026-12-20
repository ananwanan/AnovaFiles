use super::*;
use anova_core::{ClipboardMode, ClipboardState};
use std::{collections::BTreeSet, sync::Arc};
use windows::Win32::{
    Foundation::{GlobalFree, HGLOBAL, HWND},
    System::{DataExchange::*, Memory::*},
};

const HDROP: u32 = 15;
const LIMIT: usize = 64 * 1024 * 1024;
pub fn sequence() -> u32 {
    // SAFETY: no parameters or borrowed storage.
    unsafe { GetClipboardSequenceNumber() }
}
struct Open;
impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: only constructed after a successful open on this thread.
        unsafe {
            let _ = CloseClipboard();
        }
    }
}
fn open(owner: isize, expected: Option<u32>) -> io::Result<Open> {
    // SAFETY: the OS validates the borrowed window handle.
    unsafe { OpenClipboard(Some(HWND(owner as _))) }?;
    let guard = Open;
    if expected.is_some_and(|id| id == 0 || id != sequence()) {
        return Err(io::Error::other("Clipboard changed"));
    }
    Ok(guard)
}
struct Block(HGLOBAL);
impl Drop for Block {
    fn drop(&mut self) {
        // SAFETY: unpublished allocation, unlocked.
        unsafe {
            let _ = GlobalFree(Some(self.0));
        }
    }
}
impl Block {
    fn new(data: &[u8]) -> io::Result<Self> {
        // SAFETY: fresh movable block of the exact byte count, copied while locked.
        unsafe {
            let block = Self(GlobalAlloc(GMEM_MOVEABLE, data.len())?);
            let ptr = GlobalLock(block.0);
            if ptr.is_null() {
                return Err(io::Error::last_os_error());
            }
            std::ptr::copy_nonoverlapping(data.as_ptr(), ptr.cast(), data.len());
            let _ = GlobalUnlock(block.0);
            Ok(block)
        }
    }
    fn put(self, format: u32) -> io::Result<()> {
        // SAFETY: clipboard is open. Ownership passes only on success.
        unsafe { SetClipboardData(format, Some(HANDLE(self.0.0))) }?;
        std::mem::forget(self);
        Ok(())
    }
}
fn get(_: &Open, format: u32) -> io::Result<Vec<u8>> {
    // SAFETY: only used with global-memory formats while the clipboard is open.
    // Copy before unlocking and never free the clipboard owner's allocation.
    unsafe { copy_memory(HGLOBAL(GetClipboardData(format)?.0)) }
}
pub(super) fn copy_memory(h: HGLOBAL) -> io::Result<Vec<u8>> {
    // SAFETY: callers own the medium or keep the clipboard open. GlobalSize
    // bounds the copy and GlobalLock keeps movable storage pinned.
    unsafe {
        let len = GlobalSize(h);
        if !(1..=LIMIT).contains(&len) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let ptr = GlobalLock(h);
        if ptr.is_null() {
            return Err(io::Error::last_os_error());
        }
        let data = std::slice::from_raw_parts(ptr.cast::<u8>(), len).to_vec();
        let _ = GlobalUnlock(h);
        Ok(data)
    }
}
fn encode(board: &ClipboardState) -> io::Result<Vec<u8>> {
    let mut data = vec![0; 20];
    data[0] = 20;
    data[16] = 1;
    for path in board.paths.iter() {
        for unit in wide(path) {
            data.extend(unit.to_le_bytes())
        }
        if data.len() > LIMIT - 2 {
            return Err(io::Error::other("Clipboard exceeds 64 MiB"));
        }
    }
    data.extend([0, 0]);
    Ok(data)
}
pub(super) fn decode(data: &[u8], mode: ClipboardMode) -> io::Result<ClipboardState> {
    let bad = io::ErrorKind::InvalidData;
    if data.len() < 24 || data.len() > LIMIT || data[16..20] == [0; 4] {
        return Err(bad.into());
    }
    let start = u32::from_le_bytes(data[..4].try_into().map_err(|_| bad)?) as usize;
    if start < 20 || !start.is_multiple_of(2) {
        return Err(bad.into());
    }
    let mut paths = BTreeSet::new();
    let mut buf = vec![];
    for pair in data.get(start..).ok_or(bad)?.as_chunks::<2>().0 {
        let unit = u16::from_le_bytes([pair[0], pair[1]]);
        if unit != 0 {
            buf.push(unit);
            if buf.len() > 32767 {
                return Err(bad.into());
            }
            continue;
        }
        if buf.is_empty() {
            if paths.is_empty() {
                return Err(bad.into());
            }
            return Ok(ClipboardState {
                mode,
                paths: Arc::new(paths),
            });
        }
        let p = PathBuf::from(OsString::from_wide(&buf));
        if !p.is_absolute() || p.file_name().is_none() || paths.len() >= 1_000_000 {
            return Err(bad.into());
        }
        paths.insert(p);
        buf.clear();
    }
    Err(bad.into())
}
pub(super) fn performed(object: &IDataObject, effect: u32) -> io::Result<()> {
    let block = Block::new(&effect.to_le_bytes())?;
    // SAFETY: synchronous SetData with fRelease=false borrows the unlocked
    // storage. Providers which retain the effect must copy it.
    unsafe {
        let id = RegisterClipboardFormatW(CFSTR_PERFORMEDDROPEFFECT);
        if id == 0 {
            return Err(io::Error::last_os_error());
        }
        let format = FORMATETC {
            cfFormat: id as u16,
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
            ..Default::default()
        };
        let medium = STGMEDIUM {
            tymed: format.tymed,
            u: STGMEDIUM_0 { hGlobal: block.0 },
            ..Default::default()
        };
        object.SetData(&format, &medium, false)?;
    }
    Ok(())
}

fn preferred() -> io::Result<u32> {
    // SAFETY: static terminated string.
    let format = unsafe { RegisterClipboardFormatW(w!("Preferred DropEffect")) };
    if format == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(format)
}
pub fn publish_paths(
    owner: isize,
    snapshot: anova_core::SelectionSnapshot,
    version: Option<u32>,
) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    let mut bytes = Vec::new();
    for path in snapshot.iter_paths() {
        if !bytes.is_empty() {
            bytes.extend_from_slice(&[13, 0, 10, 0]);
        }
        for unit in path.as_os_str().encode_wide() {
            if bytes.len() >= LIMIT - 2 || unit == 0 {
                return Err(io::Error::other("Invalid or oversized path list"));
            }
            bytes.extend_from_slice(&unit.to_le_bytes())
        }
    }
    if bytes.is_empty() {
        return Err(io::Error::other("Select paths first"));
    }
    bytes.extend_from_slice(&[0, 0]);
    let text = Block::new(&bytes)?;
    let _guard = open(owner, version)?;
    // SAFETY: The clipboard is exclusively open and its version was checked.
    unsafe { EmptyClipboard() }?;
    text.put(13) // CF_UNICODETEXT
}
pub fn publish(owner: isize, board: &ClipboardState, version: Option<u32>) -> io::Result<u32> {
    let format = preferred()?;
    let files = Block::new(&encode(board)?)?;
    let effect = Block::new(&[
        if board.mode == ClipboardMode::Cut {
            2
        } else {
            1
        },
        0,
        0,
        0,
    ])?;
    let _open = open(owner, version)?;
    // SAFETY: exclusively open, version checked before replacing contents.
    unsafe { EmptyClipboard() }?;
    if !board.paths.is_empty() {
        files.put(HDROP)?;
        effect.put(format)?
    }
    Ok(sequence())
}
pub fn read(owner: isize, version: u32) -> io::Result<(ClipboardState, u32)> {
    let format = preferred()?;
    let guard = open(owner, Some(version))?;
    let data = get(&guard, HDROP)?;
    // SAFETY: registered format, no pointer arguments.
    let mode = if unsafe { IsClipboardFormatAvailable(format) }.is_ok() {
        let effect = get(&guard, format)?;
        match effect.get(..4) {
            Some([2, 0, 0, 0]) => ClipboardMode::Cut,
            Some([1 | 3 | 5 | 7, 0, 0, 0]) => ClipboardMode::Copy,
            _ => return Err(io::ErrorKind::Unsupported.into()),
        }
    } else {
        ClipboardMode::Copy
    };
    let current = sequence();
    drop(guard);
    Ok((decode(&data, mode)?, current))
}
#[test]
fn drop_list_round_trip() {
    let board = ClipboardState {
        mode: ClipboardMode::Cut,
        paths: Arc::new(
            [
                PathBuf::from(r"C:\資料"),
                PathBuf::from(OsString::from_wide(&[68, 58, 92, 0xd800])),
            ]
            .into(),
        ),
    };
    let data = encode(&board).unwrap();
    for i in 0..data.len() {
        assert!(decode(&data[..i], board.mode).is_err())
    }
    assert_eq!(decode(&data, board.mode).unwrap().paths, board.paths);
}

#[test]
#[ignore = "Creates a private window station in a dedicated test subprocess"]
fn million_path_clipboard() -> io::Result<()> {
    use windows::Win32::UI::WindowsAndMessaging::*;
    const CHILD: &str = "ANOVA_BOARD_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let status = std::process::Command::new(std::env::current_exe()?)
            .args(["--ignored", "million_path_clipboard", "--nocapture"])
            .env(CHILD, "1")
            .status()?;
        assert!(status.success());
        return Ok(());
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn CreateWindowStationW(
            name: *const u16,
            flags: u32,
            access: u32,
            attributes: *const std::ffi::c_void,
        ) -> isize;
        fn GetUserObjectInformationW(
            handle: isize,
            index: i32,
            buffer: *mut u32,
            len: u32,
            needed: *mut u32,
        ) -> i32;
        fn SetProcessWindowStation(station: isize) -> i32;
        fn CreateDesktopW(
            name: *const u16,
            device: *const u16,
            mode: *const std::ffi::c_void,
            flags: u32,
            access: u32,
            attributes: *const std::ffi::c_void,
        ) -> isize;
        fn SetThreadDesktop(desktop: isize) -> i32;
    }
    // SAFETY: only this subprocess switches station. A non-interactive station
    // isolates the clipboard. All handles die with the dedicated process.
    let owner = unsafe {
        use std::ptr::null;

        let station = CreateWindowStationW(null(), 0, 0x02000000, null());
        if station == 0 || SetProcessWindowStation(station) == 0 {
            return Err(io::Error::last_os_error());
        }
        // UOI_FLAGS returns two BOOLs and the station flags (WSF_VISIBLE = 1).
        let mut flags = [0u32; 3];
        if GetUserObjectInformationW(station, 1, flags.as_mut_ptr(), 12, std::ptr::null_mut()) == 0
        {
            return Err(io::Error::last_os_error());
        }
        assert_eq!(flags[2] & 1, 0, "Refusing interactive clipboard");
        let desk = CreateDesktopW(w!("test").as_ptr(), null(), null(), 0, 0x02000000, null());
        if desk == 0 || SetThreadDesktop(desk) == 0 {
            return Err(io::Error::last_os_error());
        }
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("STATIC"),
            None,
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        )?
        .0 as isize
    };
    let mut selection = anova_core::SelectionState::default();
    let units = [68, 58, 92, 0xd800, 0x4e2d];
    let native = PathBuf::from(OsString::from_wide(&units));
    selection.select(
        Arc::new(anova_core::FileEntry {
            identity: None,
            id: anova_core::EntryId(native),
            name: Default::default(),
            kind: EntryKind::File,
            size: None,
            modified: None,
            hidden: false,
        }),
        false,
    );
    publish_paths(owner, selection.snapshot(), None)?;
    {
        let guard = open(owner, Some(sequence()))?;
        let bytes = get(&guard, 13)?;
        let expected: Vec<_> = units
            .into_iter()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        assert!(bytes.starts_with(&expected));
    }
    let make = |prefix: &str| ClipboardState {
        mode: ClipboardMode::Cut,
        paths: Arc::new(
            (0..1_000_000)
                .map(|i| PathBuf::from(format!(r"D:\{prefix}\{i:06}")))
                .collect(),
        ),
    };
    let board = make("anova");
    let now = std::time::Instant::now();
    publish(owner, &board, None)?;
    let version = sequence();
    let (got, _) = read(owner, version)?;
    assert_eq!(got.mode, board.mode);
    assert!(got.paths == board.paths);
    println!("Million paths read and compared in {:?}", now.elapsed());
    drop(got);
    drop(board);
    let huge = make("anova-over-limit-fixture");
    let err = publish(owner, &huge, Some(version)).unwrap_err();
    assert!(err.to_string().contains("64 MiB"));
    assert_eq!(sequence(), version);
    Ok(())
}
