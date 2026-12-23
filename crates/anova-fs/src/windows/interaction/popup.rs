//! A single classic Shell popup on its own STA. Never lend a COM pointer to GPUI.
use super::*;
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};
use windows::{
    Win32::UI::Controls::{DRAWITEMSTRUCT, MEASUREITEMSTRUCT, ODT_MENU},
    core::{Error, Result},
};

const FIRST: u32 = 1;
const LAST: u32 = 0x7fff;
const SUBCLASS: usize = 1;

pub(super) struct Popup(pub(super) HMENU);
impl Drop for Popup {
    fn drop(&mut self) {
        // SAFETY: this owns only the root. DestroyMenu also destroys its submenus.
        // Shell bitmaps, icons, item data and paint DCs are borrowed.
        unsafe {
            let _ = DestroyMenu(self.0);
        }
    }
}

impl Popup {
    fn query(menu: &IContextMenu) -> Result<(Self, u32)> {
        // SAFETY: caller owns the STA and menu. The HRESULT low word is the
        // highest assigned command offset plus one, including sparse ranges.
        unsafe {
            let popup = Self(CreatePopupMenu()?);
            let hr = menu.QueryContextMenu(popup.0, 0, FIRST, LAST, CMF_NORMAL);
            hr.ok()?;
            let commands = (hr.0 as u32) & 0xffff;
            if commands > LAST - FIRST + 1 || GetMenuItemCount(Some(popup.0)) <= 0 {
                return Err(E_FAIL.into());
            }
            Ok((popup, commands))
        }
    }
}

// Re-read the hierarchy on each notification. Providers can populate a
// previously empty submenu during WM_INITMENUPOPUP or replace it entirely.
fn contains(root: HMENU, mut matches: impl FnMut(HMENU) -> bool) -> bool {
    let mut pending = vec![(root, 0)];
    let mut budget = 32768;
    while let Some((menu, depth)) = pending.pop() {
        if matches(menu) {
            return true;
        }
        // SAFETY: borrowed handles stay on the owner thread. No callbacks
        // are dispatched while traversing. Bound cycles in malformed menus.
        unsafe {
            if depth < 32 {
                for i in 0..GetMenuItemCount(Some(menu)) {
                    if budget == 0 {
                        return false;
                    }
                    budget -= 1;
                    let child = GetSubMenu(menu, i);
                    if !child.is_invalid() {
                        pending.push((child, depth + 1));
                    }
                }
            }
        }
    }
    false
}

enum Handler {
    V3(IContextMenu3),
    V2(IContextMenu2),
    Plain,
}

impl Handler {
    fn new(menu: &IContextMenu) -> Self {
        if let Ok(v) = menu.cast() {
            Self::V3(v)
        } else if let Ok(v) = menu.cast() {
            Self::V2(v)
        } else {
            Self::Plain
        }
    }

    unsafe fn dispatch(&self, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        // SAFETY: keep the COM references on their apartment and pass the
        // original synchronous message parameters. windows-rs .ok() also
        // accepts S_FALSE, so retain the raw HRESULT for both interfaces.
        unsafe {
            let mut result = LRESULT(0);
            let hr = match self {
                Handler::V3(v) => (v.vtable().HandleMenuMsg2)(v.as_raw(), msg, w, l, &mut result),
                Handler::V2(v) if msg != WM_MENUCHAR => {
                    if matches!(msg, WM_MEASUREITEM | WM_DRAWITEM) {
                        result = LRESULT(1);
                    }
                    (v.vtable().HandleMenuMsg)(v.as_raw(), msg, w, l)
                }
                _ => return None,
            };
            (hr == S_OK).then_some(result)
        }
    }
}

// WM_MEASUREITEM omits the HMENU. Match the full item key even for a
// WM_DRAWITEM that names an owned menu. A handler can replace an entry
// while the popup is live or reuse the same command ID in another submenu.
fn drawable(menu: HMENU, id: u32, data: usize) -> Option<(u32, bool)> {
    let mut info = MENUITEMINFOW {
        cbSize: size_of::<MENUITEMINFOW>() as u32,
        fMask: MIIM_ID | MIIM_DATA | MIIM_FTYPE | MIIM_BITMAP,
        ..Default::default()
    };
    // SAFETY: query the borrowed menu by position on its owner STA. Item
    // data is an opaque value. Do not dereference it or own the bitmap.
    unsafe {
        (0..GetMenuItemCount(Some(menu))).find_map(|i| {
            let pos = i as u32;
            GetMenuItemInfoW(menu, pos, true, &mut info).ok()?;
            let owner_draw = info.fType.contains(MFT_OWNERDRAW);
            (info.wID == id
                && info.dwItemData == data
                && (owner_draw || info.hbmpItem == HBMMENU_CALLBACK))
                .then_some((pos, owner_draw))
        })
    }
}

