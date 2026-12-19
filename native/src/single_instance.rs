//! Clean single-instance lock for native desktop builds.
//! - Windows: named mutex + `EnumWindows` / `SetForegroundWindow`.
//! - Linux: exclusive PID lockfile in `$XDG_RUNTIME_DIR` (or `/tmp`) with
//!   `/proc/<pid>` stale-lock recovery and automatic cleanup on exit.

pub const WINDOW_TITLE: &str = "Music Player";

pub enum AcquireOutcome {
    Acquired(InstanceGuard),
    AlreadyRunning,
    Error(u32),
}

#[cfg(target_os = "windows")]
mod imp {
    use super::{AcquireOutcome, WINDOW_TITLE};
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextW, IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW,
    };

    const MUTEX_NAME: &str = "Local\\MusicPlayer-single-instance";

    pub struct InstanceGuard(HANDLE);

    impl Drop for InstanceGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: valid mutex handle owned exclusively by this guard.
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }

    fn try_acquire(name: &str) -> AcquireOutcome {
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: NUL-terminated UTF-16 string passed to CreateMutexW.
        let handle = unsafe { CreateMutexW(std::ptr::null(), 0, wide.as_ptr()) };
        let last_err = unsafe { GetLastError() };
        if handle.is_null() {
            return AcquireOutcome::Error(last_err);
        }
        if last_err == ERROR_ALREADY_EXISTS {
            unsafe {
                CloseHandle(handle);
            }
            return AcquireOutcome::AlreadyRunning;
        }
        AcquireOutcome::Acquired(InstanceGuard(handle))
    }

    pub fn acquire() -> AcquireOutcome {
        if let Some(home) = tauri::test_home() {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            home.hash(&mut h);
            return try_acquire(&format!("{MUTEX_NAME}-test-{:x}", h.finish()));
        }
        try_acquire(MUTEX_NAME)
    }

    unsafe extern "system" fn find_window_cb(hwnd: HWND, lparam: LPARAM) -> i32 {
        let mut buf = [0u16; 128];
        let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if len > 0 {
            let title = String::from_utf16_lossy(&buf[..len as usize]);
            if title == WINDOW_TITLE {
                let out = lparam as *mut HWND;
                if !out.is_null() {
                    *out = hwnd;
                }
                return 0;
            }
        }
        1
    }

    pub fn focus_existing() -> bool {
        let mut found: HWND = std::ptr::null_mut();
        unsafe {
            EnumWindows(Some(find_window_cb), (&mut found as *mut HWND) as LPARAM);
            if found.is_null() {
                return false;
            }
            if IsIconic(found) != 0 {
                ShowWindow(found, SW_RESTORE);
            } else {
                ShowWindow(found, SW_SHOW);
            }
            SetForegroundWindow(found);
        }
        true
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::AcquireOutcome;
    use std::fs::{self, OpenOptions};
    use std::io::Write;
    use std::path::{Path, PathBuf};

    pub struct InstanceGuard(PathBuf);

    impl Drop for InstanceGuard {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    fn lock_path() -> PathBuf {
        let base = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|p| p.is_dir())
            .unwrap_or_else(std::env::temp_dir);
        if let Some(home) = tauri::test_home() {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            home.hash(&mut h);
            return base.join(format!("com.oniolivvs.musicplayer-test-{:x}.lock", h.finish()));
        }
        let user_tag = std::env::var("USER").unwrap_or_else(|_| "user".into());
        let safe_user: String = user_tag
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        base.join(format!("com.oniolivvs.musicplayer-{safe_user}.lock"))
    }

    fn pid_is_alive(pid: u32) -> bool {
        if pid == 0 {
            return false;
        }
        let proc_dir = PathBuf::from(format!("/proc/{pid}"));
        if !proc_dir.is_dir() {
            return false;
        }
        // Check cmdline if readable so a recycled PID from an unrelated process
        // does not falsely block startup after a crash.
        if let Ok(raw) = fs::read(proc_dir.join("cmdline")) {
            let cmd = String::from_utf8_lossy(&raw).to_ascii_lowercase();
            if !cmd.is_empty() && !cmd.contains("music-player") && !cmd.contains("music_player") {
                return false;
            }
        }
        true
    }

    fn try_create_lock(path: &Path) -> AcquireOutcome {
        for attempt in 0..2 {
            match OpenOptions::new().write(true).create_new(true).open(path) {
                Ok(mut f) => {
                    let _ = write!(f, "{}", std::process::id());
                    return AcquireOutcome::Acquired(InstanceGuard(path.to_path_buf()));
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    let existing_pid = fs::read_to_string(path)
                        .ok()
                        .and_then(|s| s.trim().parse::<u32>().ok())
                        .unwrap_or(0);
                    if existing_pid == std::process::id() || pid_is_alive(existing_pid) {
                        return AcquireOutcome::AlreadyRunning;
                    }
                    // Stale lockfile from an unclean exit — clear once and retry.
                    if attempt == 0 {
                        let _ = fs::remove_file(path);
                        continue;
                    }
                    return AcquireOutcome::AlreadyRunning;
                }
                Err(e) => return AcquireOutcome::Error(e.raw_os_error().unwrap_or(1) as u32),
            }
        }
        AcquireOutcome::AlreadyRunning
    }

    pub fn acquire() -> AcquireOutcome {
        try_create_lock(&lock_path())
    }

    pub fn focus_existing() -> bool {
        // Best-effort raise on X11 when `wmctrl` or `xdotool` is installed.
        if let Ok(status) = std::process::Command::new("wmctrl")
            .args(["-a", super::WINDOW_TITLE])
            .status()
        {
            if status.success() {
                return true;
            }
        }
        if let Ok(status) = std::process::Command::new("xdotool")
            .args(["search", "--name", super::WINDOW_TITLE, "windowactivate"])
            .status()
        {
            if status.success() {
                return true;
            }
        }
        // Even on Wayland (where apps cannot raise foreign windows directly),
        // returning true when a live lockfile exists prevents spawning duplicates.
        true
    }
}

pub use imp::InstanceGuard;

pub fn acquire() -> AcquireOutcome {
    imp::acquire()
}

/// Focus an already-running Music Player window, briefly retrying in case the
/// first instance is still creating its viewport right after a double-click.
pub fn focus_existing_retrying() -> bool {
    for attempt in 0..4 {
        if imp::focus_existing() {
            return true;
        }
        if attempt < 3 {
            std::thread::sleep(std::time::Duration::from_millis(120));
        }
    }
    false
}
