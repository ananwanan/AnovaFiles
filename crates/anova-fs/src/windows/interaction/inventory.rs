//! Isolated, opt-in Windows diagnostics. Never register a provider or invoke a verb.
use super::*;
use anova_core::{Filesystem, SelectionState};
use windows::Win32::System::Threading::{
    GR_GDIOBJECTS, GR_USEROBJECTS, GetCurrentProcess, GetGuiResources, GetProcessHandleCount,
};
use windows::core::GUID;

pub(super) fn sample(dir: &Path, names: &[&str]) -> io::Result<Target> {
    if names.is_empty() {
        return Ok(Target::Background(dir.to_owned()));
    }
    let mut selection = SelectionState::default();
    for entry in crate::LocalFilesystem
        .open(&Location(dir.to_owned()))
        .map_err(io::Error::other)?
    {
        let entry = entry.map_err(io::Error::other)?;
        if names.iter().any(|&name| entry.name == name) {
            selection.select(entry.into(), true);
        }
    }
    assert_eq!(selection.count(), names.len());
    Ok(Target::Selection(selection.snapshot()))
}

pub(super) fn bind(target: &Target, clsid: Option<&GUID>) -> Result<IContextMenu> {
    let Some(id) = clsid else {
        return target.bind(HWND::default());
    };
    let Target::Selection(selection) = target else {
        return Err(E_INVALIDARG.into());
    };
    // SAFETY: caller explicitly selected an installed file handler on
    // this test STA. Only the Shell may choose a background handler.
    unsafe {
        let init: IShellExtInit = CoCreateInstance(id, None, CLSCTX_INPROC_SERVER)?;
        let array = items(selection.clone())?;
        let data: IDataObject = array.BindToHandler(None, &BHID_DataObject)?;
        init.Initialize(None, &data, None)?;
        init.cast()
    }
}

#[derive(Default)]
struct Inventory {
    owner_draw: usize,
    bitmaps: usize,
    menus: Vec<String>,
}

fn inspect(host: &Host, menu: HMENU, path: &str, depth: u32, output: &mut Inventory) -> Result<()> {
    // SAFETY: menu and children are borrowed during the synchronous inspection.
    // Send the normal initialization pair to let lazy handlers populate.
    unsafe {
        let count = GetMenuItemCount(Some(menu));
        if !(0..=4096).contains(&count) {
            return Err(E_FAIL.into());
        }
        output.menus.push(format!("{path}={count}"));
        for index in 0..count {
            let mut info = MENUITEMINFOW {
                cbSize: size_of::<MENUITEMINFOW>() as u32,
                fMask: MIIM_FTYPE | MIIM_BITMAP | MIIM_SUBMENU | MIIM_ID | MIIM_DATA,
                ..Default::default()
            };
            GetMenuItemInfoW(menu, index as u32, true, &mut info)?;
            let child = format!("{path}/{index}");
            if info.fType.contains(MFT_OWNERDRAW) {
                output.owner_draw += 1;
                println!(
                    "OWNERDRAW {child} id={} fType={:#x} data_present={}",
                    info.wID,
                    info.fType.0,
                    info.dwItemData != 0
                );
            }
            if !info.hbmpItem.is_invalid() || info.hbmpItem == HBMMENU_CALLBACK {
                output.bitmaps += 1;
            }
            if !info.hSubMenu.is_invalid() && depth < 2 && output.menus.len() < 64 {
                let h = host.route.hwnd;
                let sub = Some(WPARAM(info.hSubMenu.0 as _));
                SendMessageW(h, WM_INITMENUPOPUP, sub, Some(LPARAM(index as _)));
                let result = inspect(host, info.hSubMenu, &child, depth + 1, output);
                SendMessageW(h, WM_UNINITMENUPOPUP, sub, None);
                result?;
            }
        }
    }
    Ok(())
}