struct Route {
    hwnd: HWND,
    root: HMENU,
    handler: Handler,
    destroyed: Cell<bool>,
    #[cfg(test)]
    events: RefCell<Vec<(u32, Option<LRESULT>)>>,
}

impl Route {
    unsafe fn owns(&self, msg: u32, w: WPARAM, l: LPARAM) -> bool {
        let is_ours = |h| contains(self.root, |menu| menu == h);
        match msg {
            WM_INITMENUPOPUP | WM_UNINITMENUPOPUP => is_ours(HMENU(w.0 as _)),
            WM_MENUCHAR => is_ours(HMENU(l.0 as _)),
            WM_DRAWITEM if w.0 == 0 && l.0 != 0 => {
                // SAFETY: synchronous menu notification, valid until we return.
                let draw = unsafe { &*(l.0 as *const DRAWITEMSTRUCT) };
                let menu = HMENU(draw.hwndItem.0);
                draw.CtlType == ODT_MENU
                    && is_ours(menu)
                    && drawable(menu, draw.itemID, draw.itemData).is_some()
            }
            WM_MEASUREITEM if w.0 == 0 && l.0 != 0 => {
                // SAFETY: same lifetime. MEASUREITEMSTRUCT has no HMENU, so
                // check the item ID and data against the live menu tree.
                let item = unsafe { &*(l.0 as *const MEASUREITEMSTRUCT) };
                item.CtlType == ODT_MENU
                    && contains(self.root, |menu| {
                        drawable(menu, item.itemID, item.itemData).is_some()
                    })
            }
            _ => false,
        }
    }
}

// A nested Shell message pump can destroy the host while COM is executing.
// Upgrade a weak reference for one dispatch and release the TLS borrow before
// calling out. No pointer to a stack frame is ever registered with Windows.
thread_local! {
    static ACTIVE: RefCell<Weak<Route>> = const { RefCell::new(Weak::new()) };
}

unsafe extern "system" fn messages(
    h: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    // SAFETY: same-thread comctl32 subclass. Do not process messages from
    // other hosts or call default processing after reentrant destruction.
    unsafe {
        if let Some(route) = ACTIVE.with_borrow(Weak::upgrade)
            && route.hwnd == h
        {
            if msg == WM_NCDESTROY {
                route.destroyed.set(true);
                let _ = RemoveWindowSubclass(h, Some(messages), id);
            } else if route.owns(msg, w, l) {
                let handled = route.handler.dispatch(msg, w, l);
                #[cfg(test)]
                {
                    route.events.borrow_mut().push((msg, handled));
                    provider::observe(&route, msg, w, l, handled);
                }
                if let Some(result) = handled {
                    return result;
                }
                if route.destroyed.get() {
                    return LRESULT(0);
                }
            }
        }
        DefSubclassProc(h, msg, w, l)
    }
}

struct Host<'a> {
    route: Rc<Route>,
    _popup: &'a Popup,
}

impl<'a> Host<'a> {
    fn new(owner: Option<HWND>, pos: POINT, menu: &IContextMenu, popup: &'a Popup) -> Result<Self> {
        let handler = Handler::new(menu);
        if ACTIVE.with_borrow(|v| v.strong_count() != 0) {
            return Err(E_UNEXPECTED.into());
        }
        // SAFETY: the temporary window and subclass are owned by this STA.
        unsafe {
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("STATIC"),
                None,
                WS_POPUP,
                pos.x,
                pos.y,
                0,
                0,
                owner,
                None,
                None,
                None,
            )?;
            let host = Self {
                route: Rc::new(Route {
                    hwnd,
                    handler,
                    root: popup.0,
                    destroyed: Cell::new(false),
                    #[cfg(test)]
                    events: RefCell::default(),
                }),
                _popup: popup,
            };
            ACTIVE.set(Rc::downgrade(&host.route));
            SetWindowSubclass(hwnd, Some(messages), SUBCLASS, 0).ok()?;
            Ok(host)
        }
    }

    fn track(&self, pos: POINT, owner: Option<HWND>) -> Result<u32> {
        let h = self.route.hwnd;
        // SAFETY: synchronous tracking, using physical screen coordinates.
        // The owning app defers window close while a menu is in flight.
        unsafe {
            let _ = SetForegroundWindow(h);
            let id = TrackPopupMenuEx(
                self.route.root,
                (TPM_RETURNCMD | TPM_RIGHTBUTTON).0,
                pos.x,
                pos.y,
                h,
                None,
            )
            .0;
            if self.route.destroyed.get() {
                return Err(E_ABORT.into());
            }
            if let Some(owner) = owner
                && GetForegroundWindow() == h
                && IsWindow(Some(owner)).as_bool()
            {
                let _ = SetForegroundWindow(owner);
            }
            Ok(id as u32)
        }
    }
}
impl Drop for Host<'_> {
    fn drop(&mut self) {
        if !self.route.destroyed.get() {
            // SAFETY: thread-local host. Remove even after a cancelled popup.
            unsafe {
                let h = self.route.hwnd;
                let _ = RemoveWindowSubclass(h, Some(messages), SUBCLASS);
                let _ = DestroyWindow(h);
            }
        }
    }
}

