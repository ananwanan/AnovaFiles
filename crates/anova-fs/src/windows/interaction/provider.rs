//! Real Windows tracking only. No registration, global input or verb invocation.
use super::*;
use windows::Win32::{
    Graphics::Gdi::GetPixel,
    UI::Input::KeyboardAndMouse::{VK_DOWN, VK_ESCAPE, VK_HOME, VK_LEFT, VK_RIGHT},
};
use windows::core::GUID;

#[derive(Default)]
pub(super) struct Trial {
    measurements: Vec<(u32, usize, u32)>,
    pub(super) painted: bool,
    entered: bool,
    left: bool,
    target: Option<(u32, HMENU)>,
    ticks: u32,
    escaped: bool,
    verbose: bool,
}

thread_local! {
    static TRIAL: RefCell<Option<Trial>> = const { RefCell::new(None) };
}

// SAFETY: used only after routing an owned synchronous message. Neither
// the system's drawing context nor the item pointers escape this callback.
pub(super) unsafe fn observe(
    route: &Route,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    result: Option<LRESULT>,
) {
    TRIAL.with_borrow_mut(|current| {
        let Some(t) = current else { return };
        // SAFETY: route.owns checked the message and payload before dispatch.
        unsafe {
            match msg {
                WM_INITMENUPOPUP | WM_UNINITMENUPOPUP => {
                    if t.target.is_some_and(|(_, sub)| sub.0 as usize == w.0) {
                        if msg == WM_INITMENUPOPUP {
                            t.entered = true;
                        } else {
                            t.left = true;
                        }
                    }
                }
                WM_MEASUREITEM => {
                    let m = &*(l.0 as *const MEASUREITEMSTRUCT);
                    let genuine = contains(route.root, |menu| {
                        matches!(drawable(menu, m.itemID, m.itemData), Some((_, true)))
                    });
                    if t.verbose {
                        println!("MEASURE id={} owner={genuine} {}x{} result={result:?}",
                            m.itemID, m.itemWidth, m.itemHeight);
                    }
                    // Bandizip requests a 140-pixel row with width zero.
                    // USER sizes that row to the rest of the popup. Require
                    // the reported height and a real, nonempty painted area.
                    if genuine && result.is_some() && m.itemHeight > 0 {
                        t.measurements.push((m.itemID, m.itemData, m.itemHeight));
                    }
                }
                WM_DRAWITEM => {
                    let d = &*(l.0 as *const DRAWITEMSTRUCT);
                    let menu = HMENU(d.hwndItem.0);
                    let Some((position, true)) = drawable(menu, d.itemID, d.itemData) else { return };
                    let r = d.rcItem;
                    let width = r.right - r.left;
                    let height = r.bottom - r.top;
                    let mut first = None;
                    let mut varied = false;
                    // Read only the provider's item rectangle. Never store pixels.
                    if width > 0 && height > 0 && !d.hDC.is_invalid() {
                        'rows: for y in 0..16 {
                            for x in 0..32 {
                                let color = GetPixel(d.hDC, r.left + x * width / 32, r.top + y * height / 16);
                                if color.0 != u32::MAX && *first.get_or_insert(color) != color {
                                    varied = true;
                                    break 'rows;
                                }
                            }
                        }
                    }
                    if t.verbose {
                        println!("DRAW id={} position={position} root={} {width}x{height} varied={varied} result={result:?}",
                            d.itemID, menu == route.root);
                    }
                    t.painted |= result.is_some()
                        && varied
                        && t.measurements.contains(&(d.itemID, d.itemData, height as u32));
                }
                _ => {}
            }
        }
    });
}

unsafe extern "system" fn navigate(h: HWND, _: u32, timer: usize, _: u32) {
    // SAFETY: this timer is scoped to the tracking HWND on this test STA.
    // Post only navigation keys to the test window. Never use global input.
    unsafe {
        let Some(route) = ACTIVE.with_borrow(Weak::upgrade) else {
            return;
        };
        if route.hwnd != h {
            return;
        }
        let key = TRIAL.with_borrow_mut(|current| {
            let t = current.as_mut()?;
            t.ticks += 1;
            if t.ticks > 80 || t.escaped {
                return None;
            }
            if let Some((index, _)) = t.target {
                if !t.entered {
                    let state = GetMenuState(route.root, index, MF_BYPOSITION);
                    if state == u32::MAX {
                        return None;
                    }
                    return Some(if state & MFS_HILITE.0 != 0 {
                        VK_RIGHT
                    } else if t.ticks == 1 {
                        VK_HOME
                    } else {
                        VK_DOWN
                    });
                }
                if !t.left {
                    return Some(VK_LEFT);
                }
            }
            t.escaped = true;
            Some(VK_ESCAPE)
        });
        if let Some(key) = key
            && PostMessageW(Some(h), WM_KEYDOWN, WPARAM(key.0 as usize), LPARAM(1)).is_ok()
        {
            return;
        }
        let _ = KillTimer(Some(h), timer);
        TRIAL.with_borrow_mut(|v| {
            if let Some(t) = v {
                t.escaped = false;
            }
        });
        let _ = EndMenu();
    }
}

