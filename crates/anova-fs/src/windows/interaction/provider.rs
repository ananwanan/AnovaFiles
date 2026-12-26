//! Registration-free compatibility probe. The external provider lives only
//! alongside a private copy of the test executable with an activation manifest.
use super::*;
use windows::{
    Win32::{
        Graphics::Gdi::GetPixel,
        System::LibraryLoader::{GetModuleHandleW, GetProcAddress},
        UI::HiDpi::GetDpiForWindow,
    },
    core::{GUID, HRESULT, s},
};

const PROVIDER: GUID = GUID::from_u128(0xa7e4c9f1_3d82_4b6e_9c15_2f8a6d5e1b93);

fn can_unload() -> Result<HRESULT> {
    // SAFETY: this probe runs alone on the COM apartment. Query only the
    // standard, no-argument HRESULT export of the already loaded provider.
    unsafe {
        let dll = GetModuleHandleW(w!("CmmShellExt.dll"))?;
        let export = GetProcAddress(dll, s!("DllCanUnloadNow")).ok_or(E_FAIL)?;
        let check: unsafe extern "system" fn() -> HRESULT = std::mem::transmute(export);
        Ok(check())
    }
}

#[derive(Default, Debug)]
struct Trace {
    data: usize,
    submenu: usize,
    size: (u32, u32),
    draws: usize,
    ink: bool,
    opened: bool,
    highlighted: bool,
    closed: bool,
    step: usize,
}

thread_local! {
    static TRACE: RefCell<Option<Trace>> = const { RefCell::new(None) };
}

pub(super) unsafe fn observe(msg: u32, w: WPARAM, l: LPARAM, result: Option<LRESULT>) {
    TRACE.with_borrow_mut(|trace| {
        let Some(t) = trace else { return };
        // SAFETY: called synchronously only for owned notifications after
        // dispatch. Read the returned dimensions and borrowed paint DC now.
        unsafe {
            match msg {
                WM_MEASUREITEM if result == Some(LRESULT(1)) => {
                    let m = &*(l.0 as *const MEASUREITEMSTRUCT);
                    if m.itemData == t.data && m.itemID == FIRST {
                        t.size = (m.itemWidth, m.itemHeight);
                    }
                }
                WM_DRAWITEM if result == Some(LRESULT(1)) => {
                    let d = &*(l.0 as *const DRAWITEMSTRUCT);
                    if d.itemData != t.data || d.itemID != FIRST {
                        return;
                    }
                    t.draws += 1;
                    let r = d.rcItem;
                    let y = (r.top + r.bottom) / 2;
                    let bg = GetPixel(d.hDC, r.left + 2, y).0;
                    // Skip the provider's 32px thumbnail and the submenu arrow.
                    t.ink |= bg != u32::MAX
                        && (r.left + 48..r.right - 24).any(|x| {
                            let pixel = GetPixel(d.hDC, x, y).0;
                            pixel != u32::MAX && pixel != bg
                        });
                }
                WM_INITMENUPOPUP if w.0 == t.submenu => t.opened = result.is_some(),
                WM_UNINITMENUPOPUP if w.0 == t.submenu => t.closed = result.is_some(),
                _ => {}
            }
        }
    });
}

unsafe extern "system" fn navigate(hwnd: HWND, _: u32, id: usize, _: u32) {
    // SAFETY: only post navigation to this STA's own popup. Never invoke a
    // verb. A timeout forcibly cancels and fails the navigation assertions.
    unsafe {
        let key = TRACE.with_borrow_mut(|trace| {
            let t = trace.as_mut()?;
            t.step += 1;
            if t.opened && !t.closed {
                let menu = HMENU(t.submenu as _);
                t.highlighted |= (0..2).any(|i| {
                    let state = GetMenuState(menu, i, MF_BYPOSITION);
                    state != u32::MAX && state & MF_HILITE.0 != 0
                });
            }
            [0x28, 0x27, 0x28, 0x25, 0x1b].get(t.step - 1).copied()
        });
        if let Some(key) = key {
            let _ = PostMessageW(Some(hwnd), WM_KEYDOWN, WPARAM(key), LPARAM(1));
        } else {
            let _ = KillTimer(Some(hwnd), id);
            let _ = EndMenu();
        }
    }
}