pub enum MenuOutcome {
    Dismissed,
    Finished,
    ConfirmRecycle,
    Changed,
}

enum Target {
    Selection(SelectionSnapshot),
    Background(PathBuf),
}

impl Target {
    fn identities(&self) -> io::Result<Vec<(u32, u64)>> {
        match self {
            Self::Selection(selection) => selection
                .entries()
                .map(|entry| {
                    if selection.requires_validation() {
                        crate::operations::check_hit(entry)?;
                    }
                    identity(&entry.id.0)
                })
                .collect(),
            Self::Background(folder) => Ok(vec![identity(folder)?]),
        }
    }

    fn bind(&self, owner: HWND) -> Result<IContextMenu> {
        // SAFETY: terminated native path or copied PIDLs. A background menu
        // binds to the folder itself, never to its entry in the parent.
        unsafe {
            match self {
                Self::Selection(selection) => {
                    let array = items(selection.clone())?;
                    array.BindToHandler(None, &BHID_SFUIObject)
                }
                Self::Background(path) => {
                    let name = wide(path);
                    let item: IShellItem =
                        SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None)?;
                    let folder: IShellFolder = item.BindToHandler(None, &BHID_SFObject)?;
                    folder.CreateViewObject(owner)
                }
            }
        }
    }
}

pub fn menu(owner: isize, x: i32, y: i32, selection: SelectionSnapshot) -> Result<MenuOutcome> {
    show(
        HWND(owner as _),
        POINT { x, y },
        Target::Selection(selection),
    )
}

pub fn background_menu(owner: isize, x: i32, y: i32, folder: PathBuf) -> Result<MenuOutcome> {
    show(HWND(owner as _), POINT { x, y }, Target::Background(folder))
}

fn show(owner: HWND, mut pos: POINT, target: Target) -> Result<MenuOutcome> {
    let before = target.identities().map_err(|_| Error::from(E_FAIL))?;
    // SAFETY: the calling worker owns the apartment. Drop the popup and
    // release the menu before OleUninitialize on all return paths.
    unsafe {
        OleInitialize(None)?;
        let _ole = Ole;
        ClientToScreen(owner, &mut pos).ok()?;
        let menu = target.bind(owner)?;
        let (popup, commands) = Popup::query(&menu)?;
        let id = Host::new(Some(owner), pos, &menu, &popup)?.track(pos, Some(owner))?;
        if id == 0 {
            return Ok(MenuOutcome::Dismissed);
        }
        if !IsWindow(Some(owner)).as_bool() {
            return Err(E_ABORT.into());
        }
        resolve(&menu, &target, &before, owner, pos, commands, id)
    }
}

fn resolve(
    menu: &IContextMenu,
    target: &Target,
    before: &[(u32, u64)],
    owner: HWND,
    pos: POINT,
    commands: u32,
    id: u32,
) -> Result<MenuOutcome> {
    if !(FIRST..FIRST + commands).contains(&id) {
        return Err(E_INVALIDARG.into());
    }
    let offset = (id - FIRST) as usize;
    let delete = is_delete(menu, offset);
    if target.identities().ok().as_deref() != Some(before) {
        return Ok(MenuOutcome::Changed);
    }
    if delete {
        return match target {
            Target::Selection(_) => Ok(MenuOutcome::ConfirmRecycle),
            Target::Background(_) => Err(E_INVALIDARG.into()),
        };
    }
    // SAFETY: only a validated menu-relative ID is passed to this STA's provider.
    unsafe {
        let info = CMINVOKECOMMANDINFOEX {
            cbSize: size_of::<CMINVOKECOMMANDINFOEX>() as u32,
            fMask: SEE_MASK_UNICODE | CMIC_MASK_PTINVOKE,
            hwnd: owner,
            lpVerb: PCSTR(offset as _),
            lpVerbW: PCWSTR(offset as _),
            ptInvoke: pos,
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        // CMINVOKECOMMANDINFOEX has the CMINVOKECOMMANDINFO prefix. Both
        // numeric verbs are offsets relative to the QueryContextMenu base ID.
        menu.InvokeCommand((&raw const info).cast())?;
        Ok(MenuOutcome::Finished)
    }
}

#[cfg(test)]
#[path = "fixture.rs"]
mod fixture;

#[cfg(test)]
#[path = "inventory.rs"]
mod inventory;

#[cfg(test)]
#[path = "provider.rs"]
mod provider;
