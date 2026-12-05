//! Backward-compatible data models and pure domain logic matching
//! `%APPDATA%\com.oniolivvs.musicplayer\*.json` written by previous builds.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

fn d_true() -> bool { true }
fn d_accent() -> String { "violet".into() }
fn d_ca() -> String { "#8B5CF6".into() }
fn d_cb() -> String { "#A78BFA".into() }
fn d_art_ms() -> u32 { 500 }
fn d_vol() -> u8 { 80 }
fn d_repeat() -> String { "off".into() }
fn d_track_click() -> String { "single".into() }
fn d_rpc_target() -> String { "auto".into() }
fn d_hist_limit() -> usize { 50 }
fn d_icon_only() -> String { "auto".into() }
fn d_topbar_pad() -> u16 { 13 }
fn d_thumb_size() -> u16 { 12 }
fn d_pb_pad() -> u16 { 17 }
fn d_lyrics_mode() -> String { "original".into() }
fn d_lyrics_lang() -> String { "fr".into() }
fn d_new_track() -> String { "ask".into() }
fn d_search_limit() -> u32 { 20 }
fn d_update_mode() -> String { "auto".into() }
fn d_follow_int() -> String { "6h".into() }
fn d_follow_min() -> u32 { 360 }
fn d_sort() -> String { "default".into() }
fn d_theme() -> String { "dark".into() }
fn d_cbg() -> String { "#0b0b0f".into() }
fn d_cpanel() -> String { "#111218".into() }
fn d_ctext() -> String { "#f3f4f7".into() }
fn d_radius() -> u16 { 12 }
fn d_ui_scale() -> u16 { 100 }
fn d_bg_text() -> String { "auto".into() }
fn d_layout() -> String { "balanced".into() }
fn d_one_u8() -> u8 { 1 }
fn d_two_u8() -> u8 { 2 }
fn d_side_w() -> f32 { 268.0 }
fn d_np_w() -> f32 { 330.0 }
fn d_yt_sections() -> String { "forYou,trending,current,history".into() }
fn d_yt_limit() -> u32 { 12 }
fn d_yt_view() -> String { "grid".into() }
fn d_yt_view_touch() -> String { "list".into() }
fn d_pl_preview() -> u32 { 25 }
fn d_dl_quality() -> String { "best".into() }
fn d_dl_conc() -> usize { 3 }
fn d_bg_blur() -> u16 { 18 }
fn d_bg_dim() -> u16 { 45 }
fn d_panel_alpha() -> u16 { 85 }
fn d_gain() -> f32 { 1.0 }
fn d_cover_mode() -> String { "first".into() }

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    #[serde(default = "d_accent")]
    pub accent: String,
    #[serde(default = "d_ca")]
    pub custom_accent_a: String,
    #[serde(default = "d_cb")]
    pub custom_accent_b: String,
    #[serde(default = "d_true")]
    pub show_art: bool,
    #[serde(default)]
    pub compact_rows: bool,
    #[serde(default = "d_true")]
    pub animations: bool,
    #[serde(default = "d_art_ms")]
    pub artwork_transition_ms: u32,
    #[serde(default = "d_true")]
    pub smooth_scroll: bool,
    #[serde(default = "d_vol")]
    pub default_volume: u8,
    #[serde(default = "d_true")]
    pub normalize_default: bool,
    #[serde(default)]
    pub shuffle_default: bool,
    #[serde(default = "d_repeat")]
    pub repeat_default: String,
    #[serde(default = "d_true")]
    pub notify_on_change: bool,
    #[serde(default = "d_track_click")]
    pub track_click: String,
    #[serde(default)]
    pub rpc_enabled: bool,
    #[serde(default)]
    pub rpc_client_id: String,
    #[serde(default = "d_rpc_target")]
    pub rpc_target: String,
    #[serde(default = "d_true")]
    pub preload_next: bool,
    #[serde(default)]
    pub continue_with_library: bool,
    #[serde(default = "d_true")]
    pub resume_playback: bool,
    #[serde(default = "d_true")]
    pub resume_downloads: bool,
    #[serde(default = "d_hist_limit")]
    pub history_limit: usize,
    #[serde(default)]
    pub rpc_delay: u32,
    #[serde(default)]
    pub rpc_pause_clear: u32,
    #[serde(default)]
    pub compact_topbar: bool,
    #[serde(default = "d_icon_only")]
    pub icon_only: String,
    #[serde(default)]
    pub hide_pl_names: bool,
    #[serde(default = "d_topbar_pad")]
    pub topbar_pad: u16,
    #[serde(default)]
    pub slider_image: String,
    #[serde(default = "d_thumb_size")]
    pub thumb_size: u16,
    #[serde(default = "d_pb_pad")]
    pub pb_pad: u16,
    #[serde(default)]
    pub download_dir: String,
    #[serde(default)]
    pub shared_tracks_dir: String,
    #[serde(default = "d_true")]
    pub prefer_local: bool,
    #[serde(default)]
    pub auto_save_imports: bool,
    #[serde(default)]
    pub auto_follow_imports: bool,
    #[serde(default)]
    pub auto_download_follows: bool,
    #[serde(default)]
    pub auto_lyrics: bool,
    #[serde(default)]
    pub lyrics_save_local: bool,
    #[serde(default = "d_lyrics_mode")]
    pub lyrics_language_mode: String,
    #[serde(default = "d_lyrics_lang")]
    pub lyrics_language: String,
    #[serde(default = "d_true")]
    pub lyrics_youtube_captions: bool,
    #[serde(default = "d_true")]
    pub lyrics_lrclib: bool,
    #[serde(default)]
    pub auto_alternative_sources: bool,
    #[serde(default = "d_new_track")]
    pub new_track_behavior: String,
    #[serde(default = "d_search_limit")]
    pub search_limit: u32,
    #[serde(default)]
    pub spotify_client_id: String,
    #[serde(default)]
    pub spotify_client_secret: String,
    #[serde(default)]
    pub ytdlp_path: String,
    #[serde(default)]
    pub ytdlp_args: String,
    #[serde(default)]
    pub dependency_check_on_launch: bool,
    #[serde(default)]
    pub auto_install_dependencies: bool,
    #[serde(default)]
    pub cookies_browser: String,
    #[serde(default)]
    pub start_on_boot: bool,
    #[serde(default)]
    pub setup_done: bool,
    #[serde(default = "d_update_mode")]
    pub update_mode: String,
    #[serde(default = "d_follow_int")]
    pub follow_interval: String,
    #[serde(default = "d_follow_min")]
    pub follow_interval_minutes: u32,
    #[serde(default = "d_sort")]
    pub sort_mode: String,
    #[serde(default = "d_theme")]
    pub theme: String,
    #[serde(default = "d_cbg")]
    pub custom_bg: String,
    #[serde(default = "d_cpanel")]
    pub custom_panel: String,
    #[serde(default = "d_ctext")]
    pub custom_text: String,
    #[serde(default = "d_radius")]
    pub radius: u16,
    #[serde(default = "d_ui_scale")]
    pub ui_scale: u16,
    #[serde(default = "d_bg_text")]
    pub bg_text_mode: String,
    #[serde(default = "d_true")]
    pub ui_sources: bool,
    #[serde(default = "d_true")]
    pub ui_src_buttons: bool,
    #[serde(default = "d_true")]
    pub ui_playlists: bool,
    #[serde(default = "d_true")]
    pub ui_import_btn: bool,
    #[serde(default = "d_true")]
    pub ui_sort_sel: bool,
    #[serde(default = "d_true")]
    pub ui_nav_history: bool,
    #[serde(default = "d_true")]
    pub ui_nav_stats: bool,
    #[serde(default = "d_true")]
    pub ui_nav_yt_feed: bool,
    #[serde(default = "d_true")]
    pub ui_player_shuffle: bool,
    #[serde(default = "d_true")]
    pub ui_player_repeat: bool,
    #[serde(default = "d_true")]
    pub ui_player_volume: bool,
    #[serde(default = "d_true")]
    pub ui_player_progress: bool,
    #[serde(default = "d_true")]
    pub ui_player_now: bool,
    #[serde(default = "d_layout")]
    pub ui_layout: String,
    #[serde(default)]
    pub coll_sources: bool,
    #[serde(default)]
    pub coll_playlists: bool,
    #[serde(default = "d_true")]
    pub col_album: bool,
    #[serde(default = "d_true")]
    pub col_dur: bool,
    #[serde(default = "d_true")]
    pub np_docked: bool,
    #[serde(default = "d_one_u8")]
    pub np_dock_mode_version: u8,
    #[serde(default)]
    pub ui_np_open: bool,
    #[serde(default = "d_side_w")]
    pub side_w: f32,
    #[serde(default = "d_true")]
    pub reco_enabled: bool,
    #[serde(default = "d_true")]
    pub yt_feed_enabled: bool,
    #[serde(default = "d_yt_sections")]
    pub yt_feed_sections: String,
    #[serde(default)]
    pub yt_feed_region: String,
    #[serde(default = "d_yt_limit")]
    pub yt_feed_limit: u32,
    #[serde(default = "d_np_w")]
    pub np_w: f32,
    #[serde(default = "d_yt_view")]
    pub yt_view: String,
    #[serde(default = "d_yt_view_touch")]
    pub yt_view_touch: String,
    #[serde(default = "d_true")]
    pub yt_include_videos: bool,
    #[serde(default = "d_true")]
    pub yt_include_playlists: bool,
    #[serde(default = "d_pl_preview")]
    pub playlist_preview_count: u32,
    #[serde(default = "d_dl_quality")]
    pub download_quality: String,
    #[serde(default = "d_dl_conc")]
    pub dl_concurrency: usize,
    #[serde(default)]
    pub shuffle_search_only: bool,
    #[serde(default = "d_two_u8")]
    pub shuffle_search_scope_version: u8,
    #[serde(default)]
    pub storage_cap_mb: u64,
    #[serde(default)]
    pub show_blocked: bool,
    #[serde(default)]
    pub bg_image: String,
    #[serde(default)]
    pub artwork_theme: bool,
    #[serde(default = "d_bg_blur")]
    pub bg_blur: u16,
    #[serde(default = "d_bg_dim")]
    pub bg_dim: u16,
    #[serde(default = "d_panel_alpha")]
    pub panel_alpha: u16,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        serde_json::from_str("{}").expect("default settings")
    }
}

