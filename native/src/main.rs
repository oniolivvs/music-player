#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Music Player Native — pure Rust desktop UI (`eframe`/`egui` + `glow`, zero WebView2).
//! Shares the existing Rust core in `../src-tauri/src/` directly with zero duplication
//! and preserves `%APPDATA%\com.oniolivvs.musicplayer` data compatibility.

#[cfg(not(target_os = "windows"))]
compile_error!("Music Player is supported on Windows only.");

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
#[path = "../../src-tauri/src/ytnative.rs"]
#[allow(dead_code)]
pub mod ytnative;

// Native UI & domain modules.
mod app;
mod autostart;
mod models;
mod runtime;
mod single_instance;
mod textures;
mod theme;
mod updater;
mod views;
mod widgets;

use eframe::egui;
use std::time::Instant;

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

fn main() -> eframe::Result {
    let started = Instant::now();
    let _guard = match single_instance::acquire() {
        Some(g) => g,
        None => {
            single_instance::focus_existing();
            return Ok(());
        }
    };
    set_app_user_model_id();

    if let Ok(dir) = tauri::data_dir() {
        let _ = std::fs::create_dir_all(&dir);
        let _ = diagnostics::init(dir.clone());
        ytnative::init_storage(dir);
    }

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
        show_fatal(&format!("Could not open Music Player window (OpenGL driver): {err}"));
    }
    res
}
