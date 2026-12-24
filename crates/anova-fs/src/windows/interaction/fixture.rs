use super::*;
use std::{cell::Cell, rc::Rc};
use windows::core::{HRESULT, PSTR, Result, implement};

#[implement(IContextMenu3)]
struct Probe(Rc<Cell<u32>>, Option<HMENU>);
impl IContextMenu_Impl for Probe_Impl {
    fn QueryContextMenu(&self, _: HMENU, _: u32, _: u32, _: u32, _: u32) -> HRESULT {
        E_NOTIMPL
    }
    fn InvokeCommand(&self, command: *const CMINVOKECOMMANDINFO) -> Result<()> {
        // SAFETY: this fixture receives only the production EX structure.
        unsafe {
            if (*command).cbSize as usize != size_of::<CMINVOKECOMMANDINFOEX>() {
                return Err(E_INVALIDARG.into());
            }
            let info = &*command.cast::<CMINVOKECOMMANDINFOEX>();
            if info.lpVerb.0 as usize == 2
                && info.lpVerbW.0 as usize == 2
                && info.fMask == SEE_MASK_UNICODE | CMIC_MASK_PTINVOKE
                && info.ptInvoke == (POINT { x: 21, y: 43 })
            {
                self.0.set(self.0.get() | 16);
                return Ok(());
            }
        }
        Err(E_INVALIDARG.into())
    }
    fn GetCommandString(&self, _: usize, _: u32, _: *const u32, _: PSTR, _: u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
}
impl IContextMenu2_Impl for Probe_Impl {
    fn HandleMenuMsg(&self, _: u32, _: WPARAM, _: LPARAM) -> Result<()> {
        self.0.set(self.0.get() | 32);
        Err(E_NOTIMPL.into())
    }
}
impl IContextMenu3_Impl for Probe_Impl {
    fn HandleMenuMsg2(&self, msg: u32, w: WPARAM, l: LPARAM, result: *mut LRESULT) -> Result<()> {
        use windows::Win32::Graphics::Gdi::{
            COLOR_MENU, COLOR_MENUTEXT, FillRect, GetSysColorBrush,
        };
        use windows::Win32::UI::Controls::{DRAWITEMSTRUCT, MEASUREITEMSTRUCT};
        // SAFETY: the test host forwards synchronous Windows menu callbacks.
        // System-owned item structures and DC remain valid during dispatch.
        unsafe {
            match msg {
                WM_INITMENUPOPUP => {
                    self.0.set(self.0.get() | 1);
                    if let Some(sub) = self.1
                        && sub.0 as usize == w.0
                        && GetMenuItemCount(Some(sub)) == 0
                    {
                        AppendMenuW(sub, MF_OWNERDRAW, 3, None)?;
                    }
                }
                WM_UNINITMENUPOPUP => self.0.set(self.0.get() | 8),
                WM_MENUCHAR => {
                    if !result.is_null() {
                        *result = LRESULT((MNC_SELECT << 16) as isize);
                    }
                    return Ok(());
                }
                WM_MEASUREITEM => {
                    let item = &mut *(l.0 as *mut MEASUREITEMSTRUCT);
                    // Exercise a provider relying on the popup's computed width.
                    item.itemWidth = if self.1.is_some() { 0 } else { 100 };
                    item.itemHeight = 30;
                    self.0.set(self.0.get() | 2);
                }
                WM_DRAWITEM => {
                    let item = &*(l.0 as *const DRAWITEMSTRUCT);
                    let mut accent = item.rcItem;
                    accent.right = accent.left + (accent.right - accent.left) / 2;
                    if FillRect(item.hDC, &item.rcItem, GetSysColorBrush(COLOR_MENU)) != 0
                        && FillRect(item.hDC, &accent, GetSysColorBrush(COLOR_MENUTEXT)) != 0
                    {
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
pub(super) unsafe extern "system" fn close(h: HWND, _: u32, id: usize, _: u32) {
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
        let provider: IContextMenu3 = Probe(calls.clone(), None).into();
        let menu: IContextMenu = provider.cast()?;
        let popup = Popup(CreatePopupMenu()?);
        AppendMenuW(popup.0, MF_OWNERDRAW, 1, None)?;
        let pos = POINT { x: 100, y: 100 };
        let host = Host::new(None, pos, &menu, &popup)?;
        assert_ne!(SetTimer(Some(host.route.hwnd), 1, 750, Some(close)), 0);
        assert_eq!(host.track(pos, None)?, 0);
        eprintln!("dispatch {:?}", host.route.events.borrow());
        assert!(
            host.route
                .events
                .borrow()
                .iter()
                .any(|(m, _)| *m == WM_UNINITMENUPOPUP)
        );
        assert_eq!(calls.get(), 1 | 2 | 4 | 8);
    }
    Ok(())
}

#[test]
#[ignore = "Opens a native nested fixture and navigates it on an interactive desktop"]
fn native_owner_draw_submenu() -> Result<()> {
    // SAFETY: the root takes ownership of the child on a successful append.
    unsafe {
        OleInitialize(None)?;
        let _ole = Ole;
        let main = Popup(CreatePopupMenu()?);
        let child = Popup(CreatePopupMenu()?);
        AppendMenuW(main.0, MF_STRING, 1, w!("Ordinary"))?;
        AppendMenuW(main.0, MF_POPUP, child.0.0 as usize, w!("Dynamic"))?;
        let child = std::mem::ManuallyDrop::new(child);
        let calls = Rc::new(Cell::new(0));
        let provider: IContextMenu3 = Probe(calls.clone(), Some(child.0)).into();
        let menu = provider.cast()?;
        let trial = super::provider::exercise(&menu, &main, Some(1), true)?;
        assert!(trial.painted);
        assert_eq!(calls.get(), 1 | 2 | 4 | 8);
    }
    Ok(())
}

#[test]
fn nested_messages_ignore_foreign_menus_and_route_each_event_once() -> Result<()> {
    // SAFETY: test-owned HWND and menus are synchronous on this STA.
    unsafe {
        OleInitialize(None)?;
        let _ole = Ole;
        let main = Popup(CreatePopupMenu()?);
        let other = Popup(CreatePopupMenu()?);
        let child = Popup(CreatePopupMenu()?);
        AppendMenuW(main.0, MF_POPUP, child.0.0 as usize, w!("Dynamic"))?;
        let child = std::mem::ManuallyDrop::new(child);
        let calls = Rc::new(Cell::new(0));
        let provider: IContextMenu3 = Probe(calls.clone(), Some(child.0)).into();
        let menu: IContextMenu = provider.cast()?;
        let host = Host::new(None, POINT::default(), &menu, &main)?;
        let h = host.route.hwnd;
        assert!(Host::new(None, POINT::default(), &menu, &other).is_err());
        SendMessageW(h, WM_INITMENUPOPUP, Some(WPARAM(other.0.0 as _)), None);
        SendMessageW(h, WM_MENUCHAR, None, Some(LPARAM(other.0.0 as _)));
        let mut item = MEASUREITEMSTRUCT {
            CtlType: ODT_MENU,
            itemID: 3,
            ..Default::default()
        };
        SendMessageW(h, WM_MEASUREITEM, None, Some(LPARAM((&raw mut item) as _)));
        let mut draw = DRAWITEMSTRUCT {
            CtlType: ODT_MENU,
            hwndItem: HWND(child.0.0),
            itemID: 3,
            ..Default::default()
        };
        SendMessageW(h, WM_DRAWITEM, None, Some(LPARAM((&raw mut draw) as _)));
        assert!(host.route.events.borrow().is_empty());
        SendMessageW(h, WM_INITMENUPOPUP, Some(WPARAM(child.0.0 as _)), None);
        assert_eq!(GetMenuItemCount(Some(child.0)), 1);
        draw.itemData = 77;
        SendMessageW(h, WM_DRAWITEM, None, Some(LPARAM((&raw mut draw) as _)));
        draw.itemData = 0;
        draw.hwndItem = HWND(main.0.0);
        SendMessageW(h, WM_DRAWITEM, None, Some(LPARAM((&raw mut draw) as _)));
        assert_eq!(host.route.events.borrow().len(), 1);
        let l = Some(LPARAM((&raw mut item) as _));
        assert_eq!(SendMessageW(h, WM_MEASUREITEM, None, l), LRESULT(1));
        assert_eq!((item.itemWidth, item.itemHeight), (0, 30));
        assert_eq!(
            SendMessageW(
                h,
                WM_MENUCHAR,
                Some(WPARAM(65)),
                Some(LPARAM(child.0.0 as _))
            ),
            LRESULT((MNC_SELECT << 16) as _)
        );
        SendMessageW(h, WM_UNINITMENUPOPUP, Some(WPARAM(child.0.0 as _)), None);
        assert_eq!(host.route.events.borrow().len(), 4);
        assert_eq!(calls.get(), 1 | 2 | 8);
        DestroyWindow(h)?;
        assert!(host.route.destroyed.get());
        drop(host);
        assert!(ACTIVE.with_borrow(Weak::upgrade).is_none());
        drop(menu);
        drop(provider);
        assert_eq!(Rc::strong_count(&calls), 1);
    }
    Ok(())
}

#[test]
fn validate_identity_and_numeric_unicode_verb_before_invocation() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("selection.txt");
    std::fs::write(&path, b"one")?;
    let target = super::inventory::sample(dir.path(), &["selection.txt"])?;
    let before = target.identities()?;
    let calls = Rc::new(Cell::new(0));
    let provider: IContextMenu3 = Probe(calls.clone(), None).into();
    let menu = provider.cast()?;
    let invoke = |id| {
        resolve(
            &menu,
            &target,
            &before,
            HWND::default(),
            POINT { x: 21, y: 43 },
            3,
            id,
        )
    };
    assert!(invoke(0).is_err());
    assert!(invoke(4).is_err());
    assert_eq!(calls.get(), 0);
    assert!(matches!(invoke(3)?, MenuOutcome::Finished));
    assert_eq!(calls.get(), 16);
    calls.set(0);
    std::fs::rename(&path, dir.path().join("old.txt"))?;
    std::fs::write(&path, b"two")?;
    assert!(matches!(invoke(3)?, MenuOutcome::Changed));
    assert_eq!(calls.get(), 0);
    Ok(())
}

#[implement(IContextMenu2)]
struct Legacy(Rc<Cell<u32>>);
impl IContextMenu_Impl for Legacy_Impl {
    fn QueryContextMenu(&self, _: HMENU, _: u32, _: u32, _: u32, _: u32) -> HRESULT {
        E_NOTIMPL
    }
    fn InvokeCommand(&self, _: *const CMINVOKECOMMANDINFO) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn GetCommandString(
        &self,
        _: usize,
        mode: u32,
        _: *const u32,
        out: PSTR,
        capacity: u32,
    ) -> Result<()> {
        if mode != GCS_VERBA || capacity < 7 {
            return Err(E_NOTIMPL.into());
        }
        // SAFETY: the caller supplied at least seven bytes, including NUL.
        unsafe {
            std::ptr::copy_nonoverlapping(c"Delete".as_ptr().cast::<u8>(), out.0, 7);
        }
        Ok(())
    }
}
impl IContextMenu2_Impl for Legacy_Impl {
    fn HandleMenuMsg(&self, msg: u32, _: WPARAM, _: LPARAM) -> Result<()> {
        self.0.set(self.0.get() + 1);
        if msg == WM_UNINITMENUPOPUP {
            return Err(E_NOTIMPL.into());
        }
        Ok(())
    }
}

#[test]
fn legacy_v2_uses_win32_draw_result_and_ansi_delete() -> Result<()> {
    let calls = Rc::new(Cell::new(0));
    let provider: IContextMenu2 = Legacy(calls.clone()).into();
    let menu = provider.cast()?;
    assert!(is_delete(&menu, 0));
    let handler = Handler::new(&menu);
    // SAFETY: this private probe ignores message payloads.
    let send = |m| unsafe { handler.dispatch(m, WPARAM(0), LPARAM(0)) };
    assert_eq!(send(WM_MEASUREITEM), Some(LRESULT(1)));
    assert_eq!(send(WM_DRAWITEM), Some(LRESULT(1)));
    assert_eq!(send(WM_INITMENUPOPUP), Some(LRESULT(0)));
    assert_eq!(send(WM_MENUCHAR), None);
    assert_eq!(send(WM_UNINITMENUPOPUP), None);
    assert_eq!(calls.get(), 4);
    Ok(())
}