#[test]
#[ignore = "Loads installed Shell handlers. Use only on an interactive Windows test machine"]
fn installed_shell_inventory() -> io::Result<()> {
    let clsid = std::env::var("ANOVA_SHELL_PROBE_CLSID").ok();
    let id = clsid.as_deref().map(GUID::try_from).transpose()?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    for name in [
        "one.txt",
        "two.txt",
        "image.png",
        "song.mp3",
        "drawing.dwg",
        "program.exe",
    ] {
        std::fs::write(root.join(name), [])?;
    }
    std::fs::write(
        root.join("archive.zip"),
        include_bytes!("../../../../../docs/validation/m8/tree.zip"),
    )?;
    std::fs::create_dir(root.join("folder"))?;
    // SAFETY: initialize once, releasing every native object before OLE.
    unsafe {
        OleInitialize(None)?;
    }
    let _ole = Ole;
    let mut inspected = 0;
    let mut total = 0;
    let cases: &[(&str, &[&str])] = &[
        ("file", &["one.txt"]),
        ("multiple", &["one.txt", "two.txt"]),
        ("directory", &["folder"]),
        ("mixed", &["folder", "one.txt"]),
        ("zip", &["archive.zip"]),
        ("mp3", &["song.mp3"]),
        ("png", &["image.png"]),
        ("exe", &["program.exe"]),
        ("dwg", &["drawing.dwg"]),
        ("background", &[]),
    ];
    for &(name, names) in cases {
        if id.is_some() && names.is_empty() {
            continue;
        }
        let target = sample(root, names)?;
        let probe = || -> Result<Inventory> {
            let menu = bind(&target, id.as_ref())?;
            let (popup, _) = Popup::query(&menu)?;
            let host = Host::new(None, POINT::default(), &menu, &popup)?;
            let mut out = Inventory::default();
            inspect(&host, popup.0, "root", 0, &mut out)?;
            Ok(out)
        };
        match probe() {
            Ok(out) => {
                println!(
                    "CHECK {name} {} bitmaps={} owner_draw={}",
                    out.menus.join(" "),
                    out.bitmaps,
                    out.owner_draw
                );
                inspected += 1;
                total += out.owner_draw;
            }
            Err(e) if id.is_some() => println!("BLOCKED {name} no usable menu ({:?})", e.code()),
            Err(e) => return Err(e.into()),
        }
    }
    println!("TOTAL provider={id:?} inspected={inspected} owner_draw={total}");
    if id.is_none() {
        assert_eq!(inspected, cases.len());
    }
    Ok(())
}

pub(super) fn resources() -> Result<(u32, u32, u32)> {
    // SAFETY: process pseudo-handle is borrowed. Only this test runs.
    unsafe {
        let p = GetCurrentProcess();
        let mut handles = 0;
        GetProcessHandleCount(p, &mut handles)?;
        Ok((
            GetGuiResources(p, GR_GDIOBJECTS),
            GetGuiResources(p, GR_USEROBJECTS),
            handles,
        ))
    }
}

fn cycle(target: &Target) -> Result<()> {
    // SAFETY: the window timer cancels only the current menu on the same STA.
    unsafe {
        let hwnd;
        let hmenu;
        {
            let menu = target.bind(HWND::default())?;
            let (popup, _) = Popup::query(&menu)?;
            hmenu = popup.0;
            let pos = POINT { x: 100, y: 100 };
            let host = Host::new(None, pos, &menu, &popup)?;
            hwnd = host.route.hwnd;
            assert_ne!(SetTimer(Some(hwnd), 1, 45, Some(super::fixture::close)), 0);
            assert_eq!(host.track(pos, None)?, 0);
            let events = host.route.events.borrow();
            assert!(events.iter().any(|e| e.0 == WM_INITMENUPOPUP));
            assert!(events.iter().any(|e| e.0 == WM_UNINITMENUPOPUP));
        }
        assert!(!IsWindow(Some(hwnd)).as_bool());
        assert!(!IsMenu(hmenu).as_bool());
        assert!(ACTIVE.with_borrow(Weak::upgrade).is_none());
    }
    Ok(())
}

