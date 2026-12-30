//! Conflict-free cloud & GitHub Gist synchronization + rolling local snapshots.
//!
//! Inspired by `anime-app/native/src/sync.rs`:
//! - Versioned JSON snapshot (`SyncSnapshot`) with monotone merge and per-device
//!   CRDT G-Counters for daily listening stats (no lost offline listens, no
//!   double-counting across multiple PCs).
//! - **Private GitHub Gist** backend (`api.github.com/gists`, auto-discovery of
//!   `music-player-sync.json`, `raw_url` fallback for truncated >1 MB files).
//!   Personal access token is stored strictly in **Windows Credential Manager**
//!   (`advapi32.dll`), never written in plaintext to `settings.json`, exports, or logs.
//! - **Cloud Folder** backend (OneDrive, Google Drive, Dropbox, Nextcloud, Syncthing)
//!   with atomic writes and automatic merge of conflict copies (`music-player-sync*.json`).
//! - **Rolling local snapshots** (`<app_data>\backups\snapshot-<ts>.json`, keeps last 5)
//!   plus local store file health report.

use crate::models::{
    norm_path, now_millis, yt_id_for_path, DailyListeningStat, FavoritesStore, FollowEntry,
    HistoryEntry, LibTrack, PlayStat, Playlist, Settings,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const SYNC_FILENAME: &str = "music-player-sync.json";
const SYNC_SCHEMA_VERSION: u32 = 1;
const GITHUB_API: &str = "https://api.github.com";
const CRED_TARGET_PROD: &str = "com.oniolivvs.musicplayer:github-sync";
const CRED_TARGET_TEST: &str = "com.oniolivvs.musicplayer-test:github-sync";
const MAX_LOCAL_SNAPSHOTS: usize = 5;

/// Machine-specific or secret settings keys NEVER overwritten or uploaded by cloud sync.
pub const LOCAL_ONLY_SETTINGS: &[&str] = &[
    "downloadDir",
    "sharedTracksDir",
    "ytdlpPath",
    "bgImage",
    "sliderImage",
    "startOnBoot",
    "setupDone",
    "spotifyClientId",
    "spotifyClientSecret",
    "cookiesBrowser",
    "syncAuto",
    "syncGithubEnabled",
    "syncGithubGistId",
    "syncCloudEnabled",
    "syncCloudDir",
    "syncGdriveEnabled",
    "syncGdriveClientId",
    "syncGdriveFolderName",
    "syncGdriveFolderId",
    "syncLastAt",
    "settingsUpdatedAt",
];

// ═══ Secure token storage (Windows Credential Manager via advapi32.dll) ═══

#[cfg(target_os = "windows")]
mod wincred {
    use std::ffi::c_void;
    use std::ptr;

    const CRED_TYPE_GENERIC: u32 = 1;
    const CRED_PERSIST_LOCAL_MACHINE: u32 = 2;
    const ERROR_NOT_FOUND: i32 = 1168;

    #[repr(C)]
    struct FILETIME {
        dw_low_date_time: u32,
        dw_high_date_time: u32,
    }

    #[repr(C)]
    struct CREDENTIALW {
        flags: u32,
        cred_type: u32,
        target_name: *mut u16,
        comment: *mut u16,
        last_written: FILETIME,
        credential_blob_size: u32,
        credential_blob: *mut u8,
        persist: u32,
        attribute_count: u32,
        attributes: *mut c_void,
        target_alias: *mut u16,
        user_name: *mut u16,
    }

    #[link(name = "advapi32")]
    extern "system" {
        fn CredWriteW(credential: *const CREDENTIALW, flags: u32) -> i32;
        fn CredReadW(
            target_name: *const u16,
            cred_type: u32,
            flags: u32,
            credential: *mut *mut CREDENTIALW,
        ) -> i32;
        fn CredDeleteW(target_name: *const u16, cred_type: u32, flags: u32) -> i32;
        fn CredFree(buffer: *const c_void);
    }

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn write_secret(target: &str, user: &str, secret: &str) -> Result<(), String> {
        let mut target_w = to_wide(target);
        let mut user_w = to_wide(user);
        let mut blob = secret.as_bytes().to_vec();
        let cred = CREDENTIALW {
            flags: 0,
            cred_type: CRED_TYPE_GENERIC,
            target_name: target_w.as_mut_ptr(),
            comment: ptr::null_mut(),
            last_written: FILETIME { dw_low_date_time: 0, dw_high_date_time: 0 },
            credential_blob_size: blob.len() as u32,
            credential_blob: blob.as_mut_ptr(),
            persist: CRED_PERSIST_LOCAL_MACHINE,
            attribute_count: 0,
            attributes: ptr::null_mut(),
            target_alias: ptr::null_mut(),
            user_name: user_w.as_mut_ptr(),
        };
        // SAFETY: all pointers refer to stack/heap buffers valid for the duration of `CredWriteW`.
        let ok = unsafe { CredWriteW(&cred, 0) };
        if ok == 0 {
            Err(format!("Windows Credential Manager write failed ({})", std::io::Error::last_os_error()))
        } else {
            Ok(())
        }
    }

    pub fn read_secret(target: &str) -> Option<String> {
        let target_w = to_wide(target);
        let mut ptr_cred: *mut CREDENTIALW = ptr::null_mut();
        // SAFETY: `target_w` is NUL-terminated UTF-16; returned buffer freed via `CredFree`.
        let ok = unsafe { CredReadW(target_w.as_ptr(), CRED_TYPE_GENERIC, 0, &mut ptr_cred) };
        if ok == 0 || ptr_cred.is_null() {
            return None;
        }
        let out = unsafe {
            let c = &*ptr_cred;
            if c.credential_blob.is_null() || c.credential_blob_size == 0 {
                None
            } else {
                let slice = std::slice::from_raw_parts(c.credential_blob, c.credential_blob_size as usize);
                String::from_utf8(slice.to_vec()).ok().filter(|s| !s.trim().is_empty())
            }
        };
        unsafe { CredFree(ptr_cred as *const c_void) };
        out
    }

    pub fn delete_secret(target: &str) -> Result<(), String> {
        let target_w = to_wide(target);
        // SAFETY: `target_w` is NUL-terminated UTF-16.
        let ok = unsafe { CredDeleteW(target_w.as_ptr(), CRED_TYPE_GENERIC, 0) };
        if ok != 0 {
            return Ok(());
        }
        let err = std::io::Error::last_os_error();
        if err.raw_os_error() == Some(ERROR_NOT_FOUND) {
            Ok(())
        } else {
            Err(format!("Windows Credential Manager delete failed ({err})"))
        }
    }
}

#[cfg(target_os = "linux")]
mod linuxcred {
    use std::io::Write;
    use std::path::PathBuf;
    use std::process::{Command, Stdio};

    fn fallback_path(target: &str, user: &str) -> Option<PathBuf> {
        let dir = tauri::data_dir().ok()?;
        let safe_user: String = user.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
        let suffix = if target.contains("-test:") {
            format!(".{safe_user}.test")
        } else {
            format!(".{safe_user}")
        };
        Some(dir.join(suffix))
    }

    pub fn write_secret(target: &str, user: &str, secret: &str) -> Result<(), String> {
        // Primary: freedesktop Secret Service (`secret-tool` -> GNOME Keyring / KWallet).
        if let Ok(mut child) = Command::new("secret-tool")
            .args([
                "store",
                &format!("--label=Music Player ({user})"),
                "service",
                target,
                "account",
                user,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(secret.as_bytes());
            }
            if let Ok(status) = child.wait() {
                if status.success() {
                    if let Some(p) = fallback_path(target, user) {
                        let _ = std::fs::remove_file(p);
                    }
                    return Ok(());
                }
            }
        }
        // Fallback for minimal/headless Linux without Secret Service: 0600 private file.
        use std::os::unix::fs::OpenOptionsExt;
        let path = fallback_path(target, user).ok_or_else(|| "Cannot resolve config directory for secret".to_string())?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .mode(0o600)
            .open(&path)
            .map_err(|e| format!("Cannot save secret: {e}"))?;
        f.write_all(secret.as_bytes()).map_err(|e| format!("Cannot write secret: {e}"))?;
        Ok(())
    }

    pub fn read_secret(target: &str, user: &str) -> Option<String> {
        if let Ok(out) = Command::new("secret-tool")
            .args(["lookup", "service", target, "account", user])
            .output()
        {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !s.is_empty() {
                    return Some(s);
                }
            }
        }
        let path = fallback_path(target, user)?;
        let s = std::fs::read_to_string(path).ok()?.trim().to_string();
        if s.is_empty() { None } else { Some(s) }
    }

    pub fn delete_secret(target: &str, user: &str) -> Result<(), String> {
        let _ = Command::new("secret-tool")
            .args(["clear", "service", target, "account", user])
            .status();
        if let Some(path) = fallback_path(target, user) {
            match std::fs::remove_file(path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("Cannot clear secret: {e}")),
            }
        }
        Ok(())
    }
}