pub(super) fn exercise(
    menu: &IContextMenu,
    popup: &Popup,
    submenu: Option<u32>,
    verbose: bool,
) -> Result<Trial> {
    let pos = POINT { x: 32, y: 32 };
    let host = Host::new(None, pos, menu, popup)?;
    let hwnd = host.route.hwnd;
    // SAFETY: all borrowed handles are valid during this modal call. The
    // fallback timer cannot pass as a successful keyboard cancellation.
    let trial = unsafe {
        let target = submenu.map(|index| (index, GetSubMenu(popup.0, index as i32)));
        if let Some((_, child)) = target {
            assert!(IsMenu(child).as_bool());
        }
        assert_ne!(SetTimer(Some(hwnd), 1, 85, Some(navigate)), 0);
        TRIAL.set(Some(Trial {
            target,
            verbose,
            ..Default::default()
        }));
        let outcome = host.track(pos, None);
        let _ = KillTimer(Some(hwnd), 1);
        let trial = TRIAL.take().expect("active trial");
        assert_eq!(outcome?, 0);
        trial
    };
    {
        let events = host.route.events.borrow();
        if verbose {
            println!("routing {events:?}");
        }
        for message in [WM_INITMENUPOPUP, WM_UNINITMENUPOPUP] {
            assert!(events.iter().any(|e| e.0 == message));
        }
    }
    assert!(trial.escaped, "Escape did not dismiss the test menu");
    if let Some(position) = submenu {
        assert!(
            trial.entered && trial.left,
            "submenu {position} did not open and close"
        );
    }
    drop(host);
    // SAFETY: check destruction before another HWND can be created here.
    assert!(!unsafe { IsWindow(Some(hwnd)) }.as_bool());
    assert!(ACTIVE.with_borrow(Weak::upgrade).is_none());
    Ok(trial)
}

#[test]
#[ignore = "Requires a trusted independent x64 selection handler on a disposable Windows desktop"]
fn installed_archive_owner_draw() -> io::Result<()> {
    let clsid = std::env::var("ANOVA_SHELL_PROBE_CLSID").map_err(io::Error::other)?;
    let direct = if clsid == "aggregate" {
        None
    } else {
        Some(GUID::try_from(clsid.as_str())?)
    };
    let dir = tempfile::tempdir()?;
    let archive = dir.path().join("sample.zip");
    let bytes = include_bytes!("../../../../../docs/validation/m8/tree.zip");
    std::fs::write(&archive, bytes)?;
    let target = inventory::sample(dir.path(), &["sample.zip"])?;
    // SAFETY: the fixture and all native objects live on this test STA.
    unsafe {
        OleInitialize(None)?;
    }
    let _ole = Ole;
    let mut warm = None;
    for n in 1..=16 {
        let menu = inventory::bind(&target, direct.as_ref())?;
        let (popup, _) = Popup::query(&menu)?;
        let root = popup.0;
        // SAFETY: query by position before tracking. Exercise a usable
        // cascade on the first pass if the actual menu exposes one.
        let child = unsafe {
            (0..GetMenuItemCount(Some(root))).find(|&i| {
                !GetSubMenu(root, i).is_invalid()
                    && GetMenuState(root, i as u32, MF_BYPOSITION) & MFS_DISABLED.0 == 0
            })
        };
        let submenu = if n == 1 {
            child.map(|i| i as u32)
        } else {
            None
        };
        if n == 1 {
            println!("Tracking provider={clsid} submenu={submenu:?}");
        }
        let trial = exercise(&menu, &popup, submenu, n == 1)?;
        assert!(
            trial.painted,
            "No matching measured and painted MFT_OWNERDRAW item"
        );
        drop(popup);
        drop(menu);
        // SAFETY: check this trial's root before creating any other menus.
        assert!(!unsafe { IsMenu(root) }.as_bool());
        assert_eq!(std::fs::read(&archive)?, bytes);
        if n % 4 == 0 {
            let (gdi, user, handles) = inventory::resources()?;
            println!(
                "PROVIDER {clsid} cycle={n} submenu={submenu:?} escape=true measured_paint=true gdi={gdi} user={user} handles={handles}"
            );
            let (g, u, h) = *warm.get_or_insert((gdi, user, handles));
            assert!(gdi <= g + 8 && user <= u + 8);
            if direct.is_some() {
                assert!(handles <= h + 8);
            }
        }
    }
    Ok(())
}
