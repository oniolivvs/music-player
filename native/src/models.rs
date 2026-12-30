//! Backward-compatible data models and pure domain logic matching
//! `%APPDATA%\com.oniolivvs.musicplayer\*.json` written by previous builds.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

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
fn d_font_family() -> String { "jakarta".into() }
fn d_gdrive_folder() -> String { crate::gdrive::DEFAULT_GDRIVE_FOLDER.into() }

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
    #[serde(default = "d_font_family")]
    pub font_family: String,
    #[serde(default = "d_true")]
    pub sync_auto: bool,
    #[serde(default = "d_true")]
    pub playlist_dedup_on_add: bool,
    #[serde(default)]
    pub sync_github_enabled: bool,
    #[serde(default)]
    pub sync_github_gist_id: String,
    #[serde(default)]
    pub sync_cloud_enabled: bool,
    #[serde(default)]
    pub sync_cloud_dir: String,
    #[serde(default)]
    pub sync_gdrive_enabled: bool,
    #[serde(default)]
    pub sync_gdrive_client_id: String,
    #[serde(default = "d_gdrive_folder")]
    pub sync_gdrive_folder_name: String,
    #[serde(default)]
    pub sync_gdrive_folder_id: String,
    #[serde(default)]
    pub sync_last_at: u64,
    #[serde(default)]
    pub settings_updated_at: u64,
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
        if s.font_family != "jakarta" && s.font_family != "system" {
            s.font_family = "jakarta".into();
        }
        s.dl_concurrency = s.dl_concurrency.clamp(1, 6);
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
            album: String::new(),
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
        let a = self.album.trim();
        if a.is_empty() || a.eq_ignore_ascii_case("youtube") {
            "—"
        } else {
            a
        }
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

/// Global and per-playlist favorites persisted in `favorites.json`.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FavoritesStore {
    #[serde(default)]
    pub global: Vec<String>,
    #[serde(default, alias = "by_playlist")]
    pub by_playlist: HashMap<String, Vec<String>>,
}

impl FavoritesStore {
    pub fn is_global(&self, path: &str) -> bool {
        let np = norm_path(path);
        self.global.iter().any(|p| norm_path(p) == np)
    }

    pub fn is_in_playlist(&self, playlist_id: &str, path: &str) -> bool {
        let np = norm_path(path);
        self.by_playlist
            .get(playlist_id)
            .is_some_and(|list| list.iter().any(|p| norm_path(p) == np))
    }

    pub fn is_any(&self, path: &str, playlist_id: Option<&str>) -> bool {
        self.is_global(path) || playlist_id.is_some_and(|id| self.is_in_playlist(id, path))
    }

    pub fn set_global(&mut self, path: &str, on: bool) {
        let np = norm_path(path);
        if on {
            if !self.global.iter().any(|p| norm_path(p) == np) {
                self.global.push(path.to_string());
            }
        } else {
            self.global.retain(|p| norm_path(p) != np);
        }
    }

    pub fn set_in_playlist(&mut self, playlist_id: &str, path: &str, on: bool) {
        if playlist_id.is_empty() {
            return;
        }
        let np = norm_path(path);
        if on {
            let list = self.by_playlist.entry(playlist_id.to_string()).or_default();
            if !list.iter().any(|p| norm_path(p) == np) {
                list.push(path.to_string());
            }
        } else if let Some(list) = self.by_playlist.get_mut(playlist_id) {
            list.retain(|p| norm_path(p) != np);
            if list.is_empty() {
                self.by_playlist.remove(playlist_id);
            }
        }
    }

    pub fn playlist_list(&self, playlist_id: &str) -> &[String] {
        self.by_playlist.get(playlist_id).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn remove_playlist(&mut self, playlist_id: &str) {
        self.by_playlist.remove(playlist_id);
    }

    pub fn remove_track(&mut self, path: &str) {
        let np = norm_path(path);
        self.global.retain(|p| norm_path(p) != np);
        self.by_playlist.retain(|_, list| {
            list.retain(|p| norm_path(p) != np);
            !list.is_empty()
        });
    }

    pub fn total_unique_count(&self) -> usize {
        let mut set: HashSet<String> = self.global.iter().map(|p| norm_path(p)).collect();
        for list in self.by_playlist.values() {
            for p in list {
                set.insert(norm_path(p));
            }
        }
        set.len()
    }

    pub fn merge_from(&mut self, other: &FavoritesStore) {
        for p in &other.global {
            self.set_global(p, true);
        }
        for (pid, list) in &other.by_playlist {
            for p in list {
                self.set_in_playlist(pid, p, true);
            }
        }
    }
}

/// Daily listening bucket persisted in `daily_stats.json` (keyed `"YYYY-MM-DD"`).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct DailyListeningStat {
    #[serde(default)]
    pub plays: u64,
    #[serde(default)]
    pub secs: f64,
}