fn cred_target() -> &'static str {
    if tauri::test_home().is_some() {
        CRED_TARGET_TEST
    } else {
        CRED_TARGET_PROD
    }
}

fn cred_target_for(key: &str) -> String {
    if tauri::test_home().is_some() {
        format!("com.oniolivvs.musicplayer-test:{key}")
    } else {
        format!("com.oniolivvs.musicplayer:{key}")
    }
}

pub(crate) fn write_os_secret(key: &str, value: &str) -> Result<(), String> {
    let target = cred_target_for(key);
    #[cfg(target_os = "windows")]
    {
        wincred::write_secret(&target, key, value)
    }
    #[cfg(target_os = "linux")]
    {
        linuxcred::write_secret(&target, key, value)
    }
}

pub(crate) fn read_os_secret(key: &str) -> Option<String> {
    let target = cred_target_for(key);
    #[cfg(target_os = "windows")]
    {
        wincred::read_secret(&target)
    }
    #[cfg(target_os = "linux")]
    {
        linuxcred::read_secret(&target, key)
    }
}

pub(crate) fn delete_os_secret(key: &str) -> Result<(), String> {
    let target = cred_target_for(key);
    #[cfg(target_os = "windows")]
    {
        wincred::delete_secret(&target)
    }
    #[cfg(target_os = "linux")]
    {
        linuxcred::delete_secret(&target, key)
    }
}

pub fn has_github_token() -> bool {
    load_github_token().is_some()
}

pub fn load_github_token() -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        wincred::read_secret(cred_target())
    }
    #[cfg(target_os = "linux")]
    {
        linuxcred::read_secret(cred_target(), "github-sync")
    }
}

pub fn save_github_token(token: &str) -> Result<(), String> {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return Err("GitHub token is empty.".into());
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("GitHub token contains invalid whitespace or control characters.".into());
    }
    #[cfg(target_os = "windows")]
    {
        wincred::write_secret(cred_target(), "github-sync", trimmed)
    }
    #[cfg(target_os = "linux")]
    {
        linuxcred::write_secret(cred_target(), "github-sync", trimmed)
    }
}

pub fn clear_github_token() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        wincred::delete_secret(cred_target())
    }
    #[cfg(target_os = "linux")]
    {
        linuxcred::delete_secret(cred_target(), "github-sync")
    }
}

/// Redact any accidental bearer/PAT substring from user-visible error messages.
pub fn redact_secrets(msg: &str) -> String {
    let mut out = msg.to_string();
    for prefix in ["ghp_", "github_pat_", "gho_", "ghu_", "ghs_"] {
        while let Some(idx) = out.find(prefix) {
            let end = out[idx..]
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .map(|o| idx + o)
                .unwrap_or(out.len());
            out.replace_range(idx..end, "<redacted-token>");
        }
    }
    out
}

// ═══ Local device identity & cloud folder auto-detection ═══

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalSyncMeta {
    #[serde(default)]
    pub device_id: String,
    #[serde(default)]
    pub last_sync_at: u64,
    #[serde(default)]
    pub last_summary: String,
    #[serde(default)]
    pub device_daily: BTreeMap<String, BTreeMap<String, DailyListeningStat>>,
    #[serde(default)]
    pub last_daily_totals: BTreeMap<String, DailyListeningStat>,
    /// Epoch millis of the latest explicit stats reset so older cloud snapshots never resurrect cleared stats.
    #[serde(default)]
    pub stats_reset_at: u64,
}

impl LocalSyncMeta {
    pub fn ensure_device_id(&mut self) -> String {
        if self.device_id.trim().is_empty() {
            self.device_id = format!("pc-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
        }
        self.device_id.clone()
    }

    /// Record any new local listening deltas into this device's G-Counter bucket
    /// so offline multi-PC activity merges accurately without double-counting.
    pub fn absorb_local_daily(&mut self, local_daily: &BTreeMap<String, DailyListeningStat>) {
        let dev = self.ensure_device_id();
        let bucket = self.device_daily.entry(dev).or_default();
        for (day, cur) in local_daily {
            let prev = self.last_daily_totals.get(day).cloned().unwrap_or_default();
            let dp = cur.plays.saturating_sub(prev.plays);
            let ds = (cur.secs - prev.secs).max(0.0);
            if dp > 0 || ds > 0.01 {
                let entry = bucket.entry(day.clone()).or_default();
                entry.plays = entry.plays.saturating_add(dp);
                entry.secs += ds;
            } else if !bucket.contains_key(day) && (cur.plays > 0 || cur.secs > 0.0) && prev.plays == 0 && prev.secs == 0.0 {
                bucket.insert(day.clone(), cur.clone());
            }
        }
        self.last_daily_totals = local_daily.clone();
    }
}

/// Detect installed Windows cloud-synced folders for 1-click setup (matches `anime-app`).
pub fn detect_cloud_folders() -> Vec<(String, PathBuf)> {
    let mut found = Vec::new();
    let mut push_if_dir = |label: &str, base: PathBuf| {
        let target = base.join("Music Player Sync");
        if base.is_dir() && !found.iter().any(|(_, existing): &(String, PathBuf)| *existing == target) {
            found.push((label.to_string(), target));
        }
    };
    for var in ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"] {
        if let Ok(value) = std::env::var(var) {
            if !value.trim().is_empty() {
                push_if_dir("OneDrive", PathBuf::from(value));
                break;
            }
        }
    }
    if let Some(home) = dirs::home_dir() {
        for (label, rel) in [
            ("Google Drive", "Google Drive"),
            ("Google Drive", "Mon Drive"),
            ("Dropbox", "Dropbox"),
            ("Nextcloud", "Nextcloud"),
            ("pCloud", "pCloudDrive"),
            ("OneDrive", "OneDrive"),
            ("Syncthing", "Sync"),
        ] {
            push_if_dir(label, home.join(rel));
        }
    }
    found
}

// ═══ Portable Snapshot & Conflict-Free Merge ═══

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncSnapshot {
    #[serde(default = "default_schema_version")]
    pub version: u32,
    #[serde(default)]
    pub updated_at: u64,
    #[serde(default)]
    pub device_id: String,
    #[serde(default)]
    pub settings_updated_at: u64,
    #[serde(default)]
    pub settings: serde_json::Map<String, Value>,
    #[serde(default)]
    pub playlists: Vec<Playlist>,
    #[serde(default)]
    pub favorites: FavoritesStore,
    #[serde(default)]
    pub follows: Vec<FollowEntry>,
    #[serde(default)]
    pub plays: HashMap<String, PlayStat>,
    #[serde(default)]
    pub daily_stats: BTreeMap<String, DailyListeningStat>,
    #[serde(default)]
    pub device_daily: BTreeMap<String, BTreeMap<String, DailyListeningStat>>,
    #[serde(default)]
    pub stats_reset_at: u64,
    #[serde(default)]
    pub history: Vec<HistoryEntry>,
    #[serde(default)]
    pub blocked: Vec<String>,
    #[serde(default)]
    pub online: HashMap<String, LibTrack>,
}