fn cycle(target: &Target, owner: HWND) -> Result<Trace> {
    let menu = inventory::bind(target, Some(&PROVIDER))?;
    let (popup, commands) = Popup::query(&menu)?;
    let root = popup.0;
    let pos = POINT { x: 180, y: 180 };
    let host = Host::new(Some(owner), pos, &menu, &popup)?;
    let hwnd = host.route.hwnd;
    let mut item = MENUITEMINFOW {
        cbSize: size_of::<MENUITEMINFOW>() as u32,
        fMask: MIIM_FTYPE | MIIM_SUBMENU | MIIM_ID | MIIM_DATA,
        ..Default::default()
    };
    // SAFETY: real selection data, popup, timer, HWND and provider stay
    // on one apartment until tracking ends. Validate destruction afterwards.
    unsafe {
        GetMenuItemInfoW(root, 0, true, &mut item)?;
        assert!(matches!(host.route.handler, Handler::V3(_)));
        assert_eq!(can_unload()?, S_FALSE);
        let dpi = GetDpiForWindow(hwnd);
        assert_ne!(dpi, 0);
        assert_eq!(dpi, GetDpiForWindow(owner));
        assert!(item.fType.contains(MFT_OWNERDRAW));
        assert_ne!(item.dwItemData, 0);
        assert_eq!(
            (commands, item.wID, GetMenuItemCount(Some(item.hSubMenu))),
            (3, FIRST, 2)
        );
        TRACE.set(Some(Trace {
            data: item.dwItemData,
            submenu: item.hSubMenu.0 as usize,
            ..Default::default()
        }));
        assert_ne!(SetTimer(Some(hwnd), 1, 65, Some(navigate)), 0);
        let id = host.track(pos, Some(owner))?;
        let _ = KillTimer(Some(hwnd), 1);
        let mut trace = TRACE.take().ok_or(E_FAIL)?;
        trace.data = 0;
        trace.submenu = 0;
        assert_eq!(id, 0);
        assert_eq!(trace.step, 5, "{trace:?}");
        assert!(
            trace.size.0 >= 212 && trace.size.1 >= 40 && trace.ink,
            "{trace:?}"
        );
        assert!(
            trace.opened && trace.highlighted && trace.closed,
            "{trace:?}"
        );
        assert_eq!(GetForegroundWindow(), owner);
        drop(host);
        drop(popup);
        drop(menu);
        assert_eq!(can_unload()?, S_OK);
        assert!(!IsWindow(Some(hwnd)).as_bool());
        assert!(!IsMenu(root).as_bool() && !IsMenu(item.hSubMenu).as_bool());
        assert!(ACTIVE.with_borrow(Weak::upgrade).is_none());
        Ok(trace)
    }
}

#[test]
#[ignore = "Run only with docs/validation/m9.7/provider.ps1 on an interactive desktop"]
fn independent_provider() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let owner: isize = std::env::var("ANOVA_TEST_OWNER")?.parse()?;
    let cycles: usize = std::env::var("ANOVA_TEST_CYCLES")?.parse()?;
    assert!((16..=256).contains(&cycles));
    let dir = tempfile::tempdir()?;
    let folder = dir.path().join("selection");
    std::fs::create_dir(&folder)?;
    for name in ["alpha.txt", "雪.txt"] {
        std::fs::write(folder.join(name), b"sentinel")?;
    }
    let target = std::sync::Arc::new(inventory::sample(dir.path(), &["selection"])?);
    let mut lane = MenuLane::default();
    let mut warm = None;
    for n in 1..=cycles {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let target = target.clone();
        lane.dispatch(Box::new(move || {
            let _ = tx.send(cycle(&target, HWND(owner as _)));
        }))?;
        let trace = rx.recv_timeout(std::time::Duration::from_secs(10))??;
        if n == 1 {
            println!(
                "root/0 id=1 MFT_OWNERDRAW data!=0 children=2 IContextMenu3 DllCanUnloadNow=S_FALSE->S_OK measure={:?} draws={} ink={} submenu open/highlight/close={}/{}/{} Escape step={}",
                trace.size,
                trace.draws,
                trace.ink,
                trace.opened,
                trace.highlighted,
                trace.closed,
                trace.step
            );
        }
        // Keep the cold sample visible. As in shell_menu_cycles, allow
        // thumbnail and input services to initialize before measuring drift.
        if n == 2 || n == 8 || n == cycles || n % 16 == 0 {
            let sample = inventory::resources()?;
            println!("cycles={n} (GDI,USER,handles)={sample:?}");
            if n == 2 {
                continue;
            }
            let base = warm.get_or_insert(sample);
            assert!(sample.0 <= base.0 + 2 && sample.1 <= base.1 + 2 && sample.2 <= base.2 + 8);
        }
    }
    for name in ["alpha.txt", "雪.txt"] {
        assert_eq!(std::fs::read(folder.join(name))?, b"sentinel");
    }
    Ok(())
}