/// Authoritative playback position synchronizer anchored to `rodio::Sink::get_pos()`.
/// Eliminates wall-clock drift / stuck `3:50 / 3:50` timers during slow file open,
/// delayed resume seeks, failed/keyframe seeks, gapless transitions, and stream buffering.
#[derive(Clone, Debug, Default)]
pub struct PositionTracker {
    pub displayed_base: f64,
    pub epoch_ready: bool,
    pub pending_seek: Option<f64>,
    pub pending_seek_sent: bool,
    pub pending_seek_age_secs: f64,
    pub gapless_offset: f64,
    pub seen_queued_two: bool,
    pub last_raw_pos: f64,
    pub stall_secs: f64,
    pub buffering: bool,
    pub interp_since_poll: f64,
}

impl PositionTracker {
    pub fn reset_for_track(&mut self, initial_seek_secs: f64) {
        let s = initial_seek_secs.max(0.0);
        self.displayed_base = s;
        self.epoch_ready = false;
        self.pending_seek = if s > 0.5 { Some(s) } else { None };
        self.pending_seek_sent = false;
        self.pending_seek_age_secs = 0.0;
        self.gapless_offset = 0.0;
        self.seen_queued_two = false;
        self.last_raw_pos = 0.0;
        self.stall_secs = 0.0;
        self.buffering = true;
        self.interp_since_poll = 0.0;
    }

    pub fn request_seek(&mut self, target_secs: f64, dispatched_now: bool) {
        let t = target_secs.max(0.0);
        self.displayed_base = t;
        self.pending_seek = Some(t);
        self.pending_seek_sent = dispatched_now;
        self.pending_seek_age_secs = 0.0;
        self.gapless_offset = 0.0;
        self.stall_secs = 0.0;
        self.interp_since_poll = 0.0;
    }

    pub fn on_pause(&mut self, engine_pos_if_ready: Option<f64>) {
        if let Some(raw) = engine_pos_if_ready {
            if self.pending_seek.is_none() {
                self.displayed_base = (raw - self.gapless_offset).max(0.0);
            }
        }
        self.buffering = false;
        self.stall_secs = 0.0;
        self.interp_since_poll = 0.0;
    }

    pub fn on_gapless_advance(&mut self, raw_pos: f64, prev_dur: f64) {
        // Handle both rodio behaviors: resetting `get_pos()` to 0 OR continuing cumulatively.
        self.gapless_offset = if prev_dur > 2.0 && raw_pos > prev_dur * 0.5 {
            raw_pos
        } else {
            0.0
        };
        self.displayed_base = (raw_pos - self.gapless_offset).max(0.0);
        self.last_raw_pos = raw_pos;
        self.pending_seek = None;
        self.pending_seek_sent = false;
        self.pending_seek_age_secs = 0.0;
        self.seen_queued_two = false;
        self.stall_secs = 0.0;
        self.buffering = false;
        self.interp_since_poll = 0.0;
    }

