#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Music Player Native — pure Rust desktop UI (`eframe`/`egui` + `glow`, zero WebView2).
//! Shares the existing Rust core in `../src-tauri/src/` directly with zero duplication
//! and preserves `%APPDATA%\com.oniolivvs.musicplayer` data compatibility.

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
compile_error!("Music Player native desktop supports Windows and Linux.");

// Shared Rust backend modules (single source of truth in ../src-tauri/src/).
#[path = "../../src-tauri/src/audio.rs"]
#[allow(dead_code)]
mod audio;
#[path = "../../src-tauri/src/audio_output.rs"]
#[allow(dead_code)]
mod audio_output;
#[path = "../../src-tauri/src/diagnostics.rs"]
#[allow(dead_code)]
pub mod diagnostics;
#[path = "../../src-tauri/src/importer.rs"]
#[allow(dead_code)]
mod importer;
#[path = "../../src-tauri/src/library.rs"]
#[allow(dead_code)]
pub mod library;
#[path = "../../src-tauri/src/lyrics.rs"]
#[allow(dead_code)]
mod lyrics;
#[path = "../../src-tauri/src/mpris.rs"]
#[allow(dead_code)]
mod mpris;
#[path = "../../src-tauri/src/rpc.rs"]
#[allow(dead_code)]
mod rpc;
#[path = "../../src-tauri/src/share.rs"]
#[allow(dead_code)]
mod share;
#[path = "../../src-tauri/src/store.rs"]
#[allow(dead_code)]
mod store;
#[path = "../../src-tauri/src/stream.rs"]
#[allow(dead_code)]
mod stream;
#[path = "../../src-tauri/src/transfer.rs"]
#[allow(dead_code)]
mod transfer;
#[path = "../../src-tauri/src/youtube.rs"]
#[allow(dead_code)]
pub mod youtube;
#[path = "../../src-tauri/src/yt_governor.rs"]
#[allow(dead_code)]
pub mod yt_governor;
#[path = "../../src-tauri/src/ytnative.rs"]
#[allow(dead_code)]
pub mod ytnative;

// Native UI & domain modules.
mod app;
mod autostart;
mod gdrive;
mod models;
mod runtime;
mod single_instance;
mod smart_dedup;
mod sync;
mod textures;
mod theme;
mod updater;
mod views;
mod widgets;

use eframe::egui;
use std::time::Instant;

#[cfg(target_os = "windows")]
fn set_app_user_model_id() {
    let wide: Vec<u16> = tauri::IDENTIFIER
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: NUL-terminated UTF-16 AppUserModelID for taskbar grouping & toast notifications.
    unsafe {
        windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(wide.as_ptr());
    }
}

#[cfg(not(target_os = "windows"))]
fn set_app_user_model_id() {}

fn load_window_icon() -> Option<egui::IconData> {
    let img = image::load_from_memory(include_bytes!("../assets/window-icon.png"))
        .ok()?
        .to_rgba8();
    let (width, height) = img.dimensions();
    Some(egui::IconData { rgba: img.into_raw(), width, height })
}

fn parse_env_pair(name: &str) -> Option<[f32; 2]> {
    let val = std::env::var(name).ok()?;
    let (a, b) = val.split_once(',')?;
    Some([a.trim().parse().ok()?, b.trim().parse().ok()?])
}

fn show_fatal(msg: &str) {
    let _ = rfd::MessageDialog::new()
        .set_title("Music Player")
        .set_description(msg)
        .set_level(rfd::MessageLevel::Error)
        .show();
}

fn log_file_hint() -> String {
    tauri::data_dir()
        .map(|d| d.join("music-player.log").display().to_string())
        .unwrap_or_else(|_| {
            if cfg!(target_os = "windows") {
                "%APPDATA%\\com.oniolivvs.musicplayer\\music-player.log".into()
            } else {
                "~/.config/com.oniolivvs.musicplayer/music-player.log".into()
            }
        })
}

fn install_panic_hook() {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let payload = info
            .payload()
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| info.payload().downcast_ref::<String>().map(String::as_str))
            .unwrap_or("unexpected panic");
        let loc = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown location".into());
        let detail = format!("{payload} @ {loc}");
        let _ = diagnostics::record("error", "app", "panic", &detail);
        if tauri::test_home().is_none() {
            show_fatal(&format!(
                "Music Player encountered an unexpected error and had to close.\n\nDetails: {detail}\n\nDiagnostic log:\n{}",
                log_file_hint()
            ));
        }
        prev(info);
    }));
}