fn default_schema_version() -> u32 {
    SYNC_SCHEMA_VERSION
}

/// Strip local-only paths and credentials before exporting settings to cloud/backup.
pub fn portable_settings_map(settings: &Settings) -> serde_json::Map<String, Value> {
    let mut map = match serde_json::to_value(settings) {
        Ok(Value::Object(m)) => m,
        _ => serde_json::Map::new(),
    };
    for &key in LOCAL_ONLY_SETTINGS {
        map.remove(key);
    }
    map
}

/// Apply portable settings onto `local_settings`, preserving every `LOCAL_ONLY_SETTINGS` field.
pub fn apply_portable_settings(
    local_settings: &Settings,
    remote_map: &serde_json::Map<String, Value>,
    remote_updated_at: u64,
) -> (Settings, bool) {
    if remote_map.is_empty() || remote_updated_at <= local_settings.settings_updated_at {
        return (local_settings.clone(), false);
    }
    let mut merged = match serde_json::to_value(local_settings) {
        Ok(Value::Object(m)) => m,
        _ => return (local_settings.clone(), false),
    };
    for (k, v) in remote_map {
        if !LOCAL_ONLY_SETTINGS.contains(&k.as_str()) {
            merged.insert(k.clone(), v.clone());
        }
    }
    merged.insert("settingsUpdatedAt".into(), Value::from(remote_updated_at));
    let raw = Value::Object(merged).to_string();
    let candidate = Settings::from_json(&raw);
    let old_p = portable_settings_map(local_settings);
    let new_p = portable_settings_map(&candidate);
    (candidate, old_p != new_p)
}

#[allow(clippy::too_many_arguments)]
pub fn build_snapshot(
    meta: &mut LocalSyncMeta,
    settings: &Settings,
    playlists: &[Playlist],
    favorites: &FavoritesStore,
    follows: &[FollowEntry],
    plays: &HashMap<String, PlayStat>,
    daily_stats: &BTreeMap<String, DailyListeningStat>,
    history: &[HistoryEntry],
    blocked: &HashSet<String>,
    online: &HashMap<String, LibTrack>,
) -> SyncSnapshot {
    let dev = meta.ensure_device_id();
    meta.absorb_local_daily(daily_stats);
    let mut blk: Vec<String> = blocked.iter().cloned().collect();
    blk.sort();
    SyncSnapshot {
        version: SYNC_SCHEMA_VERSION,
        updated_at: now_millis(),
        device_id: dev,
        settings_updated_at: settings.settings_updated_at,
        settings: portable_settings_map(settings),
        playlists: playlists.to_vec(),
        favorites: favorites.clone(),
        follows: follows.to_vec(),
        plays: plays.clone(),
        daily_stats: daily_stats.clone(),
        device_daily: meta.device_daily.clone(),
        stats_reset_at: meta.stats_reset_at,
        history: history.to_vec(),
        blocked: blk,
        online: online.clone(),
    }
}

/// Conflict-free monotone merge of `local` and `remote` snapshots.
pub fn merge_snapshots(local: &SyncSnapshot, remote: &SyncSnapshot, max_history: usize) -> SyncSnapshot {
    // 1. Settings: LWW by `settings_updated_at` (non-empty wins ties if local empty).
    let (settings_updated_at, settings) = if !remote.settings.is_empty()
        && (remote.settings_updated_at > local.settings_updated_at || local.settings.is_empty())
    {
        (remote.settings_updated_at, remote.settings.clone())
    } else {
        (local.settings_updated_at, local.settings.clone())
    };

    // 2. Playlists: merge by `id`, preserving local order and unioning tracks without duplicates.
    let mut playlists = local.playlists.clone();
    let mut pl_index: HashMap<String, usize> = playlists
        .iter()
        .enumerate()
        .map(|(i, p)| (p.id.clone(), i))
        .collect();
    for rpl in &remote.playlists {
        if let Some(&idx) = pl_index.get(&rpl.id) {
            let target = &mut playlists[idx];
            if target.name.trim().is_empty() && !rpl.name.trim().is_empty() {
                target.name = rpl.name.clone();
            }
            let mut seen: HashSet<String> = target.paths.iter().map(|p| norm_path(p)).collect();
            for rp in &rpl.paths {
                let np = norm_path(rp);
                if seen.insert(np) {
                    target.paths.push(rp.clone());
                }
            }
            if target.source_url.is_none() { target.source_url = rpl.source_url.clone(); }
            if target.image.is_none() { target.image = rpl.image.clone(); }
            if target.banner_image.is_none() { target.banner_image = rpl.banner_image.clone(); }
            if target.follow_image.is_none() { target.follow_image = rpl.follow_image.clone(); }
        } else {
            pl_index.insert(rpl.id.clone(), playlists.len());
            playlists.push(rpl.clone());
        }
    }

    // 3. Favorites: union global + per-playlist (case-insensitive Windows dedup).
    let mut favorites = local.favorites.clone();
    favorites.merge_from(&remote.favorites);

    // 4. Follows: union by id (or playlist_id + url), union known_ids.
    let mut follows = local.follows.clone();
    for rf in &remote.follows {
        let existing = follows.iter_mut().find(|lf| {
            (!lf.id.is_empty() && lf.id == rf.id)
                || (lf.playlist_id == rf.playlist_id && lf.url == rf.url)
        });
        if let Some(lf) = existing {
            let mut known: HashSet<String> = lf.known_ids.iter().cloned().collect();
            for kid in &rf.known_ids {
                if known.insert(kid.clone()) {
                    lf.known_ids.push(kid.clone());
                }
            }
            if rf.last_checked > lf.last_checked {
                lf.last_checked = rf.last_checked;
                lf.enabled = rf.enabled;
                if !rf.title.is_empty() { lf.title = rf.title.clone(); }
            }
        } else {
            follows.push(rf.clone());
        }
    }

    // 5. Plays: cross-PC canonical merge (`norm_path`, YouTube ID, or `title|artist`),
    // preferring the local machine's file path as the map key and respecting `stats_reset_at`.
    let stats_reset_at = local.stats_reset_at.max(remote.stats_reset_at);
    let local_cleared = remote.stats_reset_at > local.stats_reset_at;
    let remote_cleared = local.stats_reset_at > remote.stats_reset_at;

    let mut plays: HashMap<String, PlayStat> = HashMap::new();
    let mut alias_to_key: HashMap<String, String> = HashMap::new();
    let mut local_entries: Vec<(&String, &PlayStat)> = local.plays.iter().collect();
    // Deterministic priority: local filesystem paths before `yt:` virtual keys so local tracks keep direct keys.
    local_entries.sort_by(|(ka, _), (kb, _)| ka.starts_with("yt:").cmp(&kb.starts_with("yt:")).then_with(|| ka.cmp(kb)));
    let mut remote_entries: Vec<(&String, &PlayStat)> = remote.plays.iter().collect();
    remote_entries.sort_by(|(ka, _), (kb, _)| ka.starts_with("yt:").cmp(&kb.starts_with("yt:")).then_with(|| ka.cmp(kb)));

    let filtered = local_entries
        .into_iter()
        .filter(|(_, st)| !local_cleared || st.last > stats_reset_at)
        .chain(
            remote_entries
                .into_iter()
                .filter(|(_, st)| !remote_cleared || st.last > stats_reset_at),
        );
    for (k, st) in filtered {
        let aliases = play_stat_aliases(k, st);
        let canonical_key = aliases
            .iter()
            .find_map(|a| alias_to_key.get(a).cloned())
            .unwrap_or_else(|| k.clone());
        for a in aliases {
            alias_to_key.entry(a).or_insert_with(|| canonical_key.clone());
        }
        plays
            .entry(canonical_key)
            .and_modify(|prev| {
                prev.n = prev.n.max(st.n);
                prev.secs = prev.secs.max(st.secs);
                prev.first = match (prev.first, st.first) {
                    (0, b) => b,
                    (a, 0) => a,
                    (a, b) => a.min(b),
                };
                if st.last >= prev.last {
                    prev.last = st.last;
                    if !st.title.is_empty() { prev.title = st.title.clone(); }
                    if !st.artist.is_empty() { prev.artist = st.artist.clone(); }
                    if !st.album.is_empty() { prev.album = st.album.clone(); }
                } else {
                    if prev.title.is_empty() { prev.title = st.title.clone(); }
                    if prev.artist.is_empty() { prev.artist = st.artist.clone(); }
                    if prev.album.is_empty() { prev.album = st.album.clone(); }
                }
            })
            .or_insert_with(|| st.clone());
    }

    // 6. Daily listening stats: per-device CRDT G-Counter merge (sum across devices, max per device),
    // skipping pre-reset buckets from an older snapshot whose `updated_at <= stats_reset_at`.
    let use_local_daily = !(local_cleared && local.updated_at <= stats_reset_at);
    let use_remote_daily = !(remote_cleared && remote.updated_at <= stats_reset_at);
    let mut device_daily: BTreeMap<String, BTreeMap<String, DailyListeningStat>> = if use_local_daily {
        local.device_daily.clone()
    } else {
        BTreeMap::new()
    };
    if use_remote_daily {
        for (dev, days) in &remote.device_daily {
            let dev_map = device_daily.entry(dev.clone()).or_default();
            for (day, st) in days {
                dev_map
                    .entry(day.clone())
                    .and_modify(|prev| {
                        prev.plays = prev.plays.max(st.plays);
                        prev.secs = prev.secs.max(st.secs);
                    })
                    .or_insert_with(|| st.clone());
            }
        }
    }
    let mut daily_stats: BTreeMap<String, DailyListeningStat> = BTreeMap::new();
    for days in device_daily.values() {
        for (day, st) in days {
            let agg = daily_stats.entry(day.clone()).or_default();
            agg.plays = agg.plays.saturating_add(st.plays);
            agg.secs += st.secs;
        }
    }
    let daily_sources = if use_local_daily { Some(&local.daily_stats) } else { None }
        .into_iter()
        .chain(if use_remote_daily { Some(&remote.daily_stats) } else { None });
    for src in daily_sources {
        for (day, st) in src {
            daily_stats
                .entry(day.clone())
                .and_modify(|prev| {
                    prev.plays = prev.plays.max(st.plays);
                    prev.secs = prev.secs.max(st.secs);
                })
                .or_insert_with(|| st.clone());
        }
    }

    // 7. History: union deduped by (norm_path, at), newest first.
    let mut hist_seen: HashSet<(String, u64)> = HashSet::new();
    let mut history: Vec<HistoryEntry> = Vec::new();
    for h in local.history.iter().chain(remote.history.iter()) {
        if hist_seen.insert((norm_path(&h.path), h.at)) {
            history.push(h.clone());
        }
    }
    history.sort_by(|a, b| b.at.cmp(&a.at));
    history.truncate(max_history.max(200));

    // 8. Blocked set union.
    let mut blk_set: HashSet<String> = local.blocked.iter().cloned().collect();
    blk_set.extend(remote.blocked.iter().cloned());
    let mut blocked: Vec<String> = blk_set.into_iter().collect();
    blocked.sort();

    // 9. Online track metadata union.
    let mut online = local.online.clone();
    for (k, v) in &remote.online {
        online.entry(k.clone()).or_insert_with(|| v.clone());
    }

    SyncSnapshot {
        version: SYNC_SCHEMA_VERSION,
        updated_at: now_millis(),
        device_id: local.device_id.clone(),
        settings_updated_at,
        settings,
        playlists,
        favorites,
        follows,
        plays,
        daily_stats,
        device_daily,
        stats_reset_at,
        history,
        blocked,
        online,
    }
}

