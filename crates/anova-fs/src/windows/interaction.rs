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
unsafe extern "system" fn messages(
    h: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    data: usize,
) -> LRESULT {
    // SAFETY: installed only during synchronous tracking on the owning thread.
    unsafe {
        if matches!(
            msg,
            WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR
        ) {
            let menu = &*(data as *const IContextMenu);
            let mut result = LRESULT(0);
            if let Ok(v) = menu.cast::<IContextMenu3>() {
                if v.HandleMenuMsg2(msg, w, l, Some(&mut result)).is_ok() {
                    return result;
                }
            } else if let Ok(v) = menu.cast::<IContextMenu2>()
                && v.HandleMenuMsg(msg, w, l).is_ok()
            {
                return result;
            }
        }
        DefSubclassProc(h, msg, w, l)
    }
}
struct Popup(HMENU);
impl Drop for Popup {
    fn drop(&mut self) {
        // SAFETY: created on this thread and never assigned to a window.
        unsafe {
            let _ = DestroyMenu(self.0);
        }
    }
}
struct Host(HWND);
impl Drop for Host {
    fn drop(&mut self) {
        // SAFETY: thread-local ephemeral popup owner.
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}
fn is_delete(menu: &IContextMenu, offset: usize) -> bool {
    let mut verb = [0u16; 128];
    // SAFETY: GCS_VERBW writes at most the supplied number of UTF-16 units.
    if unsafe {
        menu.GetCommandString(
            offset,
            GCS_VERBW,
            None,
            windows::core::PSTR(verb.as_mut_ptr().cast()),
            verb.len() as u32,
        )
    }
    .is_err()
    {
        return false;
    }
    let end = verb.iter().position(|c| *c == 0).unwrap_or(verb.len());
    String::from_utf16_lossy(&verb[..end]).eq_ignore_ascii_case("delete")
}

pub enum MenuOutcome {
    Dismissed,
    Finished,
    ConfirmRecycle,
}

pub fn menu(
    owner: isize,
    x: i32,
    y: i32,
    selection: SelectionSnapshot,
) -> windows::core::Result<MenuOutcome> {
    if selection.requires_validation() {
        for entry in selection.entries() {
            crate::operations::check_hit(entry)
                .map_err(|_| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))?
        }
    }
    // SAFETY: all COM objects, the popup and the subclass are scoped to this STA.
    // Only ClientToScreen and the OS owner relationship borrow the app HWND.
    unsafe {
        OleInitialize(None)?;
        let _ole = Ole;
        let hwnd = HWND(owner as _);
        let mut pos = POINT { x, y };
        ClientToScreen(hwnd, &mut pos).ok()?;
        let array = items(selection)?;
        let menu: IContextMenu = array.BindToHandler(None, &BHID_SFUIObject)?;
        let popup = Popup(CreatePopupMenu()?);
        menu.QueryContextMenu(popup.0, 0, 1, 0x7fff, CMF_NORMAL)
            .ok()?;
        let host = Host(CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("STATIC"),
            None,
            WS_POPUP,
            pos.x,
            pos.y,
            0,
            0,
            Some(hwnd),
            None,
            None,
            None,
        )?);
        SetWindowSubclass(host.0, Some(messages), 1, (&raw const menu) as usize).ok()?;
        let _ = SetForegroundWindow(host.0);
        let id = TrackPopupMenu(
            popup.0,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            pos.x,
            pos.y,
            None,
            host.0,
            None,
        )
        .0;
        let _ = RemoveWindowSubclass(host.0, Some(messages), 1);
        let _ = SetForegroundWindow(hwnd);
        if id <= 0 {
            return Ok(MenuOutcome::Dismissed);
        }
        {
            let offset = (id - 1) as usize;
            if is_delete(&menu, offset) {
                return Ok(MenuOutcome::ConfirmRecycle);
            }
            menu.InvokeCommand(&CMINVOKECOMMANDINFO {
                cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32,
                hwnd,
                lpVerb: PCSTR(offset as _),
                nShow: SW_SHOWNORMAL.0,
                ..Default::default()
            })?;
        }
        Ok(MenuOutcome::Finished)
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

#[cfg(test)]
mod owner_draw {
    use super::*;
    use std::{cell::Cell, rc::Rc};
    use windows::core::{HRESULT, PSTR, Result, implement};