fn main() -> eframe::Result {
    let started = Instant::now();
    install_panic_hook();
    set_app_user_model_id();

    let data_dir = match tauri::data_dir() {
        Ok(dir) => match std::fs::create_dir_all(&dir) {
            Ok(()) => Some(dir),
            Err(err) => {
                let fallback = std::env::temp_dir().join("music-player-data");
                let _ = std::fs::create_dir_all(&fallback);
                let _ = diagnostics::init(fallback.clone());
                let _ = diagnostics::record(
                    "warn",
                    "startup",
                    "data-dir-fallback",
                    &format!("Cannot create {}: {err}; using fallback", dir.display()),
                );
                Some(fallback)
            }
        },
        Err(err) => {
            let fallback = std::env::temp_dir().join("music-player-data");
            let _ = std::fs::create_dir_all(&fallback);
            let _ = diagnostics::init(fallback.clone());
            let _ = diagnostics::record("warn", "startup", "data-dir-missing", &err);
            Some(fallback)
        }
    };
    if let Some(dir) = data_dir {
        let _ = diagnostics::init(dir.clone());
        ytnative::init_storage(dir);
    }

    let _guard = match single_instance::acquire() {
        single_instance::AcquireOutcome::Acquired(g) => Some(g),
        single_instance::AcquireOutcome::AlreadyRunning => {
            if single_instance::focus_existing_retrying() {
                return Ok(());
            }
            // Previous instance holds the mutex without a visible/recoverable window
            // (e.g. crashed/hung startup or Session-0 orphan): log and continue so the
            // user is never silently locked out of opening the app.
            let _ = diagnostics::record(
                "warn",
                "startup",
                "orphan-instance-mutex",
                "Existing mutex found with no reachable Music Player window; launching anyway",
            );
            None
        }
        single_instance::AcquireOutcome::Error(code) => {
            let _ = diagnostics::record(
                "warn",
                "startup",
                "mutex-error",
                &format!("CreateMutexW failed (os error {code}); continuing without single-instance lock"),
            );
            None
        }
    };

    // Register shared singletons expected by `src-tauri/src/*.rs` (`app.state::<T>()`).
    let _ = tauri::manage(mpris::MediaState::default());
    let _ = tauri::manage(rpc::RpcState::default());
    let _ = tauri::manage(youtube::YtState::default());
    let _ = tauri::manage(youtube::YtCfg::default());
    let _ = tauri::manage(youtube::DlState::default());
    let _ = tauri::manage(share::ShareState::default());

    let size = parse_env_pair("MUSIC_PLAYER_SIZE").unwrap_or([1280.0, 800.0]);
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(single_instance::WINDOW_TITLE)
        .with_app_id(tauri::IDENTIFIER)
        .with_inner_size(size)
        .with_min_inner_size([840.0, 560.0]);
    if let Some(pos) = parse_env_pair("MUSIC_PLAYER_POS") {
        viewport = viewport.with_position(pos);
    }
    if let Some(ico) = load_window_icon() {
        viewport = viewport.with_icon(std::sync::Arc::new(ico));
    }

    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport,
        multisampling: 0,
        depth_buffer: 0,
        stencil_buffer: 0,
        centered: tauri::test_home().is_none() && parse_env_pair("MUSIC_PLAYER_POS").is_none(),
        ..Default::default()
    };

    let res = eframe::run_native(
        single_instance::WINDOW_TITLE,
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, started)))),
    );
    if let Err(err) = &res {
        let _ = diagnostics::record("error", "startup", "eframe-failed", &err.to_string());
        let gl_hint = if cfg!(target_os = "windows") {
            "• If running over Remote Desktop or a VM, enable software OpenGL (Mesa opengl32.dll)."
        } else {
            "• Ensure Mesa/OpenGL 2.0+ libraries and an active X11 or Wayland display session are available."
        };
        show_fatal(&format!(
            "Could not open Music Player window.\n\nError: {err}\n\n\
             Troubleshooting:\n\
             • Update your graphics driver (OpenGL 2.0+ is required).\n\
             {gl_hint}\n\n\
             Diagnostic log:\n{}",
            log_file_hint()
        ));
    }
    res
}
