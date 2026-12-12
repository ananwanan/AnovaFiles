use super::clipboard;
use anova_core::{ClipboardMode, ClipboardState};
use std::{
    cell::{Cell, RefCell},
    io,
    path::PathBuf,
    rc::Rc,
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::ScreenToClient,
        System::{Com::*, Ole::*, SystemServices::*},
    },
    core::{Ref, Result, implement},
};

#[derive(Default, Clone)]
pub struct Zones(Rc<RefCell<Vec<(RECT, PathBuf)>>>);
impl Zones {
    pub fn clear(&self) {
        self.0.borrow_mut().clear()
    }
    pub fn add(&self, edges: [i32; 4], folder: PathBuf) {
        let [left, top, right, bottom] = edges;
        self.0.borrow_mut().push((
            RECT {
                left,
                top,
                right,
                bottom,
            },
            folder,
        ))
    }
}
pub struct Incoming(Vec<u8>, ClipboardMode, PathBuf);
impl Incoming {
    pub fn decode(self) -> io::Result<(ClipboardState, PathBuf)> {
        Ok((clipboard::decode(&self.0, self.1)?, self.2))
    }
}
#[implement(IDropTarget)]
struct Receiver {
    hwnd: HWND,
    zones: Zones,
    supported: Cell<bool>,
    queue: async_channel::Sender<Incoming>,
}
fn format() -> FORMATETC {
    FORMATETC {
        cfFormat: 15,
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
        ..Default::default()
    }
}
fn choose(keys: MODIFIERKEYS_FLAGS, allowed: DROPEFFECT) -> DROPEFFECT {
    let shift = keys.contains(MK_SHIFT);
    let ctrl = keys.contains(MK_CONTROL);
    if shift && !ctrl && allowed.contains(DROPEFFECT_MOVE) {
        DROPEFFECT_MOVE
    } else if !shift && allowed.contains(DROPEFFECT_COPY) {
        DROPEFFECT_COPY
    } else {
        DROPEFFECT_NONE
    }
}
impl Receiver {
    fn hit(&self, pt: &POINTL) -> Option<PathBuf> {
        if !self.supported.get() || self.queue.is_full() || self.queue.is_closed() {
            return None;
        }
        let mut p = POINT { x: pt.x, y: pt.y };
        // SAFETY: coordinates are local storage, HWND is registered for this callback.
        unsafe { ScreenToClient(self.hwnd, &mut p).ok().ok()? }
        self.zones
            .0
            .try_borrow()
            .ok()?
            .iter()
            .find(|(r, _)| p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom)
            .map(|(_, p)| p.clone())
    }
}
#[allow(non_snake_case)]
impl IDropTarget_Impl for Receiver_Impl {
    fn DragEnter(
        &self,
        obj: Ref<'_, IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        // SAFETY: borrowed IDataObject and FORMATETC are valid through the call.
        self.supported
            .set(unsafe { obj.ok()?.QueryGetData(&format()) == S_OK });
        self.DragOver(keys, pt, effect)
    }
    fn DragOver(
        &self,
        keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        // SAFETY: OLE supplies an in/out effect for this call only.
        let out = unsafe { effect.as_mut() }.ok_or(E_POINTER)?;
        *out = if self.hit(pt).is_some() {
            choose(keys, *out)
        } else {
            DROPEFFECT_NONE
        };
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        self.supported.set(false);
        Ok(())
    }
    fn Drop(
        &self,
        obj: Ref<'_, IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        // SAFETY: OLE supplies a live output slot. Release the fetched medium once,
        // after copying its bounded bytes. No COM pointer crosses a thread boundary.
        unsafe {
            let out = effect.as_mut().ok_or(E_POINTER)?;
            let requested = choose(keys, *out);
            *out = DROPEFFECT_NONE;
            let folder = self.hit(pt);
            self.supported.set(false);
            let Some(folder) = folder else { return Ok(()) };
            if requested == DROPEFFECT_NONE {
                return Ok(());
            }
            let mut medium = obj.ok()?.GetData(&format())?;
            let bytes = if medium.tymed == TYMED_HGLOBAL.0 as u32 {
                clipboard::copy_memory(medium.u.hGlobal).ok()
            } else {
                None
            };
            ReleaseStgMedium(&mut medium);
            let mode = if requested == DROPEFFECT_MOVE {
                ClipboardMode::Cut
            } else {
                ClipboardMode::Copy
            };
            // The asynchronous M2 job owns source removal for a move. Returning MOVE
            // here would let an untrusted source delete before conflicts are resolved.
            if let Some(bytes) = bytes
                && self.queue.try_send(Incoming(bytes, mode, folder)).is_ok()
            {
                if mode == ClipboardMode::Copy {
                    *out = DROPEFFECT_COPY;
                }
                // Some sources expose a read-only object. The return effect
                // remains non-destructive even if the advisory format fails.
                let _ = clipboard::performed(obj.ok()?, out.0);
            }
            Ok(())
        }
    }
}

pub fn install(hwnd: isize, zones: Zones) -> Result<async_channel::Receiver<Incoming>> {
    let hwnd = HWND(hwnd as _);
    let (tx, rx) = async_channel::bounded(1);
    let target: IDropTarget = Receiver {
        hwnd,
        zones,
        supported: Cell::new(false),
        queue: tx,
    }
    .into();
    // SAFETY: called once on GPUI's initialized OLE thread after window creation.
    // GPUI revokes the current target immediately before destroying this HWND.
    unsafe {
        RevokeDragDrop(hwnd)?;
        RegisterDragDrop(hwnd, &target)?;
    }
    Ok(rx)
}
#[test]
fn never_upgrade_a_copy_to_a_move() {
    let both = DROPEFFECT_COPY | DROPEFFECT_MOVE;
    assert_eq!(choose(MK_CONTROL, both), DROPEFFECT_COPY);
    assert_eq!(choose(MK_SHIFT, both), DROPEFFECT_MOVE);
    assert_eq!(choose(MK_SHIFT, DROPEFFECT_COPY), DROPEFFECT_NONE);
    assert_eq!(choose(MK_SHIFT | MK_CONTROL, both), DROPEFFECT_NONE);
}
