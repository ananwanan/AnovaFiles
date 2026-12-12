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
struct Items(Vec<*const Common::ITEMIDLIST>);
impl Drop for Items {
    fn drop(&mut self) {
        // SAFETY: each PIDL is owned by this list after a successful parse.
        for p in self.0.drain(..) {
            unsafe { CoTaskMemFree(Some(p.cast())) }
        }
    }
}
fn items(selection: SelectionSnapshot) -> windows::core::Result<IShellItemArray> {
    let mut ids = Items(vec![]);
    // SAFETY: terminated paths and PIDLs remain valid until the array copies them.
    unsafe {
        for p in selection.paths() {
            let s = wide(&p);
            let mut id = std::ptr::null_mut();
            SHParseDisplayName(PCWSTR(s.as_ptr()), None, &mut id, 0, None)?;
            ids.0.push(id);
        }
        SHCreateShellItemArrayFromIDLists(&ids.0)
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
pub fn menu(
    owner: isize,
    x: i32,
    y: i32,
    selection: SelectionSnapshot,
) -> windows::core::Result<()> {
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
        if id > 0 {
            let offset = (id - 1) as usize;
            let mut verb = [0u16; 128];
            if menu
                .GetCommandString(
                    offset,
                    GCS_VERBW,
                    None,
                    windows::core::PSTR(verb.as_mut_ptr().cast()),
                    128,
                )
                .is_ok()
            {
                let end = verb.iter().position(|c| *c == 0).unwrap_or(128);
                if String::from_utf16_lossy(&verb[..end]).eq_ignore_ascii_case("delete") {
                    return Err(windows::core::Error::from(E_ABORT));
                }
            }
            menu.InvokeCommand(&CMINVOKECOMMANDINFO {
                cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32,
                hwnd,
                lpVerb: PCSTR(offset as _),
                nShow: SW_SHOWNORMAL.0,
                ..Default::default()
            })?;
        }
        Ok(())
    }
}

pub fn export(owner: isize, selection: SelectionSnapshot) -> windows::core::Result<()> {
    use windows::Win32::System::Ole::*;
    // SAFETY: this thread owns the OLE apartment and data object throughout
    // the modal loop. The Shell target owns any move. Never delete on return.
    unsafe {
        OleInitialize(None)?;
        let _ole = Ole;
        let data: IDataObject = items(selection)?.BindToHandler(None, &BHID_DataObject)?;
        SHDoDragDrop(
            Some(HWND(owner as _)),
            &data,
            None,
            DROPEFFECT_COPY | DROPEFFECT_MOVE,
        )?;
        Ok(())
    }
}
