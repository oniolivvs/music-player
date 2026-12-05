//! Clean single-instance lock for Windows native builds.
//! Uses only a named mutex and `EnumWindows` + `SetForegroundWindow` (no
//! `CreateToolhelp32Snapshot`, no `TerminateProcess`, no WebView heuristics).

use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowTextW, IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW,
};

const MUTEX_NAME: &str = "Local\\MusicPlayer-single-instance";
pub const WINDOW_TITLE: &str = "Music Player";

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

pub enum AcquireOutcome {
    Acquired(InstanceGuard),
    AlreadyRunning,
    Error(u32),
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

/// Focus an already-running Music Player window, briefly retrying in case the
/// first instance is still creating its viewport right after a double-click.
pub fn focus_existing_retrying() -> bool {
    for attempt in 0..4 {
        if focus_existing() {
            return true;
        }
        if attempt < 3 {
            std::thread::sleep(std::time::Duration::from_millis(120));
        }
    }
    false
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
