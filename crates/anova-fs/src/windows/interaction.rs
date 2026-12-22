use super::*;
use anova_core::SelectionSnapshot;
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::ClientToScreen,
        System::Ole::{OleInitialize, OleUninitialize},
        UI::WindowsAndMessaging::*,
    },
    core::{Interface, PCSTR},
};
struct Ole;
impl Drop for Ole {
    fn drop(&mut self) {
        // SAFETY: only constructed after successful initialization on this STA.
        unsafe { OleUninitialize() }
    }
}
// SAFETY: PIDLs are owned, immutable task-allocator byte sequences. The
// producer relinquishes all access before the window thread consumes them.
unsafe impl Send for Items {}
pub struct Items(Vec<*const Common::ITEMIDLIST>);
impl Drop for Items {
    fn drop(&mut self) {
        // SAFETY: each PIDL is owned by this list after a successful parse.
        for p in self.0.drain(..) {
            unsafe { CoTaskMemFree(Some(p.cast())) }
        }
    }
}
fn items(selection: SelectionSnapshot) -> windows::core::Result<IShellItemArray> {
    let ids = parse(selection)?;
    // SAFETY: all PIDLs live until the array has copied them.
    unsafe { SHCreateShellItemArrayFromIDLists(&ids.0) }
}
fn parse(selection: SelectionSnapshot) -> windows::core::Result<Items> {
    let mut ids = Items(vec![]);
    // SAFETY: terminated paths and PIDLs remain valid until the array copies them.
    unsafe {
        for p in selection.paths() {
            let s = wide(&p);
            let mut id = std::ptr::null_mut();
            SHParseDisplayName(PCWSTR(s.as_ptr()), None, &mut id, 0, None)?;
            ids.0.push(id);
        }
        Ok(ids)
    }
}
mod popup;
#[cfg(test)]
use popup::Popup;
pub use popup::{MenuOutcome, background_menu, menu};

type Work = Box<dyn FnOnce() + Send>;
/// One lazy, bounded Shell apartment per window. No COM object crosses the channel.
#[derive(Default)]
pub struct MenuLane(Option<std::sync::mpsc::SyncSender<Work>>);
impl MenuLane {
    fn dispatch(&mut self, work: Work) -> io::Result<()> {
        if self.0.is_none() {
            let (tx, rx) = std::sync::mpsc::sync_channel::<Work>(1);
            std::thread::Builder::new()
                .name("anova-menu".into())
                .spawn(move || {
                    // SAFETY: this worker is a dedicated STA. The guard releases
                    // OLE on this thread after the last callback and its COM objects.
                    if unsafe { OleInitialize(None) }.is_err() {
                        return;
                    }
                    let _ole = Ole;
                    loop {
                        // Service COM calls and provider windows while idle as well
                        // as during the TrackPopupMenuEx modal message loop.
                        let mut msg = MSG::default();
                        for _ in 0..64 {
                            // SAFETY: this is our own thread queue, with a writable
                            // MSG and no borrowed application state across dispatch.
                            unsafe {
                                if !PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                                    break;
                                }
                                if msg.message == WM_QUIT {
                                    return;
                                }
                                let _ = TranslateMessage(&msg);
                                DispatchMessageW(&msg);
                            }
                        }
                        match rx.recv_timeout(std::time::Duration::from_millis(50)) {
                            Ok(task) => task(),
                            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                        }
                    }
                })?;
            self.0 = Some(tx);
        }
        let Some(sender) = self.0.as_ref() else {
            return Err(io::ErrorKind::BrokenPipe.into());
        };
        match sender.try_send(work) {
            Ok(()) => Ok(()),
            Err(std::sync::mpsc::TrySendError::Full(_)) => Err(io::ErrorKind::WouldBlock.into()),
            Err(std::sync::mpsc::TrySendError::Disconnected(_)) => {
                self.0 = None;
                Err(io::ErrorKind::BrokenPipe.into())
            }
        }
    }
    pub fn request(
        &mut self,
        owner: isize,
        x: i32,
        y: i32,
        selection: SelectionSnapshot,
        background: Option<PathBuf>,
    ) -> io::Result<async_channel::Receiver<Result<MenuOutcome, String>>> {
        let (tx, rx) = async_channel::bounded(1);
        self.dispatch(Box::new(move || {
            if tx.is_closed() {
                return;
            }
            let result = match background {
                Some(folder) => background_menu(owner, x, y, folder),
                None => menu(owner, x, y, selection),
            };
            let _ = tx.try_send(result.map_err(|e| e.to_string()));
        }))?;
        Ok(rx)
    }
}

