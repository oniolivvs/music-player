//! Native GitHub Release updater with explicit live status and SHA-256 verification.
//! Replaces WebView JS `blob:` OTA injection (`ota.rs`) with clean signed/hashed
//! installer delivery matching `anime-app/native`.

use futures_util::StreamExt;
use parking_lot::Mutex;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const RELEASE_API: &str = "https://api.github.com/repos/oniolivvs/music-player/releases/latest";

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct ReleaseInfo {
    pub version: String,
    pub tag: String,
    pub notes: String,
    pub installer_name: String,
    pub installer_url: String,
    pub installer_size: u64,
    pub expected_sha256: Option<String>,
    pub html_url: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum UpdatePhase {
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading { pct: u8, bytes: u64, total: u64 },
    Verifying,
    ReadyToInstall(PathBuf),
    Installing,
    Error(String),
}

#[derive(Clone, Debug)]
pub struct UpdateStatus {
    pub phase: UpdatePhase,
    pub message: String,
    pub release: Option<ReleaseInfo>,
}

impl Default for UpdateStatus {
    fn default() -> Self {
        Self {
            phase: UpdatePhase::Idle,
            message: format!("Current version: v{APP_VERSION}"),
            release: None,
        }
    }
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

pub fn parse_semver(v: &str) -> (u64, u64, u64) {
    let s = v.trim().trim_start_matches('v').split('-').next().unwrap_or("");
    let mut parts = s.split('.');
    let major = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    let minor = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    let patch = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    (major, minor, patch)
}

pub fn is_newer(remote: &str, current: &str) -> bool {
    parse_semver(remote) > parse_semver(current)
}

fn extract_sha256(text: &str, filename: &str) -> Option<String> {
    let lower_name = filename.to_lowercase();
    for line in text.lines() {
        let lower = line.to_lowercase();
        if !lower.contains(&lower_name) && !text.trim().is_empty() && text.lines().count() > 2 {
            continue;
        }
        for tok in line.split(|c: char| !c.is_ascii_hexdigit()) {
            if tok.len() == 64 && tok.chars().all(|c| c.is_ascii_hexdigit()) {
                return Some(tok.to_ascii_lowercase());
            }
        }
    }
    None
}

pub async fn check_latest() -> Result<Option<ReleaseInfo>, String> {
    let client = reqwest::Client::builder()
        .user_agent(format!("MusicPlayer/{APP_VERSION}"))
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .get(RELEASE_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("Update check failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("GitHub API HTTP {}", resp.status()));
    }
    let rel: GhRelease = resp.json().await.map_err(|e| e.to_string())?;
    let version = rel.tag_name.trim_start_matches('v').to_string();
    if !is_newer(&version, APP_VERSION) {
        return Ok(None);
    }
    #[cfg(target_os = "windows")]
    let installer = rel
        .assets
        .iter()
        .find(|a| {
            let n = a.name.to_lowercase();
            n.ends_with("_x64-setup.exe") || (n.contains("setup") && n.ends_with(".exe"))
        })
        .ok_or_else(|| format!("Release v{version} has no Windows x64 installer asset yet"))?;

    #[cfg(target_os = "linux")]
    let installer = rel
        .assets
        .iter()
        .find(|a| {
            let n = a.name.to_lowercase();
            n.contains("linux") && n.ends_with(".tar.gz")
        })
        .or_else(|| {
            rel.assets.iter().find(|a| {
                let n = a.name.to_lowercase();
                n.ends_with(".appimage")
            })
        })
        .ok_or_else(|| format!("Release v{version} has no Linux x86_64 archive asset yet"))?;

    let mut sha = extract_sha256(&rel.body, &installer.name);
    if sha.is_none() {
        let exact_sum_name = format!("{}.sha256", installer.name.to_lowercase());
        let sum_asset = rel
            .assets
            .iter()
            .find(|a| a.name.to_lowercase() == exact_sum_name)
            .or_else(|| {
                rel.assets.iter().find(|a| {
                    let n = a.name.to_lowercase();
                    n.contains("sha256sums") || n == "sha256.txt"
                })
            });
        if let Some(sum_asset) = sum_asset {
            if let Ok(r) = client.get(&sum_asset.browser_download_url).send().await {
                if let Ok(txt) = r.text().await {
                    sha = extract_sha256(&txt, &installer.name);
                }
            }
        }
    }
    Ok(Some(ReleaseInfo {
        version,
        tag: rel.tag_name,
        notes: rel.body,
        installer_name: installer.name.clone(),
        installer_url: installer.browser_download_url.clone(),
        installer_size: installer.size,
        expected_sha256: sha,
        html_url: rel.html_url,
    }))
}

pub async fn download_installer(
    info: ReleaseInfo,
    shared: Arc<Mutex<UpdateStatus>>,
) -> Result<PathBuf, String> {
    if !info.installer_url.starts_with("https://github.com/oniolivvs/music-player/")
        && !info.installer_url.starts_with("https://objects.githubusercontent.com/")
    {
        return Err("Refusing installer download from untrusted host".into());
    }
    let dir = tauri::cache_dir()?.join("updates");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let safe_name: String = info
        .installer_name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '_' || *c == '-')
        .collect();
    let safe_name = if safe_name.trim_matches('.').is_empty() {
        if cfg!(target_os = "windows") {
            format!("MusicPlayer_{}_x64-setup.exe", info.version)
        } else {
            format!("MusicPlayer_{}_linux_x86_64.tar.gz", info.version)
        }
    } else {
        safe_name
    };
    let dest = dir.join(&safe_name);
    let tmp = dir.join(format!("{safe_name}.part"));

    let client = reqwest::Client::builder()
        .user_agent(format!("MusicPlayer/{APP_VERSION}"))
        .connect_timeout(std::time::Duration::from_secs(15))
        .read_timeout(std::time::Duration::from_secs(45))
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .get(&info.installer_url)
        .send()
        .await
        .map_err(|e| format!("Download failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Installer HTTP {}", resp.status()));
    }
    let total = resp.content_length().unwrap_or(info.installer_size);
    let mut file = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut received: u64 = 0;
    let mut last_pct: u8 = 255;
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = match chunk {
            Ok(c) => c,
            Err(e) => {
                drop(file);
                let _ = std::fs::remove_file(&tmp);
                return Err(format!("Download interrupted: {e}"));
            }
        };
        if let Err(e) = file.write_all(&chunk) {
            drop(file);
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("Write error: {e}"));
        }
        hasher.update(&chunk);
        received += chunk.len() as u64;
        let pct = if total > 0 {
            ((received.saturating_mul(100)) / total).min(100) as u8
        } else {
            0
        };
        if pct != last_pct {
            last_pct = pct;
            let mut st = shared.lock();
            st.phase = UpdatePhase::Downloading { pct, bytes: received, total };
            st.message = format!("Downloading v{} ({pct}%)…", info.version);
            drop(st);
            tauri::request_repaint();
        }
    }
    if let Err(e) = file.sync_all() {
        drop(file);
        let _ = std::fs::remove_file(&tmp);
        return Err(e.to_string());
    }
    drop(file);

    {
        let mut st = shared.lock();
        st.phase = UpdatePhase::Verifying;
        st.message = format!("Verifying v{}…", info.version);
    }
    tauri::request_repaint();

    let digest = format!("{:x}", hasher.finalize());
    if let Some(expected) = &info.expected_sha256 {
        if digest != *expected {
            let _ = std::fs::remove_file(&tmp);
            return Err("SHA-256 mismatch on downloaded installer".into());
        }
    }
    let _ = std::fs::remove_file(&dest);
    // Windows Defender often scans freshly downloaded .exe files briefly,
    // locking them with os error 5/32/33 right after flush — retry cleanly.
    if let Err(e) = crate::store::rename_retrying(&tmp, &dest) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("Could not finalize installer (antivirus lock?): {e}"));
    }
    let _ = crate::diagnostics::record(
        "info",
        "updater",
        "downloaded",
        &format!("v{} ({} bytes, sha256={digest})", info.version, received),
    );
    Ok(dest)
}