fn cycles(fresh: bool) -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    std::fs::write(dir.path().join("item.txt"), b"sentinel")?;
    let target = std::sync::Arc::new(sample(dir.path(), &["item.txt"])?);
    let apartment = || -> Result<Ole> {
        // SAFETY: balanced by the thread-local guard after COM teardown.
        unsafe {
            OleInitialize(None)?;
        }
        Ok(Ole)
    };
    let mut lane = MenuLane::default();
    let mut samples = vec![];
    for n in 1..=64 {
        if fresh {
            // Reproduce the retired one-worker-per-invocation lifecycle.
            std::thread::scope(|scope| {
                scope
                    .spawn(|| {
                        let _ole = apartment()?;
                        cycle(&target)
                    })
                    .join()
                    .expect("Shell worker panicked")
            })?;
        } else {
            let target = target.clone();
            let (tx, rx) = std::sync::mpsc::sync_channel(1);
            lane.dispatch(Box::new(move || {
                let _ = tx.send(cycle(&target).map_err(io::Error::from));
            }))?;
            rx.recv_timeout(std::time::Duration::from_secs(12))
                .map_err(io::Error::other)??;
        }
        if n % 8 == 0 {
            let sample = resources()?;
            println!(
                "CYCLE {n} fresh={fresh} gdi={} user={} handles={}",
                sample.0, sample.1, sample.2
            );
            samples.push(sample);
        }
    }
    assert!(samples[7].0 <= samples[1].0 + 8);
    assert!(samples[7].1 <= samples[1].1 + 8);
    assert_eq!(std::fs::read(dir.path().join("item.txt"))?, b"sentinel");
    Ok(())
}

#[test]
#[ignore = "Opens and cancels 64 native menus. Run alone on an interactive desktop"]
fn shell_menu_cycles() -> io::Result<()> {
    cycles(false)
}

#[test]
#[ignore = "Opens and cancels 64 native menus on separate STA threads"]
fn shell_menu_fresh_sta() -> io::Result<()> {
    cycles(true)
}

/// Separate selection binding and provider enumeration from HWND creation,
/// subclass installation and modal tracking. Never invoke a command.
#[test]
#[ignore = "Queries installed Shell handlers. Run alone in a Windows test profile"]
fn shell_provider_resources() -> io::Result<()> {
    let clsid = std::env::var("ANOVA_SHELL_PROBE_CLSID").ok();
    let id = clsid.as_deref().map(GUID::try_from).transpose()?;
    let dir = tempfile::tempdir()?;
    std::fs::write(dir.path().join("item.txt"), b"sentinel")?;
    let target = std::sync::Arc::new(sample(dir.path(), &["item.txt"])?);
    let mut lane = MenuLane::default();
    let extended = std::env::var_os("ANOVA_SHELL_BURSTS").is_some();
    let series = if extended {
        &[(false, 16, 0), (true, 64, 240), (true, 32, 720)][..]
    } else {
        let idle = if std::env::var_os("ANOVA_SHELL_LONG_IDLE").is_some() {
            180
        } else {
            5
        };
        &[(false, 64, 0), (true, 64, idle)][..]
    };
    for &(query, repeat, idle) in series {
        for n in 1..=repeat {
            let target = target.clone();
            let (tx, rx) = std::sync::mpsc::sync_channel(1);
            lane.dispatch(Box::new(move || {
                let probe = || -> Result<()> {
                    let menu = bind(&target, id.as_ref())?;
                    if query {
                        drop(Popup::query(&menu)?);
                    }
                    Ok(())
                };
                let _ = tx.send(probe().map_err(io::Error::from));
            }))?;
            rx.recv_timeout(std::time::Duration::from_secs(12))
                .map_err(io::Error::other)??;
            if n % 16 == 0 {
                let (gdi, user, handles) = resources()?;
                println!(
                    "BIND {n} provider={id:?} query={query} gdi={gdi} user={user} handles={handles}"
                );
            }
        }
        for seconds in (5..=idle).step_by(5) {
            std::thread::sleep(std::time::Duration::from_secs(5));
            let (gdi, user, handles) = resources()?;
            println!(
                "IDLE provider={id:?} seconds={seconds} gdi={gdi} user={user} handles={handles}"
            );
        }
    }
    assert_eq!(std::fs::read(dir.path().join("item.txt"))?, b"sentinel");
    Ok(())
}