    /// Reconcile against an audio status sample taken `dt_secs` after the previous poll.
    /// Returns `Some(target)` if a pending seek now needs to be dispatched to the newly installed sink.
    pub fn reconcile(
        &mut self,
        epoch_matches: bool,
        raw_pos: f64,
        paused: bool,
        finished: bool,
        queued: u32,
        dt_secs: f64,
    ) -> Option<f64> {
        let dt = dt_secs.clamp(0.0, 2.0);
        self.interp_since_poll = 0.0;
        if !epoch_matches {
            // Audio worker is still opening the file or connecting the HTTP stream: freeze timer!
            self.epoch_ready = false;
            self.buffering = true;
            return None;
        }
        if !self.epoch_ready {
            self.epoch_ready = true;
            self.last_raw_pos = raw_pos;
            self.stall_secs = 0.0;
        }
        if queued >= 2 {
            self.seen_queued_two = true;
        }

        // Dispatch deferred resume/pre-ready seek now that the real sink is installed.
        if let Some(target) = self.pending_seek {
            if !self.pending_seek_sent && !finished {
                self.pending_seek_sent = true;
                self.pending_seek_age_secs = 0.0;
                self.displayed_base = target;
                return Some(target);
            }
            let track_pos = (raw_pos - self.gapless_offset).max(0.0);
            if (track_pos - target).abs() <= 1.5 {
                // Seek landed cleanly — snap directly to authoritative engine position.
                self.pending_seek = None;
                self.pending_seek_sent = false;
                self.pending_seek_age_secs = 0.0;
                self.displayed_base = track_pos;
                self.last_raw_pos = raw_pos;
                self.stall_secs = 0.0;
                self.buffering = false;
                return None;
            }
            self.pending_seek_age_secs += dt;
            if self.pending_seek_age_secs < 1.8 {
                self.displayed_base = target;
                self.buffering = true;
                return None;
            }
            // Grace timeout elapsed (e.g. non-seekable stream or coarse keyframe):
            // drop the requested target and converge immediately to the real audio position!
            self.pending_seek = None;
            self.pending_seek_sent = false;
            self.pending_seek_age_secs = 0.0;
        }

        let track_pos = (raw_pos - self.gapless_offset).max(0.0);
        let moved = (raw_pos - self.last_raw_pos).abs() > 0.008;
        if moved {
            self.last_raw_pos = raw_pos;
            self.stall_secs = 0.0;
            self.buffering = false;
        } else if !paused && !finished {
            self.stall_secs += dt;
            self.buffering = self.stall_secs >= 0.65;
        } else {
            self.buffering = false;
        }
        self.displayed_base = track_pos;
        None
    }

    /// Position to paint on screen, adding at most `0.28 s` of smooth sub-poll interpolation
    /// ONLY when audio is actively advancing (never races ahead when stalled or buffering!).
    pub fn display_secs(&self, playing: bool, since_last_poll_secs: f64, dur: f64) -> f64 {
        let interp = if playing
            && self.epoch_ready
            && !self.buffering
            && self.pending_seek.is_none()
            && self.stall_secs < 0.45
        {
            since_last_poll_secs.clamp(0.0, 0.28)
        } else {
            0.0
        };
        let raw = (self.displayed_base + interp).max(0.0);
        if dur > 0.0 { raw.min(dur) } else { raw }
    }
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
    pub bps: u64,
    pub status_note: Option<String>,
    pub auto_retries: u8,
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

/// Convert Unix days since 1970-01-01 into `(year, month 1..=12, day 1..=31)`.
/// Uses Howard Hinnant's exact civil-from-days algorithm (zero external crates).
fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y as i32, m as u32, d as u32)
}

