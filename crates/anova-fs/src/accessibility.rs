//! Read-only Windows UI Automation bridge for the active GPUI surface.
//! The native callback never borrows GPUI or synchronously invokes a UI action.
use std::sync::{
    Arc, RwLock,
    atomic::{AtomicBool, Ordering},
};
use windows::{
    Win32::{
        Foundation::*,
        System::{
            Com::SAFEARRAY,
            Ole::{SafeArrayCreateVector, SafeArrayDestroy, SafeArrayPutElement},
            Variant::{VARIANT, VT_I4},
        },
        UI::{
            Accessibility::*,
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::{GetForegroundWindow, WM_GETOBJECT, WM_NCDESTROY},
        },
    },
    core::{Error, HRESULT, IUnknown, Result, implement},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    Edit,
    List,
    Row {
        position: i32,
        count: i32,
        selected: bool,
    },
    Document,
    Group,
    Status,
    Dialog,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Region {
    pub id: i32,
    pub role: Role,
    pub name: String,
    pub status: String,
    pub focused: bool,
}

impl Region {
    fn parent(&self) -> i32 {
        if matches!(self.role, Role::Row { .. }) {
            FILES_ID
        } else {
            0
        }
    }
}

pub const FILES_ID: i32 = 3;

struct State {
    hwnd: isize,
    connected: AtomicBool,
    regions: RwLock<Vec<Region>>,
}

#[derive(Clone)]
pub struct Bridge(Arc<State>);
const SUBCLASS_ID: usize = 0x414e5549;

impl Bridge {
    /// Install once on the window thread while the application owns the HWND.
    pub fn attach(handle: isize) -> Result<Self> {
        let state = Arc::new(State {
            hwnd: handle,
            connected: AtomicBool::new(true),
            regions: RwLock::default(),
        });
        let data = Arc::into_raw(state.clone());
        // SAFETY: SetWindowSubclass rejects foreign threads. This reference
        // transfers to WM_NCDESTROY only on successful registration.
        unsafe {
            if let Err(error) = SetWindowSubclass(
                HWND(handle as _),
                Some(messages),
                SUBCLASS_ID,
                data as usize,
            )
            .ok()
            {
                drop(Arc::from_raw(data));
                return Err(error);
            }
        }
        Ok(Self(state))
    }

    pub fn publish(&self, regions: Vec<Region>) {
        let Ok(mut current) = self.0.regions.try_write() else {
            return;
        };
        if *current == regions {
            return;
        }
        let new = regions.iter().find(|r| r.focused);
        let notify = new
            .filter(|r| Some(*r) != current.iter().find(|r| r.focused))
            .map(|r| r.id);
        *current = regions;
        drop(current);
        // SAFETY: The provider has no pointers to UI objects. Never hold the
        // snapshot lock across calls into UI Automation, which may reenter.
        unsafe {
            if let Some(id) = notify
                && UiaClientsAreListening().as_bool()
                && GetForegroundWindow() == self.hwnd()
            {
                let element = self.simple(id);
                let _ = UiaRaiseAutomationEvent(&element, UIA_AutomationFocusChangedEventId);
            }
        }
    }
    fn hwnd(&self) -> HWND {
        HWND(self.0.hwnd as _)
    }
    fn simple(&self, id: i32) -> IRawElementProviderSimple {
        Element {
            bridge: self.clone(),
            id,
        }
        .into()
    }
    fn fragment(&self, id: i32) -> IRawElementProviderFragment {
        Element {
            bridge: self.clone(),
            id,
        }
        .into()
    }
    fn regions(&self) -> Result<std::sync::RwLockReadGuard<'_, Vec<Region>>> {
        if !self.0.connected.load(Ordering::Acquire) {
            return Err(unavailable());
        }
        self.0.regions.read().map_err(|_| unavailable())
    }
}

fn unavailable() -> Error {
    Error::from_hresult(HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32))
}

unsafe extern "system" fn messages(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    let raw = data as *const State;
    // SAFETY: The successful subclass registration owns one strong reference.
    // Clone before reentrant calls. Only final destruction takes that reference.
    unsafe {
        if msg == WM_GETOBJECT && l.0 as i32 == UiaRootObjectId {
            Arc::increment_strong_count(raw);
            let bridge = Bridge(Arc::from_raw(raw));
            return UiaReturnRawElementProvider(hwnd, w, l, &bridge.simple(0));
        }
        if msg == WM_NCDESTROY {
            let _ = RemoveWindowSubclass(hwnd, Some(messages), id);
            let state = Arc::from_raw(raw);
            state.connected.store(false, Ordering::Release);
            UiaReturnRawElementProvider(
                hwnd,
                WPARAM(0),
                LPARAM(0),
                None::<&IRawElementProviderSimple>,
            );
        }
        DefSubclassProc(hwnd, msg, w, l)
    }
}

#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IRawElementProviderFragmentRoot
)]
struct Element {
    bridge: Bridge,
    id: i32,
}