fn norm_meta_token(s: &str) -> String {
    s.split_whitespace()
        .map(|w| w.to_lowercase())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Canonical track identity aliases for cross-PC stats merging (`norm_path`, YouTube ID,
/// and non-generic `title|artist` fallback when folders differ across machines).
fn play_stat_aliases(path: &str, st: &PlayStat) -> Vec<String> {
    let mut out = Vec::with_capacity(3);
    out.push(format!("p:{}", norm_path(path)));
    if let Some(id) = yt_id_for_path(path) {
        out.push(format!("yt:{id}"));
    }
    let title = norm_meta_token(&st.title);
    let artist = norm_meta_token(&st.artist);
    if !title.is_empty()
        && !artist.is_empty()
        && !matches!(artist.as_str(), "unknown" | "unknown artist" | "artiste inconnu" | "youtube" | "various artists")
    {
        out.push(format!("m:{title}|{artist}"));
    }
    out
}

// ═══ Sync Actions & Results ═══

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncMode {
    /// Pull remote, conflict-free merge, and push merged snapshot back.
    TwoWay,
    /// Push local snapshot directly to enabled targets.
    PushOnly,
    /// Pull remote & merge into local without overwriting remote.
    PullOnly,
}

#[derive(Clone, Debug)]
pub struct TargetOutcome {
    pub target: &'static str,
    pub ok: bool,
    pub detail: String,
}

#[derive(Clone, Debug)]
pub struct SyncOutcome {
    pub outcomes: Vec<TargetOutcome>,
    pub merged: SyncSnapshot,
    pub new_gist_id: Option<String>,
    pub new_gdrive_folder_id: Option<String>,
    pub gdrive_session_expired: bool,
    pub synced_at: u64,
    pub apply_remote: bool,
}

impl SyncOutcome {
    pub fn all_ok(&self) -> bool {
        !self.outcomes.is_empty() && self.outcomes.iter().all(|o| o.ok)
    }

    pub fn summary(&self) -> String {
        self.outcomes
            .iter()
            .map(|o| {
                if o.ok {
                    format!("{}: OK ({})", o.target, o.detail)
                } else {
                    format!("{}: {}", o.target, o.detail)
                }
            })
            .collect::<Vec<_>>()
            .join(" · ")
    }
}

// ═══ Backend 1: Private GitHub Gist ═══

fn http_client(timeout: Duration) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(format!("MusicPlayer/{}", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(10))
        .timeout(timeout)
        .build()
        .map_err(|e| redact_secrets(&format!("Network unavailable: {e}")))
}

fn github_req(req: reqwest::RequestBuilder, token: &str) -> reqwest::RequestBuilder {
    req.bearer_auth(token)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
}

#[derive(Deserialize)]
struct GistFilePayload {
    content: Option<String>,
    truncated: Option<bool>,
    raw_url: Option<String>,
}

#[derive(Deserialize)]
struct GistPayload {
    id: String,
    #[serde(default)]
    files: HashMap<String, GistFilePayload>,
}

/// Test the stored GitHub token via `GET /user` and inspect `x-oauth-scopes`.
pub async fn test_github_token(token: String) -> Result<String, String> {
    let client = http_client(Duration::from_secs(15))?;
    let resp = github_req(client.get(format!("{GITHUB_API}/user")), &token)
        .send()
        .await
        .map_err(|e| redact_secrets(&format!("Cannot reach GitHub: {e}")))?;
    let status = resp.status();
    let scopes = resp
        .headers()
        .get("x-oauth-scopes")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return Err("Invalid or expired GitHub token.".into());
    }
    if !status.is_success() {
        return Err(format!("GitHub HTTP {}", status.as_u16()));
    }
    let val: Value = resp.json().await.map_err(|e| format!("Invalid GitHub response: {e}"))?;
    let login = val["login"].as_str().unwrap_or("authenticated");
    let has_gist_scope = scopes.is_empty() // fine-grained PATs omit x-oauth-scopes
        || scopes.split(',').any(|s| s.trim() == "gist");
    if has_gist_scope {
        Ok(format!("Connected as @{login} (gist ready)"))
    } else {
        Err(format!("Connected as @{login}, but token lacks `gist` scope (scopes: {scopes})."))
    }
}

async fn fetch_gist_snapshot(
    client: &reqwest::Client,
    token: &str,
    gist_id: &str,
) -> Result<Option<(String, Option<SyncSnapshot>)>, String> {
    let url = format!("{GITHUB_API}/gists/{gist_id}");
    let resp = github_req(client.get(&url), token)
        .send()
        .await
        .map_err(|e| redact_secrets(&format!("GitHub unreachable: {e}")))?;
    let status = resp.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return Err("Invalid or expired GitHub token.".into());
    }
    if status == reqwest::StatusCode::FORBIDDEN {
        return Err("GitHub token lacks `gist` permission (create a token with `gist` scope).".into());
    }
    if !status.is_success() {
        return Err(format!("GitHub HTTP {}", status.as_u16()));
    }
    let gist: GistPayload = resp.json().await.map_err(|e| format!("Unreadable Gist response: {e}"))?;
    let Some(file) = gist.files.get(SYNC_FILENAME) else {
        return Ok(Some((gist.id, None)));
    };
    let raw = if file.truncated.unwrap_or(false) {
        if let Some(raw_url) = &file.raw_url {
            github_req(client.get(raw_url), token)
                .send()
                .await
                .map_err(|e| redact_secrets(&format!("Gist download failed: {e}")))?
                .text()
                .await
                .map_err(|e| format!("Gist read failed: {e}"))?
        } else {
            file.content.clone().unwrap_or_default()
        }
    } else {
        file.content.clone().unwrap_or_default()
    };
    if raw.trim().is_empty() {
        return Ok(Some((gist.id, None)));
    }
    let snap: SyncSnapshot = serde_json::from_str(&raw).map_err(|e| format!("Corrupt Gist backup: {e}"))?;
    Ok(Some((gist.id, Some(snap))))
}