    #[implement(IContextMenu3)]
    struct Probe(Rc<Cell<u32>>);
    impl IContextMenu_Impl for Probe_Impl {
        fn QueryContextMenu(&self, _: HMENU, _: u32, _: u32, _: u32, _: u32) -> HRESULT {
            E_NOTIMPL
        }
        fn InvokeCommand(&self, _: *const CMINVOKECOMMANDINFO) -> Result<()> {
            Err(E_NOTIMPL.into())
        }
        fn GetCommandString(&self, _: usize, _: u32, _: *const u32, _: PSTR, _: u32) -> Result<()> {
            Err(E_NOTIMPL.into())
        }
    }
    impl IContextMenu2_Impl for Probe_Impl {
        fn HandleMenuMsg(&self, _: u32, _: WPARAM, _: LPARAM) -> Result<()> {
            Err(E_NOTIMPL.into())
        }
    }
    impl IContextMenu3_Impl for Probe_Impl {
        fn HandleMenuMsg2(
            &self,
            msg: u32,
            _: WPARAM,
            l: LPARAM,
            result: *mut LRESULT,
        ) -> Result<()> {
            use windows::Win32::Graphics::Gdi::{COLOR_MENU, FillRect, GetSysColorBrush};
            use windows::Win32::UI::Controls::{DRAWITEMSTRUCT, MEASUREITEMSTRUCT};
            // SAFETY: the test host forwards synchronous Windows menu callbacks.
            // System-owned item structures and DC remain valid during dispatch.
            unsafe {
                match msg {
                    WM_INITMENUPOPUP => self.0.set(self.0.get() | 1),
                    WM_MEASUREITEM => {
                        let item = &mut *(l.0 as *mut MEASUREITEMSTRUCT);
                        item.itemWidth = 100;
                        item.itemHeight = 30;
                        self.0.set(self.0.get() | 2);
                    }
                    WM_DRAWITEM => {
                        let item = &*(l.0 as *const DRAWITEMSTRUCT);
                        if FillRect(item.hDC, &item.rcItem, GetSysColorBrush(COLOR_MENU)) != 0 {
                            self.0.set(self.0.get() | 4);
                        }
                    }
                    _ => return Err(E_NOTIMPL.into()),
                }
                if !result.is_null() {
                    *result = LRESULT(1);
                }
            }
            Ok(())
        }
    }
    unsafe extern "system" fn close(h: HWND, _: u32, id: usize, _: u32) {
        // SAFETY: timer belongs to the test popup on this STA.
        unsafe {
            let _ = KillTimer(Some(h), id);
            let _ = EndMenu();
        }
    }
    #[test]
    #[ignore = "Opens a native owner-drawn menu on an interactive desktop"]
    fn native_owner_draw() -> Result<()> {
        // SAFETY: the window and subclass never outlive the interface on this STA.
        unsafe {
            OleInitialize(None)?;
            let _ole = Ole;
            let calls = Rc::new(Cell::new(0));
            let provider: IContextMenu3 = Probe(calls.clone()).into();
            let menu: IContextMenu = provider.cast()?;
            let popup = Popup(CreatePopupMenu()?);
            AppendMenuW(popup.0, MF_OWNERDRAW, 1, None)?;
            let host = Host(CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("STATIC"),
                None,
                WS_POPUP,
                100,
                100,
                0,
                0,
                None,
                None,
                None,
                None,
            )?);
            SetWindowSubclass(host.0, Some(messages), 1, (&raw const menu) as usize).ok()?;
            assert_ne!(SetTimer(Some(host.0), 1, 750, Some(close)), 0);
            let _ = TrackPopupMenu(popup.0, TPM_RETURNCMD, 100, 100, None, host.0, None);
            RemoveWindowSubclass(host.0, Some(messages), 1).ok()?;
            assert_eq!(calls.get(), 7);
        }
        Ok(())
    }
}
