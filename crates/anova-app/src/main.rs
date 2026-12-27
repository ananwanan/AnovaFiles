#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::process::ExitCode;

#[cfg(windows)]
mod diagnostics;

use gpui::{App, Application, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size};
use tracing::{error, info};

fn main() -> ExitCode {
    #[cfg(all(windows, feature = "portable"))]
    if let Err(error) = anova_ui::storage::use_portable_profile() {
        eprintln!("Cannot resolve the portable profile: {error}");
        return ExitCode::FAILURE;
    }
    #[cfg(windows)]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--check-runtime")) {
        return match diagnostics::check() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("Runtime diagnostic failed: {error}");
                ExitCode::FAILURE
            }
        };
    }

    let _trace = anova_ui::frame_trace::start();
    if let Err(error) = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(std::io::stderr)
        .try_init()
    {
        eprintln!("Could not initialize application diagnostics: {error}");
        return ExitCode::FAILURE;
    }

    let startup_failed = std::rc::Rc::new(std::cell::Cell::new(false));
    let window_failed = startup_failed.clone();
    info!(version = env!("CARGO_PKG_VERSION"), "Starting AnovaFiles");
    let (store, flush) = match anova_ui::storage::start() {
        Ok((s, f)) => (Some(s), Some(f)),
        Err(e) => {
            error!(error=%e,"Session disabled");
            (None, None)
        }
    };
    Application::new().run(move |cx: &mut App| {
        anova_ui::init(cx);
        let minimum = size(px(780.0), px(480.0));
        let preferred = size(px(1200.0), px(800.0));
        let initial_size = cx.primary_display().map_or(preferred, |display| {
            let available = display.bounds().size;
            // Keep room for the native caption and taskbar at high DPI.
            size(
                (available.width * 0.94).clamp(minimum.width, preferred.width),
                (available.height * 0.80).clamp(minimum.height, preferred.height),
            )
        });
        let bounds = Bounds::centered(None, initial_size, cx);
        match cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(minimum),
                titlebar: Some(TitlebarOptions {
                    title: Some("AnovaFiles".into()),
                    appears_transparent: false,
                    ..Default::default()
                }),
                ..Default::default()
            },
            |window, cx| {
                info!(scale = window.scale_factor(), "Initialized native window");
                anova_ui::root(store, window, cx)
            },
        ) {
            Ok(_) => {
                info!("Opened the main window");
                cx.activate(true);
            }
            Err(error) => {
                error!(error = %error, "Could not open the main window");
                window_failed.set(true);
                cx.quit();
            }
        }
    });
    if let Some(f) = flush {
        f.finish()
    }
    info!("AnovaFiles exited");
    if startup_failed.get() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