async fn discover_gist_id(client: &reqwest::Client, token: &str) -> Result<Option<String>, String> {
    let resp = github_req(client.get(format!("{GITHUB_API}/gists?per_page=100")), token)
        .send()
        .await
        .map_err(|e| redact_secrets(&format!("GitHub unreachable: {e}")))?;
    let status = resp.status();
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return Err("Invalid or expired GitHub token.".into());
    }
    if status == reqwest::StatusCode::FORBIDDEN {
        return Err("GitHub token lacks `gist` permission.".into());
    }
    if !status.is_success() {
        return Err(format!("GitHub HTTP {}", status.as_u16()));
    }
    let gists: Vec<GistPayload> = resp.json().await.map_err(|e| format!("Unreadable Gist list: {e}"))?;
    Ok(gists.into_iter().find(|g| g.files.contains_key(SYNC_FILENAME)).map(|g| g.id))
}

async fn push_gist_snapshot(
    client: &reqwest::Client,
    token: &str,
    gist_id: Option<&str>,
    content: String,
) -> Result<String, String> {
    let mut files = serde_json::Map::new();
    files.insert(SYNC_FILENAME.into(), serde_json::json!({ "content": content }));
    let (url, patch, body) = match gist_id {
        Some(id) => (
            format!("{GITHUB_API}/gists/{id}"),
            true,
            serde_json::json!({ "files": files }),
        ),
        None => (
            format!("{GITHUB_API}/gists"),
            false,
            serde_json::json!({
                "description": "Music Player — Private backup & sync",
                "public": false,
                "files": files
            }),
        ),
    };
    let req = if patch { client.patch(&url) } else { client.post(&url) };
    let resp = github_req(req.json(&body), token)
        .send()
        .await
        .map_err(|e| redact_secrets(&format!("GitHub upload failed: {e}")))?;
    let status = resp.status();
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return Err("Invalid or expired GitHub token.".into());
    }
    if status == reqwest::StatusCode::FORBIDDEN {
        return Err("GitHub token lacks `gist` write permission.".into());
    }
    if !status.is_success() {
        return Err(format!("GitHub HTTP {}", status.as_u16()));
    }
    let gist: GistPayload = resp.json().await.map_err(|e| format!("Invalid Gist response: {e}"))?;
    Ok(gist.id)
}

// ═══ Backend 2: Cloud Folder (OneDrive / Google Drive / Dropbox / Syncthing) ═══

/// Reads primary `music-player-sync.json` plus any conflict copies (`music-player-sync*.json`)
/// created by desktop cloud clients and merges them cleanly.
pub fn read_cloud_folder_snapshots(dir: &Path) -> Result<Vec<(PathBuf, SyncSnapshot)>, String> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let rd = fs::read_dir(dir).map_err(|e| format!("Cannot read cloud folder: {e}"))?;
    let mut out = Vec::new();
    for entry in rd.filter_map(Result::ok) {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else { continue };
        let lower = name.to_ascii_lowercase();
        if lower.starts_with("music-player-sync") && lower.ends_with(".json") {
            if let Ok(raw) = fs::read_to_string(&p) {
                let clean = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
                if let Ok(snap) = serde_json::from_str::<SyncSnapshot>(clean) {
                    out.push((p, snap));
                }
            }
        }
    }
    Ok(out)
}

pub fn write_cloud_folder_snapshot(dir: &Path, snap: &SyncSnapshot) -> Result<usize, String> {
    fs::create_dir_all(dir).map_err(|e| format!("Cannot create cloud folder: {e}"))?;
    let payload = serde_json::to_string_pretty(snap).map_err(|e| e.to_string())?;
    let target = dir.join(SYNC_FILENAME);
    let tmp = dir.join(format!("music-player-sync.{}.tmp", std::process::id()));
    {
        use std::io::Write;
        let mut f = fs::File::create(&tmp).map_err(|e| e.to_string())?;
        f.write_all(payload.as_bytes()).map_err(|e| e.to_string())?;
        f.sync_all().map_err(|e| e.to_string())?;
    }
    crate::store::rename_retrying(&tmp, &target).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("Cloud folder write failed: {e}")
    })?;
    Ok(payload.len())
}

/// Fast synchronous pull-merge-write for a local Cloud Folder (used on `on_exit` so
/// OneDrive/Drive/Dropbox/Syncthing receives final listening stats without network latency).
pub fn sync_cloud_folder_now(
    dir: &Path,
    local: SyncSnapshot,
    max_history: usize,
) -> Result<(SyncSnapshot, usize), String> {
    let mut merged = local;
    if let Ok(snaps) = read_cloud_folder_snapshots(dir) {
        for (_, rsnap) in snaps {
            merged = merge_snapshots(&merged, &rsnap, max_history);
        }
    }
    let bytes = write_cloud_folder_snapshot(dir, &merged)?;
    Ok((merged, bytes))
}