impl IRawElementProviderSimple_Impl for Element_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider)
    }
    fn GetPatternProvider(&self, _: UIA_PATTERN_ID) -> Result<IUnknown> {
        Err(Error::empty())
    }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        if self.id != 0 {
            return Err(Error::empty());
        }
        drop(self.bridge.regions()?);
        // SAFETY: Only the fragment root is backed by this application HWND.
        unsafe { UiaHostProviderFromHwnd(self.bridge.hwnd()) }
    }
    fn GetPropertyValue(&self, property: UIA_PROPERTY_ID) -> Result<VARIANT> {
        let regions = self.bridge.regions()?;
        if self.id == 0 {
            return Ok(if property == UIA_NamePropertyId {
                "AnovaFiles".into()
            } else {
                VARIANT::default()
            });
        }
        let item = regions
            .iter()
            .find(|s| s.id == self.id)
            .ok_or_else(unavailable)?;
        if let Role::Row {
            position,
            count,
            selected,
        } = item.role
        {
            if property == UIA_PositionInSetPropertyId {
                return Ok(position.into());
            }
            if property == UIA_SizeOfSetPropertyId {
                return Ok(count.into());
            }
            if property == UIA_SelectionItemIsSelectedPropertyId {
                return Ok(selected.into());
            }
        }
        let value = if property == UIA_ControlTypePropertyId {
            let role = match item.role {
                Role::Edit => UIA_EditControlTypeId,
                Role::List => UIA_ListControlTypeId,
                Role::Row { .. } => UIA_ListItemControlTypeId,
                Role::Document => UIA_DocumentControlTypeId,
                Role::Group => UIA_GroupControlTypeId,
                Role::Status => UIA_StatusBarControlTypeId,
                Role::Dialog => UIA_PaneControlTypeId,
            };
            VARIANT::from(role.0)
        } else if property == UIA_NamePropertyId {
            item.name.as_str().into()
        } else if property == UIA_ItemStatusPropertyId || property == UIA_HelpTextPropertyId {
            item.status.as_str().into()
        } else if property == UIA_AutomationIdPropertyId {
            format!("AnovaRegion{}", self.id).as_str().into()
        } else if property == UIA_HasKeyboardFocusPropertyId {
            // SAFETY: Only compares a borrowed foreground handle.
            (item.focused && unsafe { GetForegroundWindow() } == self.bridge.hwnd()).into()
        } else if property == UIA_IsKeyboardFocusablePropertyId {
            (item.role != Role::Status).into()
        } else if property == UIA_IsEnabledPropertyId
            || property == UIA_IsContentElementPropertyId
            || property == UIA_IsControlElementPropertyId
        {
            true.into()
        } else {
            VARIANT::default()
        };
        Ok(value)
    }
}

impl IRawElementProviderFragment_Impl for Element_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let regions = self.bridge.regions()?;
        let item = if direction == NavigateDirection_FirstChild {
            regions.iter().find(|r| r.parent() == self.id)
        } else if direction == NavigateDirection_LastChild {
            regions.iter().rfind(|r| r.parent() == self.id)
        } else if self.id == 0 {
            None
        } else {
            let i = regions
                .iter()
                .position(|s| s.id == self.id)
                .ok_or_else(unavailable)?;
            let parent = regions[i].parent();
            if direction == NavigateDirection_Parent {
                return Ok(self.bridge.fragment(parent));
            }
            if direction == NavigateDirection_NextSibling {
                regions[i + 1..].iter().find(|r| r.parent() == parent)
            } else if direction == NavigateDirection_PreviousSibling {
                regions[..i].iter().rfind(|r| r.parent() == parent)
            } else {
                None
            }
        };
        item.map(|r| self.bridge.fragment(r.id))
            .ok_or_else(Error::empty)
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        if self.id == 0 {
            return Ok(std::ptr::null_mut());
        }
        // SAFETY: Two initialized i32 elements in a VT_I4 vector. Ownership
        // transfers to COM on success. Free it here on any insertion failure.
        unsafe {
            let array = SafeArrayCreateVector(VT_I4, 0, 2);
            if array.is_null() {
                return Err(Error::from_hresult(E_OUTOFMEMORY));
            }
            for (i, n) in [UiaAppendRuntimeId as i32, self.id].iter().enumerate() {
                if let Err(e) =
                    SafeArrayPutElement(array, &(i as i32), std::ptr::from_ref(n).cast())
                {
                    let _ = SafeArrayDestroy(array);
                    return Err(e);
                }
            }
            Ok(array)
        }
    }
    fn BoundingRectangle(&self) -> Result<UiaRect> {
        Ok(UiaRect::default())
    }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }
    fn SetFocus(&self) -> Result<()> {
        Err(Error::from_hresult(E_NOTIMPL))
    }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(Element {
            bridge: self.bridge.clone(),
            id: 0,
        }
        .into())
    }
}

impl IRawElementProviderFragmentRoot_Impl for Element_Impl {
    fn ElementProviderFromPoint(&self, _: f64, _: f64) -> Result<IRawElementProviderFragment> {
        Ok(self.bridge.fragment(0))
    }
    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        self.bridge
            .regions()?
            .iter()
            .find(|r| r.focused)
            .map(|r| self.bridge.fragment(r.id))
            .ok_or_else(Error::empty)
    }
}