pub fn day_key_from_millis(ms: u64) -> String {
    let days = (ms / 86_400_000) as i64;
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

pub fn short_day_label(key: &str) -> String {
    if key.is_ascii() && key.len() >= 10 {
        format!("{}/{}", &key[8..10], &key[5..7])
    } else {
        key.to_string()
    }
}

pub fn last_n_day_keys(now_ms: u64, n: usize) -> Vec<String> {
    let today = (now_ms / 86_400_000) as i64;
    (0..n)
        .rev()
        .map(|offset| {
            let (y, m, d) = civil_from_days(today - offset as i64);
            format!("{y:04}-{m:02}-{d:02}")
        })
        .collect()
}

/// Returns `0` Night (00–05), `1` Morning (06–11), `2` Afternoon (12–17), `3` Evening (18–23).
pub fn hour_bucket_from_millis(ms: u64) -> usize {
    let hour = ((ms / 3_600_000) % 24) as usize;
    (hour / 6).min(3)
}

pub fn format_relative_ts(ts_ms: u64, now_ms: u64) -> String {
    if ts_ms == 0 {
        return "Never".into();
    }
    let diff_secs = now_ms.saturating_sub(ts_ms) / 1000;
    if diff_secs < 45 {
        "Just now".into()
    } else if diff_secs < 3600 {
        format!("{} min ago", diff_secs / 60)
    } else if diff_secs < 86_400 {
        format!("{} h ago", diff_secs / 3600)
    } else {
        let days = diff_secs / 86_400;
        if days == 1 { "Yesterday".into() } else { format!("{days} days ago ({})", day_key_from_millis(ts_ms)) }
    }
}

/// Seed `daily_stats` once from existing `history` timestamps when upgrading from an older version.
pub fn seed_daily_stats_from_history(
    daily: &mut BTreeMap<String, DailyListeningStat>,
    history: &[HistoryEntry],
) -> bool {
    if !daily.is_empty() || history.is_empty() {
        return false;
    }
    for h in history {
        if h.at == 0 { continue; }
        let key = day_key_from_millis(h.at);
        let e = daily.entry(key).or_default();
        e.plays += 1;
        e.secs += h.duration_secs as f64;
    }
    !daily.is_empty()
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
pub struct DayPoint {
    pub key: String,
    pub short_label: String,
    pub plays: u64,
    pub secs: f64,
}

#[derive(Clone, Debug, Default)]
pub struct ArtistSpotlight {
    pub name: String,
    pub plays: u64,
    pub secs: f64,
    pub distinct_tracks: usize,
    pub share_pct: u32,
}

#[derive(Clone, Debug, Default)]
pub struct PlaylistStatRow {
    pub id: String,
    pub name: String,
    pub plays: u64,
    pub secs: f64,
    pub heard_tracks: usize,
    pub total_tracks: usize,
    pub fav_count: usize,
}

#[derive(Clone, Debug, Default)]
pub struct StatsSummary {
    pub total_plays: u64,
    pub total_secs: f64,
    pub distinct_tracks: usize,
    pub distinct_artists: usize,
    pub library_count: usize,
    pub played_in_lib_count: usize,
    pub unplayed_count: usize,
    pub coverage_pct: u32,
    pub active_days_span: u64,
    pub active_days_count: usize,
    pub avg_mins_per_play: f64,
    pub avg_mins_per_active_day: f64,
    pub favorites_count: usize,
    pub plays_last_7_days: u64,
    pub secs_last_7_days: f64,
    pub current_streak_days: u32,
    pub peak_day_label: String,
    pub peak_day_plays: u64,
    pub trend_14d: Vec<DayPoint>,
    pub dayparts: [u64; 4],
    pub favorite: Option<StatRow>,
    pub top_artist_spotlight: Option<ArtistSpotlight>,
    pub most_tracks: Vec<StatRow>,
    pub most_tracks_by_time: Vec<StatRow>,
    pub least_tracks: Vec<StatRow>,
    pub top_artists: Vec<StatRow>,
    pub top_artists_by_time: Vec<StatRow>,
    pub least_artists: Vec<StatRow>,
    pub top_albums: Vec<StatRow>,
    pub top_albums_by_time: Vec<StatRow>,
    pub top_playlists: Vec<PlaylistStatRow>,
}

#[allow(dead_code)]
pub fn compute_stats(tracks: &[LibTrack], plays: &HashMap<String, PlayStat>) -> StatsSummary {
    compute_stats_full(tracks, plays, &[], &[], &BTreeMap::new(), &FavoritesStore::default(), now_millis())
}

pub fn compute_stats_full(
    tracks: &[LibTrack],
    plays: &HashMap<String, PlayStat>,
    playlists: &[Playlist],
    history: &[HistoryEntry],
    daily_stats: &BTreeMap<String, DailyListeningStat>,
    favorites: &FavoritesStore,
    now_ms: u64,
) -> StatsSummary {
    let by_norm: HashMap<String, &LibTrack> = tracks.iter().map(|t| (norm_path(&t.path), t)).collect();
    let plays_by_norm: HashMap<String, &PlayStat> = plays.iter().map(|(k, v)| (norm_path(k), v)).collect();
    let mut total_plays = 0u64;
    let mut total_secs = 0.0f64;
    let mut min_ts = u64::MAX;
    let mut max_ts = 0u64;
    let mut track_rows: Vec<StatRow> = Vec::new();
    let mut artists: HashMap<String, (u64, f64, usize)> = HashMap::new();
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
        let np = norm_path(path);
        let lib = by_norm.get(&np).copied();
        if lib.is_some() {
            played_in_lib.insert(np);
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
        let clean_album = |s: &str| {
            let t = s.trim();
            !t.is_empty() && !t.eq_ignore_ascii_case("youtube")
        };
        let album = if clean_album(&st.album) {
            st.album.clone()
        } else if let Some(t) = lib {
            if !clean_album(&t.album) { "Unknown Album".into() } else { t.album.clone() }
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
        ae.2 += 1;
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

    let mut most_tracks_by_time = track_rows.clone();
    most_tracks_by_time.sort_by(|a, b| {
        b.secs
            .partial_cmp(&a.secs)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.plays.cmp(&a.plays))
    });
    most_tracks_by_time.truncate(12);

    let mut least_tracks = track_rows;
    least_tracks.sort_by(|a, b| {
        a.plays
            .cmp(&b.plays)
            .then_with(|| a.secs.partial_cmp(&b.secs).unwrap_or(std::cmp::Ordering::Equal))
    });
    least_tracks.truncate(12);

    let distinct_artists = artists.len();
    let artist_full: Vec<(String, u64, f64, usize)> = artists
        .into_iter()
        .map(|(k, (n, s, dt))| (k, n, s, dt))
        .collect();
    let mut artist_sorted = artist_full.clone();
    artist_sorted.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal)));
    let top_artist_spotlight = artist_sorted.first().map(|(name, n, s, dt)| ArtistSpotlight {
        name: name.clone(),
        plays: *n,
        secs: *s,
        distinct_tracks: *dt,
        share_pct: if total_plays > 0 { ((*n as f64 / total_plays as f64) * 100.0).round() as u32 } else { 0 },
    });

    let top_artists: Vec<StatRow> = artist_sorted
        .into_iter()
        .take(10)
        .map(|(k, n, s, dt)| StatRow {
            label: k,
            sub: format!("{dt} tracks"),
            path: None,
            plays: n,
            secs: s,
        })
        .collect();

    let mut artist_by_time = artist_full.clone();
    artist_by_time.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal).then_with(|| b.1.cmp(&a.1)));
    let top_artists_by_time: Vec<StatRow> = artist_by_time
        .into_iter()
        .take(10)
        .map(|(k, n, s, dt)| StatRow {
            label: k,
            sub: format!("{dt} tracks"),
            path: None,
            plays: n,
            secs: s,
        })
        .collect();

    let mut artist_least = artist_full;
    artist_least.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal)));
    let least_artists: Vec<StatRow> = artist_least
        .into_iter()
        .take(10)
        .map(|(k, n, s, _)| StatRow { label: k, sub: String::new(), path: None, plays: n, secs: s })
        .collect();

    let album_rows: Vec<StatRow> = albums
        .into_iter()
        .map(|(k, (art, n, s))| StatRow { label: k, sub: art, path: None, plays: n, secs: s })
        .collect();
    let mut top_albums = album_rows.clone();
    top_albums.sort_by(|a, b| b.plays.cmp(&a.plays).then_with(|| b.secs.partial_cmp(&a.secs).unwrap_or(std::cmp::Ordering::Equal)));
    top_albums.truncate(10);

    let mut top_albums_by_time = album_rows;
    top_albums_by_time.sort_by(|a, b| b.secs.partial_cmp(&a.secs).unwrap_or(std::cmp::Ordering::Equal).then_with(|| b.plays.cmp(&a.plays)));
    top_albums_by_time.truncate(10);

    // Top playlists aggregation (plays, listening secs, heard coverage, local favs)
    let mut top_playlists: Vec<PlaylistStatRow> = playlists
        .iter()
        .map(|pl| {
            let mut pl_plays = 0u64;
            let mut pl_secs = 0.0f64;
            let mut heard = 0usize;
            for p in &pl.paths {
                if let Some(st) = plays_by_norm.get(&norm_path(p)) {
                    if st.n > 0 {
                        pl_plays += st.n;
                        pl_secs += st.secs.max(0.0);
                        heard += 1;
                    }
                }
            }
            PlaylistStatRow {
                id: pl.id.clone(),
                name: pl.name.clone(),
                plays: pl_plays,
                secs: pl_secs,
                heard_tracks: heard,
                total_tracks: pl.paths.len(),
                fav_count: favorites.playlist_list(&pl.id).len(),
            }
        })
        .collect();
    top_playlists.sort_by(|a, b| {
        b.plays
            .cmp(&a.plays)
            .then_with(|| b.secs.partial_cmp(&a.secs).unwrap_or(std::cmp::Ordering::Equal))
            .then_with(|| b.total_tracks.cmp(&a.total_tracks))
    });
    top_playlists.truncate(8);

    // Effective daily activity map (merges persisted daily_stats with history/plays timestamps for rich trends)
    let mut eff_daily: BTreeMap<String, DailyListeningStat> = daily_stats.clone();
    if eff_daily.is_empty() {
        for h in history {
            if h.at > 0 {
                let e = eff_daily.entry(day_key_from_millis(h.at)).or_default();
                e.plays += 1;
                e.secs += h.duration_secs as f64;
            }
        }
        // Also fold play `last` timestamps for days not present in trimmed history
        let mut from_plays: BTreeMap<String, DailyListeningStat> = BTreeMap::new();
        for st in plays.values() {
            if st.n > 0 && st.last > 0 {
                let e = from_plays.entry(day_key_from_millis(st.last)).or_default();
                e.plays += st.n;
                e.secs += st.secs.max(0.0);
            }
        }
        for (k, v) in from_plays {
            eff_daily
                .entry(k)
                .and_modify(|cur| {
                    cur.plays = cur.plays.max(v.plays);
                    cur.secs = cur.secs.max(v.secs);
                })
                .or_insert(v);
        }
    }

    let keys_14 = last_n_day_keys(now_ms, 14);
    let mut trend_14d = Vec::with_capacity(14);
    let mut plays_last_7_days = 0u64;
    let mut secs_last_7_days = 0.0f64;
    for (idx, k) in keys_14.into_iter().enumerate() {
        let st = eff_daily.get(&k).cloned().unwrap_or_default();
        if idx >= 7 {
            plays_last_7_days += st.plays;
            secs_last_7_days += st.secs;
        }
        trend_14d.push(DayPoint {
            short_label: short_day_label(&k),
            key: k,
            plays: st.plays,
            secs: st.secs,
        });
    }

    // Active days count, peak day & current consecutive-day streak
    let active_days_count = eff_daily.values().filter(|d| d.plays > 0 || d.secs >= 10.0).count();
    let (peak_day_label, peak_day_plays) = eff_daily
        .iter()
        .max_by_key(|(_, d)| d.plays)
        .filter(|(_, d)| d.plays > 0)
        .map(|(k, d)| (short_day_label(k), d.plays))
        .unwrap_or_else(|| ("—".into(), 0));

    let today_days = (now_ms / 86_400_000) as i64;
    let mut streak = 0u32;
    let has_day = |day_num: i64| -> bool {
        let (y, m, d) = civil_from_days(day_num);
        let key = format!("{y:04}-{m:02}-{d:02}");
        eff_daily.get(&key).is_some_and(|st| st.plays > 0 || st.secs >= 10.0)
    };
    let start_offset = if has_day(today_days) { 0 } else if has_day(today_days - 1) { 1 } else { -1 };
    if start_offset >= 0 {
        let mut cursor = today_days - start_offset;
        while has_day(cursor) && streak < 3650 {
            streak += 1;
            cursor -= 1;
        }
    }

    // Time-of-day distribution (from history, fallback to plays.last timestamps)
    let mut dayparts = [0u64; 4];
    for h in history {
        if h.at > 0 {
            dayparts[hour_bucket_from_millis(h.at)] += 1;
        }
    }
    if dayparts.iter().sum::<u64>() == 0 {
        for st in plays.values() {
            if st.n > 0 && st.last > 0 {
                dayparts[hour_bucket_from_millis(st.last)] += st.n;
            }
        }
    }

    let distinct_tracks = plays.values().filter(|s| s.n > 0).count();
    let library_count = tracks.len();
    let played_in_lib_count = played_in_lib.len();
    let unplayed_count = library_count.saturating_sub(played_in_lib_count);
    let coverage_pct = if library_count > 0 {
        ((played_in_lib_count as f64 / library_count as f64) * 100.0).round() as u32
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
    let denom_days = active_days_count.max(1) as f64;
    let avg_mins_per_active_day = (total_secs / 60.0) / denom_days;

    StatsSummary {
        total_plays,
        total_secs,
        distinct_tracks,
        distinct_artists,
        library_count,
        played_in_lib_count,
        unplayed_count,
        coverage_pct,
        active_days_span,
        active_days_count,
        avg_mins_per_play,
        avg_mins_per_active_day,
        favorites_count: favorites.total_unique_count(),
        plays_last_7_days,
        secs_last_7_days,
        current_streak_days: streak,
        peak_day_label,
        peak_day_plays,
        trend_14d,
        dayparts,
        favorite,
        top_artist_spotlight,
        most_tracks,
        most_tracks_by_time,
        least_tracks,
        top_artists,
        top_artists_by_time,
        least_artists,
        top_albums,
        top_albums_by_time,
        top_playlists,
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

    #[test]
    fn position_tracker_defers_resume_seek_until_epoch_ready_and_never_drifts_when_stalled() {
        let mut pt = PositionTracker::default();
        pt.reset_for_track(154.0);
        // Old sink epoch still active -> must NOT advance past 154s and must NOT dispatch seek yet.
        assert_eq!(pt.reconcile(false, 12.0, false, false, 1, 0.5), None);
        assert!(pt.buffering);
        assert_eq!(pt.display_secs(true, 1.0, 230.0), 154.0);

        // New sink epoch arrives -> dispatches deferred seek once!
        assert_eq!(pt.reconcile(true, 0.0, false, false, 1, 0.25), Some(154.0));
        // While seek hasn't landed (< 1.8s), holds at 154.0 cleanly.
        assert_eq!(pt.reconcile(true, 0.1, false, false, 1, 0.25), None);
        assert_eq!(pt.display_secs(true, 0.2, 230.0), 154.0);

        // Seek lands at 154.2s -> snaps to real rodio position!
        assert_eq!(pt.reconcile(true, 154.2, false, false, 1, 0.25), None);
        assert!(!pt.buffering);
        assert!((pt.display_secs(true, 0.0, 230.0) - 154.2).abs() < 0.01);

        // Stream stalls at 154.2s for 1s -> freezes instead of running to 230/230!
        pt.reconcile(true, 154.2, false, false, 1, 0.35);
        pt.reconcile(true, 154.2, false, false, 1, 0.35);
        assert!(pt.buffering);
        assert!((pt.display_secs(true, 5.0, 230.0) - 154.2).abs() < 0.01);

        // Failed seek (sink stays at 10.0) falls back to real audio pos after grace window!
        pt.request_seek(200.0, true);
        for _ in 0..8 {
            pt.reconcile(true, 10.0, false, false, 1, 0.25);
        }
        assert!(pt.pending_seek.is_none());
        assert!((pt.display_secs(true, 0.0, 230.0) - 10.0).abs() < 0.01);
    }

    #[test]
    fn favorites_store_global_and_per_playlist_case_insensitive() {
        let mut fav = FavoritesStore::default();
        fav.set_global(r"D:\Music\Track.mp3", true);
        fav.set_global(r"d:\music\track.mp3", true);
        assert_eq!(fav.global.len(), 1);
        assert!(fav.is_global(r"\\?\D:\music\TRACK.MP3"));
        fav.set_in_playlist("pl-1", r"D:\Music\Local.mp3", true);
        assert!(fav.is_in_playlist("pl-1", r"d:\music\local.mp3"));
        assert!(!fav.is_global(r"D:\Music\Local.mp3"));
        assert_eq!(fav.total_unique_count(), 2);
        fav.remove_track(r"d:\music\local.mp3");
        assert!(fav.by_playlist.is_empty());
    }

    #[test]
    fn civil_day_key_matches_epoch_and_known_date() {
        assert_eq!(day_key_from_millis(0), "1970-01-01");
        // 2026-12-05T00:00:00Z = 20792 days * 86400 * 1000
        assert_eq!(day_key_from_millis(20_792 * 86_400_000), "2026-12-05");
        assert_eq!(last_n_day_keys(20_792 * 86_400_000, 14).len(), 14);
    }

    #[test]
    fn display_album_hides_youtube_placeholder_with_dash() {
        let mk = |album: &str| LibTrack {
            path: "a.m4a".into(),
            title: "T".into(),
            artist: "A".into(),
            album: album.into(),
            duration_secs: 180,
            gain: 1.0,
            thumbnail: None,
            views: None,
            extra: HashMap::new(),
        };
        assert_eq!(mk("").display_album(), "—");
        assert_eq!(mk("YouTube").display_album(), "—");
        assert_eq!(mk("  youtube  ").display_album(), "—");
        assert_eq!(mk("Collins").display_album(), "Collins");
    }
}