/// Run synchronization across enabled Google Drive, GitHub Gist, and/or Cloud Folder backends.
#[allow(clippy::too_many_arguments)]
pub async fn run_sync(
    local: SyncSnapshot,
    mode: SyncMode,
    github_enabled: bool,
    github_token: Option<String>,
    github_gist_id: String,
    cloud_enabled: bool,
    cloud_dir: String,
    gdrive_enabled: bool,
    gdrive_client_id: String,
    gdrive_folder_name: String,
    gdrive_folder_id: String,
    max_history: usize,
) -> SyncOutcome {
    let mut outcomes = Vec::new();
    let mut merged = local;
    let mut new_gist_id: Option<String> = None;
    let mut resolved_gist_id: Option<String> = None;
    let mut github_pulled = false;
    let mut new_gdrive_folder_id: Option<String> = None;
    let mut gdrive_session_expired = false;
    let mut gd_client: Option<reqwest::Client> = None;
    let mut gd_access_token: Option<String> = None;
    let mut gd_folder_id_resolved: Option<String> = None;
    let mut gd_file_id_resolved: Option<String> = None;
    let mut gd_pulled = false;
    let mut gd_err: Option<String> = None;

    // Step A: pull & merge from Cloud folder first (fast local disk)
    let cloud_path = if cloud_enabled && !cloud_dir.trim().is_empty() {
        Some(PathBuf::from(cloud_dir.trim()))
    } else {
        None
    };
    let mut cloud_ok_pull = true;
    let mut cloud_conflicts_merged = 0usize;
    if let Some(ref dir) = cloud_path {
        if mode != SyncMode::PushOnly {
            match read_cloud_folder_snapshots(dir) {
                Ok(snaps) => {
                    cloud_conflicts_merged = snaps.len().saturating_sub(1);
                    for (_, rsnap) in snaps {
                        merged = merge_snapshots(&merged, &rsnap, max_history);
                    }
                }
                Err(e) => {
                    cloud_ok_pull = false;
                    outcomes.push(TargetOutcome { target: "Cloud folder", ok: false, detail: e });
                }
            }
        }
    }

    // Step B: pull & merge from GitHub Gist
    let gh_active = github_enabled;
    let mut gh_client: Option<reqwest::Client> = None;
    let mut gh_err: Option<String> = None;
    if gh_active {
        match github_token.as_deref().filter(|t| !t.trim().is_empty()) {
            None => {
                gh_err = Some("No GitHub token saved (save one with `gist` scope first).".into());
            }
            Some(tok) => match http_client(Duration::from_secs(25)) {
                Err(e) => gh_err = Some(e),
                Ok(client) => {
                    let trimmed_id = github_gist_id.trim();
                    let lookup = if !trimmed_id.is_empty() {
                        match fetch_gist_snapshot(&client, tok, trimmed_id).await {
                            Ok(Some((id, snap))) => Ok((Some(id), snap)),
                            Ok(None) => match discover_gist_id(&client, tok).await {
                                Ok(Some(found_id)) => match fetch_gist_snapshot(&client, tok, &found_id).await {
                                    Ok(Some((id, snap))) => Ok((Some(id), snap)),
                                    Ok(None) => Ok((None, None)),
                                    Err(e) => Err(e),
                                },
                                Ok(None) => Ok((None, None)),
                                Err(e) => Err(e),
                            },
                            Err(e) => Err(e),
                        }
                    } else {
                        match discover_gist_id(&client, tok).await {
                            Ok(Some(found_id)) => match fetch_gist_snapshot(&client, tok, &found_id).await {
                                Ok(Some((id, snap))) => Ok((Some(id), snap)),
                                Ok(None) => Ok((None, None)),
                                Err(e) => Err(e),
                            },
                            Ok(None) => Ok((None, None)),
                            Err(e) => Err(e),
                        }
                    };
                    match lookup {
                        Ok((id_opt, remote_opt)) => {
                            resolved_gist_id = id_opt.clone();
                            if let Some(ref id) = id_opt {
                                if id != trimmed_id {
                                    new_gist_id = Some(id.clone());
                                }
                            }
                            if mode != SyncMode::PushOnly {
                                if let Some(rsnap) = remote_opt {
                                    merged = merge_snapshots(&merged, &rsnap, max_history);
                                    github_pulled = true;
                                }
                            }
                            gh_client = Some(client);
                        }
                        Err(e) => gh_err = Some(e),
                    }
                }
            },
        }
    }

    // Step B2: pull & merge from Google Drive direct OAuth 2.0 (with 401 forced-refresh retry)
    if gdrive_enabled {
        match http_client(Duration::from_secs(25)) {
            Err(e) => gd_err = Some(e),
            Ok(client) => {
                let try_gd_pull = |cli: reqwest::Client, cid: String, fname: String, fid_cache: String, force: bool| async move {
                    let tokens = crate::gdrive::ensure_valid_access_token_with_force(&cli, &cid, force).await?;
                    let folder_id = crate::gdrive::ensure_folder(&cli, &tokens.access_token, &fname, &fid_cache).await?;
                    let existing_file_id = crate::gdrive::find_sync_file(&cli, &tokens.access_token, &folder_id).await?;
                    let remote_snap = if let Some(ref fid) = existing_file_id {
                        let raw = crate::gdrive::download_file(&cli, &tokens.access_token, fid).await?;
                        let clean = raw.strip_prefix('\u{feff}').unwrap_or(&raw).trim();
                        if clean.is_empty() {
                            None
                        } else {
                            serde_json::from_str::<SyncSnapshot>(clean).ok()
                        }
                    } else {
                        None
                    };
                    Ok::<_, String>((tokens.access_token, folder_id, existing_file_id, remote_snap))
                };

                let first = try_gd_pull(
                    client.clone(),
                    gdrive_client_id.clone(),
                    gdrive_folder_name.clone(),
                    gdrive_folder_id.clone(),
                    false,
                )
                .await;
                let res = match first {
                    Ok(ok) => Ok(ok),
                    Err(e) if crate::gdrive::is_session_expired_error(&e) => {
                        let has_refresh = crate::gdrive::load_tokens()
                            .map(|t| !t.refresh_token.trim().is_empty())
                            .unwrap_or(false);
                        if has_refresh {
                            try_gd_pull(
                                client.clone(),
                                gdrive_client_id.clone(),
                                gdrive_folder_name.clone(),
                                gdrive_folder_id.clone(),
                                true,
                            )
                            .await
                        } else {
                            Err(e)
                        }
                    }
                    Err(e) => Err(e),
                };

                match res {
                    Ok((tok, folder_id, file_id, remote_opt)) => {
                        if folder_id != gdrive_folder_id.trim() {
                            new_gdrive_folder_id = Some(folder_id.clone());
                        }
                        if mode != SyncMode::PushOnly {
                            if let Some(rsnap) = remote_opt {
                                merged = merge_snapshots(&merged, &rsnap, max_history);
                                gd_pulled = true;
                            }
                        }
                        gd_client = Some(client);
                        gd_access_token = Some(tok);
                        gd_folder_id_resolved = Some(folder_id);
                        gd_file_id_resolved = file_id;
                    }
                    Err(e) => {
                        if crate::gdrive::is_session_expired_error(&e) {
                            gdrive_session_expired = true;
                        }
                        gd_err = Some(e);
                    }
                }
            }
        }
    }

    // Step C: push merged snapshot to enabled targets (unless PullOnly)
    if let Some(ref dir) = cloud_path {
        if cloud_ok_pull {
            if mode == SyncMode::PullOnly {
                outcomes.push(TargetOutcome {
                    target: "Cloud folder",
                    ok: true,
                    detail: format!("{} playlists, {} favs merged", merged.playlists.len(), merged.favorites.total_unique_count()),
                });
            } else {
                match write_cloud_folder_snapshot(dir, &merged) {
                    Ok(bytes) => {
                        let extra = if cloud_conflicts_merged > 0 {
                            format!(", {cloud_conflicts_merged} conflict(s) merged")
                        } else {
                            String::new()
                        };
                        outcomes.push(TargetOutcome {
                            target: "Cloud folder",
                            ok: true,
                            detail: format!("{} KB{extra}", (bytes / 1024).max(1)),
                        });
                    }
                    Err(e) => outcomes.push(TargetOutcome { target: "Cloud folder", ok: false, detail: e }),
                }
            }
        }
    }

    if gh_active {
        if let Some(err) = gh_err {
            outcomes.push(TargetOutcome { target: "GitHub Gist", ok: false, detail: err });
        } else if let (Some(client), Some(tok)) = (gh_client, github_token.as_deref()) {
            if mode == SyncMode::PullOnly {
                outcomes.push(TargetOutcome {
                    target: "GitHub Gist",
                    ok: true,
                    detail: if github_pulled { "pulled & merged".into() } else { "no remote snapshot yet".into() },
                });
            } else {
                match serde_json::to_string(&merged) {
                    Err(e) => outcomes.push(TargetOutcome { target: "GitHub Gist", ok: false, detail: e.to_string() }),
                    Ok(payload) => {
                        let kb = (payload.len() / 1024).max(1);
                        let created = resolved_gist_id.is_none();
                        match push_gist_snapshot(&client, tok, resolved_gist_id.as_deref(), payload).await {
                            Ok(id) => {
                                if id != github_gist_id.trim() {
                                    new_gist_id = Some(id.clone());
                                }
                                let verb = if created { "created private gist" } else { "synced" };
                                outcomes.push(TargetOutcome {
                                    target: "GitHub Gist",
                                    ok: true,
                                    detail: format!("{verb}, {kb} KB"),
                                });
                            }
                            Err(e) => outcomes.push(TargetOutcome { target: "GitHub Gist", ok: false, detail: e }),
                        }
                    }
                }
            }
        }
    }

    if gdrive_enabled {
        if let Some(err) = gd_err {
            outcomes.push(TargetOutcome { target: "Google Drive", ok: false, detail: err });
        } else if let (Some(client), Some(tok), Some(folder_id)) = (gd_client, gd_access_token, gd_folder_id_resolved) {
            if mode == SyncMode::PullOnly {
                outcomes.push(TargetOutcome {
                    target: "Google Drive",
                    ok: true,
                    detail: if gd_pulled { "pulled & merged".into() } else { "no remote snapshot yet".into() },
                });
            } else {
                match serde_json::to_string(&merged) {
                    Err(e) => outcomes.push(TargetOutcome { target: "Google Drive", ok: false, detail: e.to_string() }),
                    Ok(payload) => {
                        let kb = (payload.len() / 1024).max(1);
                        let created = gd_file_id_resolved.is_none();
                        match crate::gdrive::upload_sync_file(&client, &tok, &folder_id, gd_file_id_resolved.as_deref(), &payload).await {
                            Ok(_) => {
                                let verb = if created { "created" } else { "synced" };
                                outcomes.push(TargetOutcome {
                                    target: "Google Drive",
                                    ok: true,
                                    detail: format!("{verb}, {kb} KB"),
                                });
                            }
                            Err(e) => {
                                if crate::gdrive::is_session_expired_error(&e) {
                                    gdrive_session_expired = true;
                                }
                                outcomes.push(TargetOutcome { target: "Google Drive", ok: false, detail: e });
                            }
                        }
                    }
                }
            }
        }
    }

    if outcomes.is_empty() {
        outcomes.push(TargetOutcome {
            target: "Sync",
            ok: false,
            detail: "Enable Google Drive, GitHub Gist, or Cloud folder first.".into(),
        });
    }

    SyncOutcome {
        outcomes,
        merged,
        new_gist_id,
        new_gdrive_folder_id,
        gdrive_session_expired,
        synced_at: now_millis(),
        apply_remote: mode != SyncMode::PushOnly,
    }
}

