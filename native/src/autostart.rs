//! Per-user Windows login autostart via `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.

use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_SZ,
};

const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const VALUE_NAME: &str = "MusicPlayer";

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn is_enabled() -> bool {
    let subkey = to_wide(RUN_SUBKEY);
    let val = to_wide(VALUE_NAME);
    let mut hkey: HKEY = std::ptr::null_mut();
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) != ERROR_SUCCESS {
            return false;
        }
        let mut size: u32 = 0;
        let rc = RegQueryValueExW(hkey, val.as_ptr(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), &mut size);
        RegCloseKey(hkey);
        rc == ERROR_SUCCESS && size > 2
    }
}

pub fn set_enabled(enable: bool) -> Result<(), String> {
    let subkey = to_wide(RUN_SUBKEY);
    let val = to_wide(VALUE_NAME);
    let mut hkey: HKEY = std::ptr::null_mut();
    unsafe {
        let rc = RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_WRITE, &mut hkey);
        if rc != ERROR_SUCCESS {
            return Err(format!("Cannot open Run registry key (code {rc})"));
        }
        let res = if enable {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let cmd = format!("\"{}\"", exe.display());
            let wide = to_wide(&cmd);
            let bytes = (wide.len() * 2) as u32;
            let s = RegSetValueExW(hkey, val.as_ptr(), 0, REG_SZ, wide.as_ptr() as *const u8, bytes);
            if s == ERROR_SUCCESS { Ok(()) } else { Err(format!("RegSetValueExW failed (code {s})")) }
        } else {
            let d = RegDeleteValueW(hkey, val.as_ptr());
            if d == ERROR_SUCCESS || d == 2 { Ok(()) } else { Err(format!("RegDeleteValueW failed (code {d})")) }
        };
        RegCloseKey(hkey);
        res
    }
}