impl Settings {
    pub fn from_json(raw: &str) -> Self {
        let mut s: Self = if raw.trim().is_empty() {
            Self::default()
        } else {
            serde_json::from_str(raw).unwrap_or_default()
        };
        // Strip retired cloud-sync/OAuth keys matching src/settings.js
        for stale in ["ghToken", "gistId", "syncToken", "syncEnabled", "cloudSync"] {
            s.extra.remove(stale);
        }
        s.side_w = s.side_w.clamp(170.0, 440.0);
        s.np_w = s.np_w.clamp(240.0, 540.0);
        s.ui_scale = s.ui_scale.clamp(75, 150);
        s.radius = s.radius.clamp(0, 22);
        s.bg_blur = s.bg_blur.min(40);
        s.bg_dim = s.bg_dim.min(90);
        s.panel_alpha = s.panel_alpha.clamp(20, 100);
        s.default_volume = s.default_volume.min(100);
        s.dl_concurrency = s.dl_concurrency.clamp(1, 4);
        s.artwork_transition_ms = s.artwork_transition_ms.min(5000);
        s.search_limit = s.search_limit.clamp(5, 50);
        s.yt_feed_limit = s.yt_feed_limit.clamp(4, 50);
        s.thumb_size = s.thumb_size.clamp(8, 20);
        s
    }