// ═══ Local store health & rolling automatic snapshots ═══

#[derive(Clone, Debug)]
pub struct StoreFileHealth {
    pub key: String,
    pub bytes: u64,
    pub has_backup: bool,
}

#[derive(Clone, Debug)]
pub struct LocalSnapshotInfo {
    pub path: PathBuf,
    pub name: String,
    pub bytes: u64,
}

pub fn inspect_store_health(data_dir: &Path) -> Vec<StoreFileHealth> {
    let keys = [
        "settings",
        "playlists",
        "favorites",
        "plays",
        "daily_stats",
        "history",
        "follows",
        "library",
        "online",
        "blocked",
    ];
    keys.iter()
        .filter_map(|&k| {
            let p = data_dir.join(format!("{k}.json"));
            let meta = fs::metadata(&p).ok()?;
            let has_backup = data_dir.join(format!("{k}.json.bak")).is_file();
            Some(StoreFileHealth {
                key: k.to_string(),
                bytes: meta.len(),
                has_backup,
            })
        })
        .collect()
}

pub fn backups_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("backups")
}

pub fn list_local_snapshots(data_dir: &Path) -> Vec<LocalSnapshotInfo> {
    let dir = backups_dir(data_dir);
    let Ok(rd) = fs::read_dir(&dir) else { return Vec::new() };
    let mut items: Vec<LocalSnapshotInfo> = rd
        .filter_map(Result::ok)
        .filter_map(|e| {
            let p = e.path();
            if !p.is_file() { return None; }
            let name = p.file_name()?.to_str()?.to_string();
            if !name.ends_with(".json") { return None; }
            let bytes = fs::metadata(&p).ok()?.len();
            Some(LocalSnapshotInfo { path: p, name, bytes })
        })
        .collect();
    items.sort_by(|a, b| b.name.cmp(&a.name));
    items
}

