//! Per-user login autostart:
//! - Windows: `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`
//! - Linux: XDG Autostart `$XDG_CONFIG_HOME/autostart/music-player.desktop`

#[cfg(target_os = "windows")]
mod imp {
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
}

#[cfg(target_os = "linux")]
mod imp {
    use std::path::PathBuf;

    fn desktop_path() -> Result<PathBuf, String> {
        let cfg = dirs::config_dir().ok_or_else(|| "XDG config directory not found".to_string())?;
        Ok(cfg.join("autostart").join("music-player.desktop"))
    }

    pub fn is_enabled() -> bool {
        desktop_path().map(|p| p.is_file()).unwrap_or(false)
    }

    pub fn set_enabled(enable: bool) -> Result<(), String> {
        let path = desktop_path()?;
        if enable {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| format!("Cannot create autostart dir: {e}"))?;
            }
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let exec_escaped = exe.display().to_string().replace('\\', "\\\\").replace('"', "\\\"");
            let entry = format!(
                "[Desktop Entry]\n\
                 Type=Application\n\
                 Version=1.0\n\
                 Name=Music Player\n\
                 Comment=Native local-first music player\n\
                 Exec=\"{exec_escaped}\"\n\
                 Icon=music-player\n\
                 Terminal=false\n\
                 Categories=AudioVideo;Audio;Player;\n\
                 X-GNOME-Autostart-enabled=true\n"
            );
            std::fs::write(&path, entry).map_err(|e| format!("Cannot write autostart entry: {e}"))
        } else {
            match std::fs::remove_file(&path) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(format!("Cannot remove autostart entry: {e}")),
            }
        }
    }
}

pub fn is_enabled() -> bool {
    imp::is_enabled()
}

pub fn set_enabled(enable: bool) -> Result<(), String> {
    imp::set_enabled(enable)
}