    pub fn repeat_mode(&self) -> RepeatMode {
        match self.repeat_default.as_str() {
            "all" => RepeatMode::All,
            "one" => RepeatMode::One,
            _ => RepeatMode::Off,
        }
    }

    pub fn set_repeat_mode(&mut self, mode: RepeatMode) {
        self.repeat_default = match mode {
            RepeatMode::Off => "off",
            RepeatMode::All => "all",
            RepeatMode::One => "one",
        }
        .into();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepeatMode {
    Off,
    All,
    One,
}

impl RepeatMode {
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Repeat: off",
            Self::All => "Repeat: all",
            Self::One => "Repeat: one",
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LibTrack {
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub duration_secs: u64,
    #[serde(default = "d_gain")]
    pub gain: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub views: Option<u64>,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

impl LibTrack {
    pub fn is_online(&self) -> bool {
        self.path.starts_with("yt:")
    }

    pub fn yt_id(&self) -> Option<String> {
        yt_id_for_path(&self.path)
    }

    pub fn from_core(t: crate::library::Track) -> Self {
        Self {
            path: t.path,
            title: t.title,
            artist: t.artist,
            album: t.album,
            duration_secs: t.duration_secs,
            gain: if t.gain.is_finite() && t.gain > 0.0 { t.gain } else { 1.0 },
            thumbnail: None,
            views: None,
            extra: HashMap::new(),
        }
    }

    pub fn from_online(t: &crate::youtube::OnlineTrack) -> Self {
        Self {
            path: format!("yt:{}", t.id),
            title: t.title.clone(),
            artist: t.artist.clone(),
            album: "YouTube".into(),
            duration_secs: t.duration_secs,
            gain: 1.0,
            thumbnail: if t.thumbnail.is_empty() { None } else { Some(t.thumbnail.clone()) },
            views: t.views,
            extra: HashMap::new(),
        }
    }

    pub fn display_title(&self) -> &str {
        if !self.title.is_empty() {
            &self.title
        } else {
            self.path
                .rsplit(['\\', '/'])
                .next()
                .unwrap_or(&self.path)
        }
    }

    pub fn display_artist(&self) -> &str {
        if self.artist.is_empty() { "Unknown artist" } else { &self.artist }
    }

    pub fn display_album(&self) -> &str {
        if self.album.is_empty() { "—" } else { &self.album }
    }

    pub fn block_key(&self) -> String {
        if let Some(id) = self.yt_id() {
            format!("id:{id}")
        } else {
            format!("path:{}", norm_path(&self.path))
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LibraryCache {
    #[serde(default)]
    pub folders: Vec<String>,
    #[serde(default)]
    pub tracks: Vec<LibTrack>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Playlist {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub paths: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub banner_image: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub follow_image: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_image: Option<String>,
    #[serde(default = "d_cover_mode")]
    pub cover_mode: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_opacity: Option<u8>,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PlayStat {
    #[serde(default)]
    pub n: u64,
    #[serde(default)]
    pub secs: f64,
    #[serde(default)]
    pub first: u64,
    #[serde(default)]
    pub last: u64,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct HistoryEntry {
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<String>,
    #[serde(default)]
    pub duration_secs: u64,
    #[serde(default)]
    pub at: u64,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FollowEntry {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub playlist_id: String,
    #[serde(default)]
    pub auto_download: bool,
    #[serde(default = "d_true")]
    pub enabled: bool,
    #[serde(default)]
    pub last_checked: u64,
    #[serde(default)]
    pub known_ids: Vec<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PlaybackSaved {
    #[serde(default)]
    pub index: usize,
    #[serde(default)]
    pub position: f64,
    #[serde(default)]
    pub shuffle: bool,
}

#[derive(Clone, Debug)]
pub struct LyricLine {
    pub time_secs: Option<f64>,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DlStatus {
    Queued,
    Running { pct: u8 },
    Done,
    Failed(String),
    Blocked(String),
    Cancelled,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct DlItem {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub dir: String,
    pub playlist_id: Option<String>,
    pub status: DlStatus,
}

/// Normalize a Windows/POSIX path for case-insensitive comparison (`\\?\` stripped, `/` separators).
pub fn norm_path(p: &str) -> String {
    let stripped = p
        .strip_prefix("\\\\?\\")
        .or_else(|| p.strip_prefix("//?/"))
        .unwrap_or(p);
    let unified = stripped.replace('\\', "/");
    let trimmed = unified.trim_end_matches('/');
    trimmed.to_lowercase()
}

/// Case-insensitive Windows-safe containment test matching our v0.22.165 fix.
pub fn in_folder(track_path: &str, folder: &str) -> bool {
    if track_path.starts_with("yt:") || folder.is_empty() {
        return false;
    }
    let tp = norm_path(track_path);
    let fd = norm_path(folder);
    if tp == fd {
        return true;
    }
    tp.starts_with(&fd) && tp.as_bytes().get(fd.len()) == Some(&b'/')
}

pub fn yt_id_for_path(path: &str) -> Option<String> {
    if let Some(rest) = path.strip_prefix("yt:") {
        let id = rest.trim();
        if id.len() == 11 {
            return Some(id.to_string());
        }
    }
    // Extract `[XXXXXXXXXXX]` bracketed YouTube ID at end of local filename stem
    let fname = path.rsplit(['\\', '/']).next().unwrap_or(path);
    let stem = fname.rsplit_once('.').map(|(s, _)| s).unwrap_or(fname);
    if stem.ends_with(']') && stem.len() >= 13 {
        let bytes = stem.as_bytes();
        let open = stem.len() - 13;
        if bytes[open] == b'[' {
            let candidate = &stem[open + 1..stem.len() - 1];
            if candidate
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            {
                return Some(candidate.to_string());
            }
        }
    }
    None
}

pub fn now_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn format_time(secs: f64) -> String {
    if !secs.is_finite() || secs < 0.0 {
        return "0:00".into();
    }
    let total = secs.floor() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

pub fn format_total_duration(total_secs: u64) -> String {
    let h = total_secs / 3600;
    let m = (total_secs % 3600) / 60;
    if h > 0 {
        format!("{h}h {m:02}m")
    } else if m > 0 {
        format!("{m} min")
    } else {
        format!("{total_secs} s")
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

pub fn format_views(v: u64) -> String {
    if v >= 1_000_000_000 {
        format!("{:.1}B views", v as f64 / 1e9)
    } else if v >= 1_000_000 {
        format!("{:.1}M views", v as f64 / 1e6)
    } else if v >= 1_000 {
        format!("{:.1}K views", v as f64 / 1e3)
    } else {
        format!("{v} views")
    }
}

pub fn folder_display_name(folder: &str) -> String {
    let trimmed = folder.trim_end_matches(['\\', '/']);
    let leaf = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed);
    if leaf.is_empty() {
        folder.to_string()
    } else {
        leaf.to_string()
    }
}

/// Fisher-Yates shuffle pinning `pin_pos` (if valid) at index 0.
pub fn build_shuffled_order(len: usize, pin_pos: Option<usize>) -> Vec<usize> {
    let mut order: Vec<usize> = (0..len).collect();
    if len <= 1 {
        return order;
    }
    let start = if let Some(p) = pin_pos.filter(|&i| i < len) {
        order.swap(0, p);
        1
    } else {
        0
    };
    let mut seed_bytes = [0u8; 8];
    let _ = getrandom::fill(&mut seed_bytes);
    let mut state = u64::from_le_bytes(seed_bytes) | 1;
    let mut next_rand = || {
        // xorshift64*
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        state.wrapping_mul(0x2545_F491_4F6C_DD1D)
    };
    for i in (start + 1..len).rev() {
        let span = (i - start + 1) as u64;
        let j = start + (next_rand() % span) as usize;
        order.swap(i, j);
    }
    order
}

/// Parse LRC (`[mm:ss.xx] text`), WebVTT (`00:01:02.300 --> ...`), or plain lyrics.
pub fn parse_lyrics(content: &str, format: &str) -> Vec<LyricLine> {
    let fmt = format.to_lowercase();
    let mut out = Vec::new();
    if fmt == "vtt" || content.trim_start().starts_with("WEBVTT") {
        let mut cur_t: Option<f64> = None;
        for raw in content.lines() {
            let line = raw.trim();
            if line.is_empty() || line == "WEBVTT" || line.starts_with("NOTE") || line.starts_with("Kind:") || line.starts_with("Language:") {
                continue;
            }
            if let Some((left, _)) = line.split_once("-->") {
                cur_t = parse_vtt_ts(left.trim());
                continue;
            }
            let cleaned = strip_simple_tags(line);
            if !cleaned.is_empty() {
                if out.last().map(|l: &LyricLine| l.text == cleaned).unwrap_or(false) {
                    continue;
                }
                out.push(LyricLine { time_secs: cur_t, text: cleaned });
            }
        }
        return out;
    }

    let mut has_ts = false;
    for raw in content.lines() {
        let mut rest = raw.trim();
        let mut times = Vec::new();
        while rest.starts_with('[') {
            if let Some(end) = rest.find(']') {
                let tag = &rest[1..end];
                if let Some(t) = parse_lrc_ts(tag) {
                    times.push(t);
                    rest = rest[end + 1..].trim_start();
                    continue;
                }
            }
            break;
        }
        if !times.is_empty() {
            has_ts = true;
            for t in times {
                out.push(LyricLine { time_secs: Some(t), text: rest.to_string() });
            }
        } else if !rest.starts_with('[') && !rest.is_empty() {
            out.push(LyricLine { time_secs: None, text: rest.to_string() });
        }
    }
    if has_ts {
        out.sort_by(|a, b| {
            a.time_secs
                .unwrap_or(f64::MAX)
                .partial_cmp(&b.time_secs.unwrap_or(f64::MAX))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
    }
    out
}

fn parse_lrc_ts(tag: &str) -> Option<f64> {
    let (m, s) = tag.split_once(':')?;
    let mins: f64 = m.trim().parse().ok()?;
    let secs: f64 = s.trim().parse().ok()?;
    Some(mins * 60.0 + secs)
}

fn parse_vtt_ts(ts: &str) -> Option<f64> {
    let parts: Vec<&str> = ts.split(':').collect();
    match parts.as_slice() {
        [m, s] => Some(m.parse::<f64>().ok()? * 60.0 + s.replace(',', ".").parse::<f64>().ok()?),
        [h, m, s] => Some(
            h.parse::<f64>().ok()? * 3600.0
                + m.parse::<f64>().ok()? * 60.0
                + s.replace(',', ".").parse::<f64>().ok()?,
        ),
        _ => None,
    }
}

fn strip_simple_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for ch in s.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .trim()
        .to_string()
}

pub fn active_lyric_index(lines: &[LyricLine], pos_secs: f64) -> Option<usize> {
    let mut best = None;
    for (i, line) in lines.iter().enumerate() {
        if let Some(t) = line.time_secs {
            if t <= pos_secs + 0.15 {
                best = Some(i);
            } else {
                break;
            }
        }
    }
    best
}

pub fn sort_track_indices(indices: &mut [usize], tracks: &[LibTrack], mode: &str) {
    match mode {
        "title" => indices.sort_by(|&a, &b| {
            tracks[a].display_title().to_lowercase().cmp(&tracks[b].display_title().to_lowercase())
        }),
        "title-desc" => indices.sort_by(|&a, &b| {
            tracks[b].display_title().to_lowercase().cmp(&tracks[a].display_title().to_lowercase())
        }),
        "artist" => indices.sort_by(|&a, &b| {
            tracks[a]
                .display_artist()
                .to_lowercase()
                .cmp(&tracks[b].display_artist().to_lowercase())
                .then_with(|| {
                    tracks[a].display_title().to_lowercase().cmp(&tracks[b].display_title().to_lowercase())
                })
        }),
        "album" => indices.sort_by(|&a, &b| {
            tracks[a]
                .display_album()
                .to_lowercase()
                .cmp(&tracks[b].display_album().to_lowercase())
                .then_with(|| {
                    tracks[a].display_title().to_lowercase().cmp(&tracks[b].display_title().to_lowercase())
                })
        }),
        "dur" => indices.sort_by_key(|&i| tracks[i].duration_secs),
        "dur-desc" => indices.sort_by(|&a, &b| tracks[b].duration_secs.cmp(&tracks[a].duration_secs)),
        _ => {}
    }
}

#[derive(Clone, Debug)]
pub struct StatRow {
    pub label: String,
    pub sub: String,
    pub path: Option<String>,
    pub plays: u64,
    pub secs: f64,
}

#[derive(Clone, Debug, Default)]
pub struct StatsSummary {
    pub total_plays: u64,
    pub total_secs: f64,
    pub distinct_tracks: usize,
    pub library_count: usize,
    pub unplayed_count: usize,
    pub coverage_pct: u32,
    pub active_days_span: u64,
    pub avg_mins_per_play: f64,
    pub favorite: Option<StatRow>,
    pub most_tracks: Vec<StatRow>,
    pub least_tracks: Vec<StatRow>,
    pub top_artists: Vec<StatRow>,
    pub least_artists: Vec<StatRow>,
    pub top_albums: Vec<StatRow>,
}

pub fn compute_stats(tracks: &[LibTrack], plays: &HashMap<String, PlayStat>) -> StatsSummary {
    let by_path: HashMap<&str, &LibTrack> = tracks.iter().map(|t| (t.path.as_str(), t)).collect();
    let mut total_plays = 0u64;
    let mut total_secs = 0.0f64;
    let mut min_ts = u64::MAX;
    let mut max_ts = 0u64;
    let mut track_rows: Vec<StatRow> = Vec::new();
    let mut artists: HashMap<String, (u64, f64)> = HashMap::new();
    let mut albums: HashMap<String, (String, u64, f64)> = HashMap::new();
    let mut played_in_lib: HashSet<String> = HashSet::new();

    for (path, st) in plays {
        if st.n == 0 {
            continue;
        }
        total_plays += st.n;
        total_secs += st.secs.max(0.0);
        if st.first > 0 {
            min_ts = min_ts.min(st.first);
            max_ts = max_ts.max(st.first);
        }
        if st.last > 0 {
            min_ts = min_ts.min(st.last);
            max_ts = max_ts.max(st.last);
        }
        let lib = by_path.get(path.as_str()).copied();
        if lib.is_some() {
            played_in_lib.insert(norm_path(path));
        }
        let title = if !st.title.is_empty() {
            st.title.clone()
        } else if let Some(t) = lib {
            t.display_title().to_string()
        } else {
            path.rsplit(['\\', '/']).next().unwrap_or(path).to_string()
        };
        let artist = if !st.artist.is_empty() {
            st.artist.clone()
        } else if let Some(t) = lib {
            t.display_artist().to_string()
        } else {
            "Unknown artist".into()
        };
        let album = if !st.album.is_empty() {
            st.album.clone()
        } else if let Some(t) = lib {
            if t.album.is_empty() { "Unknown Album".into() } else { t.album.clone() }
        } else {
            "Unknown Album".into()
        };
        track_rows.push(StatRow {
            label: title,
            sub: artist.clone(),
            path: Some(path.clone()),
            plays: st.n,
            secs: st.secs.max(0.0),
        });
        let ae = artists.entry(artist.clone()).or_default();
        ae.0 += st.n;
        ae.1 += st.secs.max(0.0);
        let ale = albums.entry(album).or_insert_with(|| (artist, 0, 0.0));
        ale.1 += st.n;
        ale.2 += st.secs.max(0.0);
    }

    let mut most_tracks = track_rows.clone();
    most_tracks.sort_by(|a, b| {
        b.plays
            .cmp(&a.plays)
            .then_with(|| b.secs.partial_cmp(&a.secs).unwrap_or(std::cmp::Ordering::Equal))
    });
    let favorite = most_tracks.first().cloned();
    most_tracks.truncate(12);

    let mut least_tracks = track_rows;
    least_tracks.sort_by(|a, b| {
        a.plays
            .cmp(&b.plays)
            .then_with(|| a.secs.partial_cmp(&b.secs).unwrap_or(std::cmp::Ordering::Equal))
    });
    least_tracks.truncate(12);

    let artist_rows: Vec<StatRow> = artists
        .into_iter()
        .map(|(k, (n, s))| StatRow { label: k, sub: String::new(), path: None, plays: n, secs: s })
        .collect();
    let mut top_artists = artist_rows.clone();
    top_artists.sort_by(|a, b| b.plays.cmp(&a.plays).then_with(|| b.secs.partial_cmp(&a.secs).unwrap_or(std::cmp::Ordering::Equal)));
    top_artists.truncate(10);

    let mut least_artists = artist_rows;
    least_artists.sort_by(|a, b| a.plays.cmp(&b.plays).then_with(|| a.secs.partial_cmp(&b.secs).unwrap_or(std::cmp::Ordering::Equal)));
    least_artists.truncate(10);

    let mut top_albums: Vec<StatRow> = albums
        .into_iter()
        .map(|(k, (art, n, s))| StatRow { label: k, sub: art, path: None, plays: n, secs: s })
        .collect();
    top_albums.sort_by(|a, b| b.plays.cmp(&a.plays).then_with(|| b.secs.partial_cmp(&a.secs).unwrap_or(std::cmp::Ordering::Equal)));
    top_albums.truncate(10);

    let distinct_tracks = plays.values().filter(|s| s.n > 0).count();
    let library_count = tracks.len();
    let unplayed_count = library_count.saturating_sub(played_in_lib.len());
    let coverage_pct = if library_count > 0 {
        ((played_in_lib.len() as f64 / library_count as f64) * 100.0).round() as u32
    } else {
        0
    };
    let active_days_span = if min_ts <= max_ts && max_ts > 0 {
        ((max_ts - min_ts) / 86_400_000) + 1
    } else {
        0
    };
    let avg_mins_per_play = if total_plays > 0 {
        (total_secs / total_plays as f64) / 60.0
    } else {
        0.0
    };

    StatsSummary {
        total_plays,
        total_secs,
        distinct_tracks,
        library_count,
        unplayed_count,
        coverage_pct,
        active_days_span,
        avg_mins_per_play,
        favorite,
        most_tracks,
        least_tracks,
        top_artists,
        least_artists,
        top_albums,
    }
}

pub enum ImportUrlKind {
    Spotify,
    YouTubePlaylist,
    YouTubeVideo(String),
    Unknown,
}

pub fn classify_import_url(raw: &str) -> ImportUrlKind {
    let s = raw.trim();
    let lower = s.to_lowercase();
    if lower.contains("open.spotify.com/") || lower.starts_with("spotify:") {
        return ImportUrlKind::Spotify;
    }
    if lower.contains("list=") || lower.contains("/playlist") {
        return ImportUrlKind::YouTubePlaylist;
    }
    if let Some(id) = extract_youtube_video_id(s) {
        return ImportUrlKind::YouTubeVideo(id);
    }
    ImportUrlKind::Unknown
}

pub fn extract_youtube_video_id(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.len() == 11 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
        return Some(s.to_string());
    }
    if let Some(pos) = s.find("v=") {
        let cand: String = s[pos + 2..].chars().take(11).collect();
        if cand.len() == 11 && cand.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
            return Some(cand);
        }
    }
    for prefix in ["youtu.be/", "/shorts/", "/embed/", "/live/"] {
        if let Some(pos) = s.find(prefix) {
            let cand: String = s[pos + prefix.len()..].chars().take(11).collect();
            if cand.len() == 11 && cand.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
                return Some(cand);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_folder_windows_case_and_verbatim() {
        assert!(in_folder(r"\\?\D:\Music\Track.mp3", r"d:\music"));
        assert!(in_folder(r"D:\music\sub\a.mp3", r"D:\music\"));
        assert!(!in_folder(r"D:\music2\a.mp3", r"D:\music"));
        assert!(!in_folder("yt:abcdefghijk", r"D:\music"));
    }

    #[test]
    fn yt_id_extraction_from_paths() {
        assert_eq!(yt_id_for_path("yt:Ui88jlfPz84").as_deref(), Some("Ui88jlfPz84"));
        assert_eq!(yt_id_for_path(r"D:\music\Knew day [NBXArBj6Gjw].mp3").as_deref(), Some("NBXArBj6Gjw"));
        assert_eq!(yt_id_for_path(r"D:\music\plain.mp3"), None);
    }

    #[test]
    fn shuffle_pins_current_at_zero() {
        let ord = build_shuffled_order(50, Some(17));
        assert_eq!(ord.len(), 50);
        assert_eq!(ord[0], 17);
        let set: HashSet<usize> = ord.into_iter().collect();
        assert_eq!(set.len(), 50);
    }

    #[test]
    fn parse_lrc_synced_and_active() {
        let lrc = "[00:01.00] First\n[00:05.50] Second\n[00:12.00] Third";
        let lines = parse_lyrics(lrc, "lrc");
        assert_eq!(lines.len(), 3);
        assert_eq!(active_lyric_index(&lines, 0.2), None);
        assert_eq!(active_lyric_index(&lines, 6.0), Some(1));
        assert_eq!(active_lyric_index(&lines, 20.0), Some(2));
    }

    #[test]
    fn real_appdata_roundtrip_if_present() {
        let Some(dir) = dirs::config_dir().map(|d| d.join(tauri::IDENTIFIER)) else { return };
        if !dir.join("library.json").is_file() { return; }
        let lib_raw = std::fs::read_to_string(dir.join("library.json")).unwrap();
        let lib: LibraryCache = serde_json::from_str(&lib_raw).expect("library.json parse");
        assert!(!lib.tracks.is_empty());
        if let Ok(sr) = std::fs::read_to_string(dir.join("settings.json")) {
            let s = Settings::from_json(&sr);
            assert!(s.ui_scale >= 75);
        }
        if let Ok(pr) = std::fs::read_to_string(dir.join("playlists.json")) {
            let pls: Vec<Playlist> = serde_json::from_str(&pr).expect("playlists.json parse");
            assert!(!pls.is_empty());
        }
        if let Ok(plr) = std::fs::read_to_string(dir.join("plays.json")) {
            let plays: HashMap<String, PlayStat> = serde_json::from_str(&plr).expect("plays.json parse");
            let summary = compute_stats(&lib.tracks, &plays);
            assert_eq!(summary.library_count, lib.tracks.len());
        }
    }
}