pub fn write_rolling_snapshot(data_dir: &Path, json_payload: &str) -> Result<LocalSnapshotInfo, String> {
    let dir = backups_dir(data_dir);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let ts = now_millis();
    let day = crate::models::day_key_from_millis(ts);
    let name = format!("snapshot-{day}-{ts}.json");
    let path = dir.join(&name);
    let tmp = dir.join(format!("{name}.tmp"));
    {
        use std::io::Write;
        let mut f = fs::File::create(&tmp).map_err(|e| e.to_string())?;
        f.write_all(json_payload.as_bytes()).map_err(|e| e.to_string())?;
        f.sync_all().map_err(|e| e.to_string())?;
    }
    crate::store::rename_retrying(&tmp, &path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        e.to_string()
    })?;
    let mut existing = list_local_snapshots(data_dir);
    if existing.len() > MAX_LOCAL_SNAPSHOTS {
        for old in existing.drain(MAX_LOCAL_SNAPSHOTS..) {
            let _ = fs::remove_file(old.path);
        }
    }
    Ok(LocalSnapshotInfo {
        bytes: json_payload.len() as u64,
        path,
        name,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_settings_strips_secrets_and_machine_paths() {
        let mut s = Settings::default();
        s.download_dir = r"D:\CustomDL".into();
        s.spotify_client_secret = "super-secret".into();
        s.sync_github_gist_id = "abc123".into();
        s.theme = "midnight".into();
        let map = portable_settings_map(&s);
        assert!(!map.contains_key("downloadDir"));
        assert!(!map.contains_key("spotifyClientSecret"));
        assert!(!map.contains_key("syncGithubGistId"));
        assert_eq!(map.get("theme").and_then(Value::as_str), Some("midnight"));
    }

    #[test]
    fn merge_snapshots_unions_favorites_playlists_and_gcounter_daily_stats() {
        let mut a = SyncSnapshot {
            version: 1,
            device_id: "pc-a".into(),
            settings_updated_at: 100,
            ..Default::default()
        };
        a.favorites.set_global(r"D:\music\Song1.mp3", true);
        a.favorites.set_in_playlist("pl1", r"D:\music\Song2.mp3", true);
        a.playlists.push(Playlist { id: "pl1".into(), name: "Mix".into(), paths: vec![r"D:\music\Song1.mp3".into()], ..Default::default() });
        a.device_daily.entry("pc-a".into()).or_default().insert("2026-12-05".into(), DailyListeningStat { plays: 4, secs: 600.0 });
        a.plays.insert(r"D:\music\Song1.mp3".into(), PlayStat { n: 3, secs: 450.0, first: 10, last: 20, title: "Song1".into(), ..Default::default() });

        let mut b = SyncSnapshot {
            version: 1,
            device_id: "pc-b".into(),
            settings_updated_at: 200,
            ..Default::default()
        };
        b.favorites.set_global(r"d:\music\song1.mp3", true); // duplicate casing
        b.favorites.set_global(r"D:\music\Song3.mp3", true);
        b.favorites.set_in_playlist("pl1", r"D:\music\Song4.mp3", true);
        b.playlists.push(Playlist { id: "pl1".into(), name: "Mix".into(), paths: vec![r"D:\music\Song3.mp3".into()], ..Default::default() });
        b.playlists.push(Playlist { id: "pl2".into(), name: "Night".into(), paths: vec![], ..Default::default() });
        b.device_daily.entry("pc-b".into()).or_default().insert("2026-12-05".into(), DailyListeningStat { plays: 5, secs: 900.0 });
        b.plays.insert(r"D:\music\Song1.mp3".into(), PlayStat { n: 6, secs: 880.0, first: 8, last: 30, title: "Song1".into(), ..Default::default() });

        let m = merge_snapshots(&a, &b, 50);
        assert_eq!(m.favorites.global.len(), 2);
        assert_eq!(m.favorites.by_playlist.get("pl1").map(Vec::len), Some(2));
        assert_eq!(m.playlists.len(), 2);
        assert_eq!(m.playlists[0].paths.len(), 2);
        let d = m.daily_stats.get("2026-12-05").expect("merged day");
        assert_eq!(d.plays, 9); // 4 + 5 across distinct devices without double count!
        assert!((d.secs - 1500.0).abs() < 0.01);
        // Re-merging with same remote is strictly idempotent!
        let m2 = merge_snapshots(&m, &b, 50);
        assert_eq!(m2.daily_stats.get("2026-12-05").unwrap().plays, 9);
        assert_eq!(m.plays.get(r"D:\music\Song1.mp3").unwrap().n, 6);
        assert_eq!(m.plays.get(r"D:\music\Song1.mp3").unwrap().first, 8);
    }

    #[test]
    fn cloud_folder_merges_primary_and_conflict_copy() {
        let dir = std::env::temp_dir().join(format!("mp-cloud-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mut s1 = SyncSnapshot { version: 1, device_id: "pc-1".into(), ..Default::default() };
        s1.favorites.set_global("a.mp3", true);
        let mut s2 = SyncSnapshot { version: 1, device_id: "pc-2".into(), ..Default::default() };
        s2.favorites.set_global("b.mp3", true);
        write_cloud_folder_snapshot(&dir, &s1).unwrap();
        fs::write(dir.join("music-player-sync-PC2-conflict.json"), serde_json::to_string(&s2).unwrap()).unwrap();
        let found = read_cloud_folder_snapshots(&dir).unwrap();
        assert_eq!(found.len(), 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rolling_snapshots_cap_at_five() {
        let dir = std::env::temp_dir().join(format!("mp-snap-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for i in 0..7 {
            write_rolling_snapshot(&dir, &format!("{{\"i\":{i}}}")).unwrap();
            std::thread::sleep(Duration::from_millis(3));
        }
        assert_eq!(list_local_snapshots(&dir).len(), MAX_LOCAL_SNAPSHOTS);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn redact_secrets_strips_github_tokens() {
        let s = format!(
            "auth failed for token {} and {}!",
            concat!("ghp", "_abc123XYZ999"),
            concat!("github_", "pat_11AA_22BB")
        );
        let clean = redact_secrets(&s);
        assert!(!clean.contains(concat!("ghp", "_")));
        assert!(!clean.contains(concat!("github_", "pat_")));
    }

    #[test]
    fn merge_snapshots_matches_cross_pc_paths_by_yt_id_and_metadata() {
        let mut local = SyncSnapshot { version: 1, device_id: "pc-1".into(), ..Default::default() };
        local.plays.insert(
            r"D:\music\Knew day [dQw4w9WgXcQ].mp3".into(),
            PlayStat { n: 4, secs: 600.0, first: 100, last: 200, title: "Knew day".into(), artist: "K".into(), ..Default::default() },
        );
        local.plays.insert(
            r"D:\music\LocalTrack.flac".into(),
            PlayStat { n: 2, secs: 300.0, first: 50, last: 150, title: "Night Sky".into(), artist: "Mika".into(), ..Default::default() },
        );

        let mut remote = SyncSnapshot { version: 1, device_id: "pc-2".into(), ..Default::default() };
        remote.plays.insert(
            r"C:\Users\Other\Music\Knew day [dQw4w9WgXcQ].mp3".into(),
            PlayStat { n: 9, secs: 1420.0, first: 80, last: 500, title: "Knew day".into(), artist: "K".into(), ..Default::default() },
        );
        remote.plays.insert(
            r"E:\Audio\LocalTrack.flac".into(),
            PlayStat { n: 7, secs: 1100.0, first: 40, last: 400, title: "  night   sky ".into(), artist: "mika".into(), ..Default::default() },
        );

        let merged = merge_snapshots(&local, &remote, 50);
        assert_eq!(merged.plays.len(), 2, "cross-PC tracks must merge without duplicating");
        let yt = merged.plays.get(r"D:\music\Knew day [dQw4w9WgXcQ].mp3").expect("keeps local path key");
        assert_eq!(yt.n, 9);
        assert_eq!(yt.first, 80);
        assert!((yt.secs - 1420.0).abs() < 0.01);
        let meta = merged.plays.get(r"D:\music\LocalTrack.flac").expect("keeps local flac path");
        assert_eq!(meta.n, 7);
        assert_eq!(meta.first, 40);
    }

    #[test]
    fn merge_snapshots_respects_stats_reset_watermark() {
        let local = SyncSnapshot {
            version: 1,
            updated_at: 5_100,
            device_id: "pc-1".into(),
            stats_reset_at: 5_000,
            ..Default::default()
        };
        let mut remote = SyncSnapshot {
            version: 1,
            updated_at: 4_000,
            device_id: "pc-2".into(),
            stats_reset_at: 0,
            ..Default::default()
        };
        remote.plays.insert(
            "old.mp3".into(),
            PlayStat { n: 12, secs: 2400.0, first: 100, last: 3_500, title: "Old".into(), ..Default::default() },
        );
        remote.daily_stats.insert("2026-12-01".into(), DailyListeningStat { plays: 12, secs: 2400.0 });
        remote.device_daily.entry("pc-2".into()).or_default().insert("2026-12-01".into(), DailyListeningStat { plays: 12, secs: 2400.0 });

        let merged = merge_snapshots(&local, &remote, 50);
        assert_eq!(merged.stats_reset_at, 5_000);
        assert!(merged.plays.is_empty(), "pre-reset plays must not resurrect");
        assert!(merged.daily_stats.is_empty(), "pre-reset daily stats must not resurrect");

        // A genuinely newer play after the reset survives.
        let mut newer_remote = remote.clone();
        newer_remote.updated_at = 6_500;
        newer_remote.plays.insert(
            "fresh.mp3".into(),
            PlayStat { n: 1, secs: 180.0, first: 6_200, last: 6_200, title: "Fresh".into(), ..Default::default() },
        );
        let merged2 = merge_snapshots(&local, &newer_remote, 50);
        assert_eq!(merged2.plays.len(), 1);
        assert!(merged2.plays.contains_key("fresh.mp3"));
    }

    #[test]
    fn sync_cloud_folder_now_merges_and_persists_stats() {
        let dir = std::env::temp_dir().join(format!("mp-cloud-now-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut s_remote = SyncSnapshot { version: 1, device_id: "pc-remote".into(), ..Default::default() };
        s_remote.device_daily.entry("pc-remote".into()).or_default().insert("2026-12-06".into(), DailyListeningStat { plays: 3, secs: 420.0 });
        write_cloud_folder_snapshot(&dir, &s_remote).unwrap();

        let mut s_local = SyncSnapshot { version: 1, device_id: "pc-local".into(), ..Default::default() };
        s_local.device_daily.entry("pc-local".into()).or_default().insert("2026-12-06".into(), DailyListeningStat { plays: 2, secs: 300.0 });
        s_local.plays.insert("yt:dQw4w9WgXcQ".into(), PlayStat { n: 2, secs: 300.0, first: 1, last: 2, title: "Track".into(), ..Default::default() });

        let (merged, bytes) = sync_cloud_folder_now(&dir, s_local, 50).unwrap();
        assert!(bytes > 100);
        assert_eq!(merged.daily_stats.get("2026-12-06").unwrap().plays, 5);
        assert_eq!(read_cloud_folder_snapshots(&dir).unwrap()[0].1.plays.len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }
}