#[cfg(target_os = "windows")]
pub fn launch_installer(path: &std::path::Path) -> Result<(), String> {
    if !path.is_file() {
        return Err("Installer file missing (it may have been removed by antivirus)".into());
    }
    let _ = crate::diagnostics::record(
        "info",
        "updater",
        "install-launch",
        &format!("Launching {}", path.file_name().and_then(|n| n.to_str()).unwrap_or("installer")),
    );
    std::process::Command::new(path)
        .args(["/P", "/R", "/UPDATE"])
        .spawn()
        .map_err(|e| match e.raw_os_error() {
            Some(4551 | 1260) => format!(
                "Windows blocked the installer (Smart App Control / policy, error {}). Open the GitHub release page to install manually.",
                e.raw_os_error().unwrap_or(0)
            ),
            Some(740) => "Administrator permission is required to run the installer.".into(),
            Some(5 | 32) => format!("Installer file is locked by Windows Defender — wait a few seconds and retry ({e})."),
            _ => format!("Cannot launch installer: {e}"),
        })?;
    Ok(())
}

#[cfg(target_os = "linux")]
pub fn launch_installer(path: &std::path::Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    if !path.is_file() {
        return Err("Downloaded update archive is missing.".into());
    }
    let _ = crate::diagnostics::record(
        "info",
        "updater",
        "install-launch",
        &format!("Installing {}", path.file_name().and_then(|n| n.to_str()).unwrap_or("update")),
    );
    let current = std::env::current_exe().map_err(|e| format!("Cannot resolve current executable: {e}"))?;
    let target_dir = current
        .parent()
        .ok_or_else(|| "Cannot determine installation directory".to_string())?;
    // System-managed installs (`/usr/bin/...` via `.deb`) require root privileges.
    let probe = target_dir.join(format!(".music-player-update-probe-{}", std::process::id()));
    let writable = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .open(&probe)
        .is_ok();
    let _ = std::fs::remove_file(&probe);
    if !writable {
        return Err(format!(
            "Music Player is installed system-wide in {}. Download the latest .deb package from GitHub Releases or run install.sh to update.",
            target_dir.display()
        ));
    }

    let name_lower = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let staged_new = target_dir.join(format!("music-player.new.{}", std::process::id()));
    if name_lower.ends_with(".tar.gz") {
        let stage_dir = path
            .parent()
            .unwrap_or_else(|| std::path::Path::new("/tmp"))
            .join(format!("stage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&stage_dir);
        std::fs::create_dir_all(&stage_dir).map_err(|e| e.to_string())?;
        let status = std::process::Command::new("tar")
            .arg("-xzf")
            .arg(path)
            .arg("-C")
            .arg(&stage_dir)
            .status()
            .map_err(|e| format!("Cannot run tar: {e}"))?;
        if !status.success() {
            let _ = std::fs::remove_dir_all(&stage_dir);
            return Err("Failed to extract Linux update archive.".into());
        }
        let extracted = walkdir::WalkDir::new(&stage_dir)
            .max_depth(3)
            .into_iter()
            .filter_map(Result::ok)
            .find(|e| e.file_type().is_file() && e.file_name() == "music-player")
            .map(|e| e.into_path());
        let Some(bin_src) = extracted else {
            let _ = std::fs::remove_dir_all(&stage_dir);
            return Err("Archive does not contain a `music-player` binary.".into());
        };
        std::fs::copy(&bin_src, &staged_new).map_err(|e| format!("Copy failed: {e}"))?;
        let _ = std::fs::remove_dir_all(&stage_dir);
    } else {
        std::fs::copy(path, &staged_new).map_err(|e| format!("Copy failed: {e}"))?;
    }
    std::fs::set_permissions(&staged_new, std::fs::Permissions::from_mode(0o755))
        .map_err(|e| format!("chmod failed: {e}"))?;
    std::fs::rename(&staged_new, &current).map_err(|e| {
        let _ = std::fs::remove_file(&staged_new);
        format!("Cannot replace executable: {e}")
    })?;
    std::process::Command::new(&current)
        .spawn()
        .map_err(|e| format!("Updated binary installed, but relaunch failed: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_ordering() {
        assert!(is_newer("0.22.168", "0.22.167"));
        assert!(is_newer("v1.0.0", "0.22.167"));
        assert!(!is_newer("0.22.167", "0.22.167"));
        assert!(!is_newer("0.22.166", "0.22.167"));
    }

    #[test]
    fn sha256_extraction() {
        let hex = "fa98721c2a1f3c06fab4bde596feb167a8476d560f1514ef12d9378f48685ded";
        let notes = format!("SHA-256 `MusicPlayer_0.22.167_x64-setup.exe`: `{hex}`");
        assert_eq!(
            extract_sha256(&notes, "MusicPlayer_0.22.167_x64-setup.exe").as_deref(),
            Some(hex)
        );
    }
}