fn is_delete(menu: &IContextMenu, offset: usize) -> bool {
    let mut verb = [0u16; 128];
    // SAFETY: ask first for a canonical UTF-16 verb. Legacy handlers can
    // return E_NOTIMPL or an empty verb and only implement GCS_VERBA.
    unsafe {
        if menu
            .GetCommandString(
                offset,
                GCS_VERBW,
                None,
                windows::core::PSTR(verb.as_mut_ptr().cast()),
                verb.len() as u32,
            )
            .is_ok()
            && verb[0] != 0
        {
            let end = verb.iter().position(|c| *c == 0).unwrap_or(verb.len());
            return String::from_utf16_lossy(&verb[..end]).eq_ignore_ascii_case("delete");
        }
        let mut ansi = [0u8; 128];
        menu.GetCommandString(
            offset,
            GCS_VERBA,
            None,
            windows::core::PSTR(ansi.as_mut_ptr()),
            ansi.len() as u32,
        )
        .is_ok()
            && ansi[..7].eq_ignore_ascii_case(b"delete\0")
    }
}

pub fn prepare_drag(selection: SelectionSnapshot) -> windows::core::Result<Items> {
    // SAFETY: this short-lived worker owns the apartment. Only PIDLs leave it.
    unsafe { OleInitialize(None)? }
    let _ole = Ole;
    parse(selection)
}

struct PendingDrag {
    timer: usize,
    owner: isize,
    ids: Items,
    done: async_channel::Sender<bool>,
}
thread_local! {
    static PENDING:std::cell::RefCell<Option<PendingDrag>>=const{std::cell::RefCell::new(None)};
}
pub fn schedule_drag(owner: isize, ids: Items, done: async_channel::Sender<bool>) -> bool {
    if PENDING.with_borrow(Option::is_some) {
        return false;
    }
    // SAFETY: a thread timer dispatches only after GPUI releases its App borrow.
    let timer = unsafe { SetTimer(None, 0, 10, Some(begin_drag)) };
    if timer == 0 {
        return false;
    }
    PENDING.set(Some(PendingDrag {
        timer,
        owner,
        ids,
        done,
    }));
    true
}
unsafe extern "system" fn begin_drag(_: HWND, _: u32, timer: usize, _: u32) {
    let Some(job) = PENDING.with_borrow_mut(|s| s.take_if(|j| j.timer == timer)) else {
        return;
    };
    // SAFETY: the matching one-shot timer belongs to this thread.
    unsafe {
        let _ = KillTimer(None, timer);
    }
    let _ = job.done.try_send(run_drag(&job).is_ok());
}
fn run_drag(job: &PendingDrag) -> windows::core::Result<()> {
    use windows::Win32::{System::Ole::*, UI::Input::KeyboardAndMouse::*};
    // SAFETY: GPUI initialized OLE on the window thread. Never delete source
    // paths after this loop. An optimized target may already have moved them.
    unsafe {
        let hwnd = HWND(job.owner as _);
        if !IsWindow(Some(hwnd)).as_bool() || GetAsyncKeyState(VK_LBUTTON.0 as i32) >= 0 {
            return Ok(());
        }
        let array = SHCreateShellItemArrayFromIDLists(&job.ids.0)?;
        let data: IDataObject = array.BindToHandler(None, &BHID_DataObject)?;
        let _ = ReleaseCapture();
        SHDoDragDrop(Some(hwnd), &data, None, DROPEFFECT_COPY | DROPEFFECT_MOVE)?;
    }
    Ok(())
}

#[test]
fn shell_binds_single_and_multiple_file_selections() -> io::Result<()> {
    use anova_core::{Filesystem, SelectionState};
    let dir = tempfile::tempdir()?;
    // SAFETY: the isolated test thread releases all interfaces before OLE.
    unsafe {
        OleInitialize(None)?;
        let _ole = Ole;
        for filename in ["one.txt", "two.txt"] {
            std::fs::write(dir.path().join(filename), [])?;
            let files = crate::LocalFilesystem
                .open(&Location(dir.path().into()))
                .map_err(io::Error::other)?
                .map(|e| e.map(std::sync::Arc::new).map_err(io::Error::other))
                .collect::<io::Result<Vec<_>>>()?;
            let mut selection = SelectionState::default();
            selection.select_all(&files);
            let array = items(selection.snapshot())?;
            let menu: IContextMenu = array.BindToHandler(None, &BHID_SFUIObject)?;
            let popup = Popup(CreatePopupMenu()?);
            menu.QueryContextMenu(popup.0, 0, 1, 0x7fff, CMF_NORMAL)
                .ok()?;
            let count = GetMenuItemCount(Some(popup.0));
            assert!(
                (0..count).any(|i| {
                    let id = GetMenuItemID(popup.0, i);
                    (1..=0x7fff).contains(&id) && is_delete(&menu, (id - 1) as usize)
                }),
                "Expected the canonical Delete verb for local files"
            );
            let data: IDataObject = array.BindToHandler(None, &BHID_DataObject)?;
            data.QueryGetData(&FORMATETC {
                cfFormat: 15,
                dwAspect: DVASPECT_CONTENT.0,
                lindex: -1,
                tymed: TYMED_HGLOBAL.0 as u32,
                ..Default::default()
            })
            .ok()?;
        }
    }
    Ok(())
}
