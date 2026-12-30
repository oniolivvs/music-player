//! Root `App` state, startup JSON loader, strictly event-driven repaint scheduler,
//! audio playback & gapless controller, YouTube/rustypipe integration, download queue
//! pump, Discord RPC, Windows SMTC (`souvlaki`), toast notifications, and dynamic
//! artwork palette crossfader.

use crate::audio::AudioController;
use crate::diagnostics::DiagnosticEvent;
use crate::library::DuplicateFileGroup;
use crate::models::{
    build_shuffled_order, classify_import_url, compute_stats_full, day_key_from_millis, in_folder,
    norm_path, now_millis, parse_lyrics, seed_daily_stats_from_history, sort_track_indices,
    yt_id_for_path, DailyListeningStat, DlItem, DlStatus, FavoritesStore, FollowEntry,
    HistoryEntry, ImportUrlKind, LibTrack, LibraryCache, LyricLine, PlayStat, PlaybackSaved,
    Playlist, PositionTracker, RepeatMode, Settings, StatsSummary,
};
use crate::runtime::Task;
use crate::share::ShareStatus;
use crate::sync::{LocalSnapshotInfo, LocalSyncMeta, StoreFileHealth, SyncMode, SyncOutcome};
use crate::textures::Textures;
use crate::theme::{self, DynamicPalette, Palette};
use crate::updater::{ReleaseInfo, UpdatePhase, UpdateStatus};
use crate::views;
use crate::widgets;
use crate::youtube::{Channel, DependencyReport, DlState, OnlineTrack, PlaylistHit, PlaylistImport, YtCfg, YtState};
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Stroke, Vec2};
use parking_lot::Mutex;
#[cfg(target_os = "windows")]
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MainView {
    Library,
    Source(String),
    Playlist(String),
    History,
    Stats,
    YouTubeFeed,
    YouTubeSearch,
    YouTubeChannel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsTab {
    Interface,
    Appearance,
    Playback,
    LyricsSources,
    Apis,
    Dependencies,
    Disk,
    Backup,
    CloudSync,
    System,
}

#[derive(Clone, Debug)]
pub struct TrackDragState {
    pub view_key: String,
    pub from_vis: usize,
    pub track_path: String,
    pub title: String,
    pub artist: String,
    pub press_pos: Pos2,
    pub pressed_at: Instant,
    pub active: bool,
    pub target_insert: usize,
    pub scroll_y: Option<f32>,
    pub blocked_hint_shown: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RailMode {
    QuickPicks,
    Favorites,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FavScope {
    Global,
    Local,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatsMetric {
    Plays,
    Time,
}

#[derive(Clone, Debug, Default)]
pub struct FavoriteChoiceState {
    pub track_path: String,
    pub track_title: String,
    pub track_artist: String,
    pub selected_playlist_id: Option<String>,
    pub from_active_playlist: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ImportModalState {
    pub url: String,
    pub custom_name: String,
    pub target_playlist_id: Option<String>,
    pub save_local: bool,
    pub follow: bool,
    pub auto_download_follow: bool,
    pub busy: bool,
    pub error: bool,
    pub status: Option<String>,
    pub first_focus: bool,
}

#[derive(Clone, Debug)]
pub struct PlDetailState {
    pub hit: PlaylistHit,
    pub tracks: Vec<OnlineTrack>,
    pub loading: bool,
    pub error: Option<String>,
}

impl PlDetailState {
    pub fn empty() -> Self {
        Self {
            hit: PlaylistHit { url: String::new(), title: String::new(), author: String::new(), thumbnail: String::new(), count: 0 },
            tracks: Vec::new(),
            loading: false,
            error: None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct PlVisualState {
    pub playlist_id: String,
    pub cover_mode: String,
    pub image: String,
    pub banner_image: String,
    pub image_opacity: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DupTab {
    #[default]
    Exact,
    Advanced,
}

#[derive(Clone, Debug)]
pub struct DupState {
    pub tab: DupTab,
    pub loading: bool,
    pub groups: Vec<DuplicateFileGroup>,
    pub keep_idx: Vec<usize>,
    pub error: Option<String>,
    pub smart_loading: bool,
    pub smart_scanned: bool,
    pub smart_groups: Vec<crate::smart_dedup::SmartDupGroup>,
    pub smart_progress: Option<std::sync::Arc<crate::smart_dedup::SmartScanProgress>>,
    pub smart_scope_playlist: Option<String>,
    pub smart_include_audio_fp: bool,
    pub smart_delete_local_files: bool,
}

impl Default for DupState {
    fn default() -> Self {
        Self {
            tab: DupTab::Exact,
            loading: false,
            groups: Vec::new(),
            keep_idx: Vec::new(),
            error: None,
            smart_loading: false,
            smart_scanned: false,
            smart_groups: Vec::new(),
            smart_progress: None,
            smart_scope_playlist: None,
            smart_include_audio_fp: true,
            smart_delete_local_files: true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct MergePlaylistsState {
    pub name: String,
    pub selected_ids: Vec<String>,
    pub smart_dedup: bool,
    pub auto_remove_source_dups: bool,
    pub first_focus: bool,
}

#[derive(Clone, Debug)]
pub struct PlaylistDupPromptState {
    pub playlist_id: String,
    pub playlist_name: String,
    pub candidate_path: String,
    pub candidate_title: String,
    pub candidate_artist: String,
    pub candidate_is_online: bool,
    pub existing_title: String,
    pub existing_artist: String,
    pub match_kind: crate::smart_dedup::SmartMatchKind,
    pub confidence: u8,
    pub reason: String,
}

#[derive(Clone, Debug, Default)]
pub struct AltPickerState {
    pub source_path: String,
    pub source_title: String,
    pub loading: bool,
    pub candidates: Vec<OnlineTrack>,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub enum PromptAction {
    NewPlaylist,
    RenamePlaylist(String),
    ManualSourceFolder,
}

#[derive(Clone, Debug)]
pub enum ConfirmAction {
    DeletePlaylist(String),
    RemoveSource(String),
    DeleteFile(String),
    ClearHistory,
    ResetStats,
    ResetSettings,
}

pub enum Modal {
    Settings,
    Import(ImportModalState),
    PlaylistDetail(PlDetailState),
    PlaylistVisual(PlVisualState),
    Duplicates(DupState),
    AlternativePicker(AltPickerState),
    AddToPlaylist(OnlineTrack),
    FavoriteChoice(FavoriteChoiceState),
    MergePlaylists(MergePlaylistsState),
    PlaylistDupPrompt(PlaylistDupPromptState),
    Setup,
    Prompt {
        title: String,
        hint: String,
        value: String,
        confirm_label: String,
        action: PromptAction,
        first_focus: bool,
    },
    Confirm {
        title: String,
        message: String,
        confirm_label: String,
        danger: bool,
        action: ConfirmAction,
    },
}

struct ToastMsg {
    text: String,
    error: bool,
    expires_at: Instant,
}

struct StreamResolution {
    token: u64,
    path: String,
    gain: f32,
    result: Result<String, String>,
}

struct ImportResult {
    title: String,
    tracks: Vec<OnlineTrack>,
    is_playlist: bool,
    req: ImportModalState,
}

struct DlFinished {
    id: String,
    playlist_id: Option<String>,
    duration_secs: Option<u64>,
    result: Result<String, String>,
}

pub struct App {
    pub started: Instant,
    first_frame_done: bool,
    pub audio: AudioController,
    pub textures: Textures,

    // Persisted stores (100% compatible with %APPDATA%\com.oniolivvs.musicplayer\*.json)
    pub settings: Settings,
    pub folders: Vec<String>,
    pub tracks: Vec<LibTrack>,
    track_index: HashMap<String, usize>,
    local_by_yt_id: HashMap<String, usize>,
    pub online_meta: HashMap<String, LibTrack>,
    pub playlists: Vec<Playlist>,
    pub plays: HashMap<String, PlayStat>,
    pub daily_stats: BTreeMap<String, DailyListeningStat>,
    pub favorites: FavoritesStore,
    pub history: Vec<HistoryEntry>,
    pub follows: Vec<FollowEntry>,
    pub blocked: HashSet<String>,
    pub dlblock: HashMap<String, Value>,
    pub sync_meta: LocalSyncMeta,

    // View state
    pub view: MainView,
    pub search_query: String,
    pub focus_search: bool,
    pub visible_tracks: Vec<usize>,
    pub reco_tracks: Vec<usize>,
    pub rail_mode: RailMode,
    pub fav_scope: FavScope,
    pub rail_scroll_x: f32,
    pub rail_scroll_target_x: Option<f32>,
    pub track_drag: Option<TrackDragState>,
    pub stats_cache: StatsSummary,
    pub stats_metric: StatsMetric,
    pub stats_show_least: bool,
    pub sources_open: bool,
    pub dl_drawer_open: bool,
    pub modal: Option<Modal>,
    pub settings_tab: SettingsTab,
    pub show_spotify_id: bool,
    pub show_spotify_secret: bool,

    // Playback state
    pub queue: Vec<String>,
    pub order: Vec<usize>,
    pub order_pos: usize,
    pub shuffle: bool,
    pub playing: bool,
    pub loading_stream: bool,
    pub current_epoch: u64,
    pub preloaded_next_path: Option<String>,
    pub pos_tracker: PositionTracker,
    last_audio_poll: Instant,
    pub seek_preview: Option<f64>,
    pub volume: f32,
    pub last_nonzero_volume: f32,
    pub volume_pct_text: String,
    stat_logged_for_epoch: bool,
    stat_accum_secs: f64,
    stat_last_tick: Option<Instant>,
    last_stat_flush: Instant,
    toast_notified_for_epoch: bool,
    last_playback_save: Instant,
    last_settings_dirty: Option<Instant>,
    last_applied_font: String,

    // Theme & dynamic artwork palette crossfade
    dynamic_palette: Option<DynamicPalette>,
    last_palette_key: String,
    palette_from: Palette,
    palette_to: Palette,
    palette_current: Palette,
    palette_anim_start: Option<Instant>,
    last_applied_visuals: Option<Palette>,

    // Lyrics
    pub lyrics_open: bool,
    pub lyrics_loading: bool,
    pub lyrics_lines: Vec<LyricLine>,
    pub lyrics_status: String,
    pub lyrics_source: String,
    lyrics_for_path: String,
    pub last_scrolled_lyric: Option<usize>,
    lyrics_task: Option<Task<(String, Result<crate::lyrics::LyricsResult, String>)>>,

    // YouTube state
    pub yt_loading: bool,
    pub yt_error: Option<String>,
    pub yt_last_query: String,
    pub yt_search_meta: String,
    pub yt_videos: Vec<OnlineTrack>,
    pub yt_playlists: Vec<PlaylistHit>,
    pub yt_channel_hit: Option<Channel>,
    pub yt_channel: Option<Channel>,
    pub yt_channel_videos: Vec<OnlineTrack>,
    pub yt_feed_sections: Vec<(String, Vec<OnlineTrack>)>,
    yt_feed_loaded: bool,
    yt_search_task: Option<Task<Result<(Vec<OnlineTrack>, Vec<PlaylistHit>, Option<Channel>, bool, u32), String>>>,
    yt_feed_task: Option<Task<Result<Vec<(String, Vec<OnlineTrack>)>, String>>>,
    yt_channel_task: Option<Task<Result<Vec<OnlineTrack>, String>>>,
    pl_detail_task: Option<Task<Result<PlaylistImport, String>>>,

    // Downloads
    pub dl_items: Vec<DlItem>,
    dl_done_rx: Arc<Mutex<Vec<DlFinished>>>,

    // Background async tasks
    pub scanning: bool,
    scan_task: Option<Task<(Vec<String>, Result<Vec<crate::library::Track>, String>, bool)>>,
    stream_task: Option<Task<StreamResolution>>,
    import_task: Option<Task<Result<ImportResult, String>>>,
    follow_task: Option<Task<(String, Result<PlaylistImport, String>)>>,
    dup_task: Option<Task<Result<Vec<DuplicateFileGroup>, String>>>,
    dup_del_task: Option<Task<Result<Vec<crate::library::DuplicateDeleteResult>, String>>>,
    smart_dup_task: Option<Task<Vec<crate::smart_dedup::SmartDupGroup>>>,
    alt_task: Option<Task<(String, Result<Vec<OnlineTrack>, String>)>>,
    pub dep_loading: bool,
    pub dep_report: Option<DependencyReport>,
    dep_task: Option<Task<Result<DependencyReport, String>>>,
    pub detected_browsers: Vec<String>,
    browser_task: Option<Task<Vec<String>>>,
    pub rpc_status_text: String,
    rpc_probe_task: Option<Task<Result<Vec<crate::rpc::RpcClientInfo>, String>>>,
    pub folder_sizes: Vec<(String, u64)>,
    sizes_task: Option<Task<Vec<(String, u64)>>>,
    pub share_status: Option<ShareStatus>,
    share_task: Option<Task<Result<ShareStatus, String>>>,
    pub sync_busy: bool,
    pub sync_status_text: String,
    pub sync_status_err: bool,
    pub sync_token_input: String,
    pub sync_show_token: bool,
    pub sync_has_token: bool,
    pub gdrive_connected: bool,
    pub gdrive_email: String,
    pub gdrive_session_expired: bool,
    pub gdrive_has_secret: bool,
    pub gdrive_secret_input: String,
    pub gdrive_waiting: bool,
    pub gdrive_error: Option<String>,
    gdrive_auth_task: Option<Task<Result<(), String>>>,
    pub sync_detected_folders: Vec<(String, PathBuf)>,
    pub store_health: Vec<StoreFileHealth>,
    pub local_snapshots: Vec<LocalSnapshotInfo>,
    sync_task: Option<Task<SyncOutcome>>,
    sync_test_task: Option<Task<Result<String, String>>>,
    sync_dirty_ms: AtomicU64,
    sync_suppress_dirty: AtomicBool,
    sync_silent: bool,
    last_auto_sync_ms: u64,
    pub diag_events: Vec<DiagnosticEvent>,
    pub update_status: Arc<Mutex<UpdateStatus>>,
    load_failed_keys: HashSet<String>,
    pub unavailable_yt: HashSet<String>,
    consecutive_stream_errors: u8,
    last_play_was_auto: bool,
    toasts: Vec<ToastMsg>,
    shot_requested: Option<PathBuf>,
    shot_frames_waited: u8,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, started: Instant) -> Self {
        let ctx = cc.egui_ctx.clone();
        // Register repaint hook so backend events (`dl`, `media`, updater) wake egui immediately.
        let rctx = ctx.clone();
        tauri::set_repaint_hook(move || rctx.request_repaint());

        // Capture Win32 HWND for `souvlaki` Windows SMTC media controls
        // (Linux uses D-Bus MPRIS2 directly with no window handle required).
        #[cfg(target_os = "windows")]
        if let Ok(wh) = cc.window_handle() {
            if let RawWindowHandle::Win32(h) = wh.as_raw() {
                tauri::set_main_hwnd(h.hwnd.get() as *mut std::ffi::c_void);
            }
        }

        // Load all existing user JSON files synchronously once (typical total ~1.5 MB -> ~15ms).
        // Retry briefly on transient Windows antivirus/indexer locks (os error 5/32/33) and
        // record keys that existed on disk yet failed to parse so we never overwrite them with `[]`.
        let dir = tauri::data_dir().ok();
        let mut load_failed_keys: HashSet<String> = HashSet::new();
        let read_file_retrying = |path: &std::path::Path| -> std::io::Result<String> {
            for attempt in 0..4 {
                match std::fs::read_to_string(path) {
                    Err(e) if matches!(e.raw_os_error(), Some(5 | 32 | 33)) && attempt < 3 => {
                        std::thread::sleep(Duration::from_millis(35 * (attempt as u64 + 1)));
                    }
                    other => return other,
                }
            }
            std::fs::read_to_string(path)
        };
        let mut read_key = |key: &str| -> String {
            let Some(ref d) = dir else { return String::new() };
            let primary = d.join(format!("{key}.json"));
            let primary_present = match read_file_retrying(&primary) {
                Ok(raw) => {
                    let s = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
                    if s.trim().is_empty() {
                        return String::new();
                    }
                    if serde_json::from_str::<serde::de::IgnoredAny>(s).is_ok() {
                        return s.to_string();
                    }
                    true
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
                Err(e) => {
                    let _ = crate::diagnostics::record("warn", "store", &format!("read-{key}"), &e.to_string());
                    true
                }
            };
            let bak = d.join(format!("{key}.json.bak"));
            if let Ok(raw) = read_file_retrying(&bak) {
                let s = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
                if !s.trim().is_empty() && serde_json::from_str::<serde::de::IgnoredAny>(s).is_ok() {
                    if primary_present {
                        let _ = crate::diagnostics::record(
                            "warn",
                            "store",
                            &format!("fallback-bak-{key}"),
                            "Primary store file was unreadable or corrupt; loaded .bak backup",
                        );
                    }
                    return s.to_string();
                }
            }
            if primary_present || bak.exists() {
                load_failed_keys.insert(key.to_string());
                let _ = crate::diagnostics::record(
                    "error",
                    "store",
                    &format!("corrupt-{key}"),
                    "Both primary and .bak files failed to load; preserving files on disk",
                );
            }
            String::new()
        };

        let mut settings = Settings::from_json(&read_key("settings"));
        settings.start_on_boot = crate::autostart::is_enabled();

        let lib: LibraryCache = parse_or_default(&read_key("library"));
        let online_meta: HashMap<String, LibTrack> = parse_or_default(&read_key("online"));
        let playlists: Vec<Playlist> = parse_or_default(&read_key("playlists"));
        let plays: HashMap<String, PlayStat> = parse_or_default(&read_key("plays"));
        let mut daily_stats: BTreeMap<String, DailyListeningStat> = parse_or_default(&read_key("daily_stats"));
        let favorites: FavoritesStore = parse_or_default(&read_key("favorites"));
        let history: Vec<HistoryEntry> = parse_or_default(&read_key("history"));
        let seeded_daily = seed_daily_stats_from_history(&mut daily_stats, &history);
        let follows: Vec<FollowEntry> = parse_or_default(&read_key("follows"));
        let blocked_vec: Vec<String> = parse_or_default(&read_key("blocked"));
        let blocked: HashSet<String> = blocked_vec.into_iter().collect();
        let dlblock: HashMap<String, Value> = parse_or_default(&read_key("dlblock"));
        let mut sync_meta: LocalSyncMeta = parse_or_default(&read_key("sync_meta"));
        let had_device_id = !sync_meta.device_id.trim().is_empty();
        let _ = sync_meta.ensure_device_id();
        let saved_q: Vec<String> = parse_or_default(&read_key("playbackq"));
        let saved_pb: PlaybackSaved = parse_or_default(&read_key("playback"));

        for f in &lib.folders {
            crate::library::register_root(f);
        }

        let init_palette = Palette::from_settings(&settings, None, !settings.bg_image.is_empty());
        let init_font = settings.font_family.clone();
        theme::install_fonts_and_style(&ctx, &init_palette, &init_font);
        ctx.set_zoom_factor(settings.ui_scale as f32 / 100.0);

        let audio = AudioController::new();
        let vol = settings.default_volume.min(100) as f32;
        audio.set_volume((vol / 100.0).powf(1.6));
        audio.set_agc(settings.normalize_default);

        // Initialize Windows SMTC (souvlaki) with our real HWND.
        let app_handle = AppHandle;
        let _ = crate::mpris::init(&app_handle, app_handle.state::<crate::mpris::MediaState>().inner());

        let show_setup = !settings.setup_done && lib.tracks.is_empty() && tauri::test_home().is_none();

        let mut app = Self {
            started,
            first_frame_done: false,
            audio,
            textures: Textures::new(),
            settings,
            folders: lib.folders,
            tracks: lib.tracks,
            track_index: HashMap::new(),
            local_by_yt_id: HashMap::new(),
            online_meta,
            playlists,
            plays,
            daily_stats,
            favorites,
            history,
            follows,
            blocked,
            dlblock,
            sync_meta,
            view: MainView::Library,
            search_query: String::new(),
            focus_search: false,
            visible_tracks: Vec::new(),
            reco_tracks: Vec::new(),
            rail_mode: RailMode::QuickPicks,
            fav_scope: FavScope::Global,
            rail_scroll_x: 0.0,
            rail_scroll_target_x: None,
            track_drag: None,
            stats_cache: StatsSummary::default(),
            stats_metric: StatsMetric::Plays,
            stats_show_least: false,
            sources_open: false,
            dl_drawer_open: false,
            modal: if show_setup { Some(Modal::Setup) } else { None },
            settings_tab: SettingsTab::Interface,
            show_spotify_id: false,
            show_spotify_secret: false,
            queue: Vec::new(),
            order: Vec::new(),
            order_pos: 0,
            shuffle: false,
            playing: false,
            loading_stream: false,
            current_epoch: 0,
            preloaded_next_path: None,
            pos_tracker: PositionTracker::default(),
            last_audio_poll: Instant::now(),
            seek_preview: None,
            volume: vol,
            last_nonzero_volume: if vol > 0.0 { vol } else { 80.0 },
            volume_pct_text: format!("{}", vol.round() as u8),
            stat_logged_for_epoch: false,
            stat_accum_secs: 0.0,
            stat_last_tick: None,
            last_stat_flush: Instant::now(),
            toast_notified_for_epoch: false,
            last_playback_save: Instant::now(),
            last_settings_dirty: None,
            last_applied_font: init_font,
            dynamic_palette: None,
            last_palette_key: String::new(),
            palette_from: init_palette,
            palette_to: init_palette,
            palette_current: init_palette,
            palette_anim_start: None,
            last_applied_visuals: Some(init_palette),
            lyrics_open: false,
            lyrics_loading: false,
            lyrics_lines: Vec::new(),
            lyrics_status: "Select Lyrics to search.".into(),
            lyrics_source: String::new(),
            lyrics_for_path: String::new(),
            last_scrolled_lyric: None,
            lyrics_task: None,
            yt_loading: false,
            yt_error: None,
            yt_last_query: String::new(),
            yt_search_meta: String::new(),
            yt_videos: Vec::new(),
            yt_playlists: Vec::new(),
            yt_channel_hit: None,
            yt_channel: None,
            yt_channel_videos: Vec::new(),
            yt_feed_sections: Vec::new(),
            yt_feed_loaded: false,
            yt_search_task: None,
            yt_feed_task: None,
            yt_channel_task: None,
            pl_detail_task: None,
            dl_items: Vec::new(),
            dl_done_rx: Arc::new(Mutex::new(Vec::new())),
            scanning: false,
            scan_task: None,
            stream_task: None,
            import_task: None,
            follow_task: None,
            dup_task: None,
            dup_del_task: None,
            smart_dup_task: None,
            alt_task: None,
            dep_loading: false,
            dep_report: None,
            dep_task: None,
            detected_browsers: Vec::new(),
            browser_task: None,
            rpc_status_text: String::new(),
            rpc_probe_task: None,
            folder_sizes: Vec::new(),
            sizes_task: None,
            share_status: None,
            share_task: None,
            sync_busy: false,
            sync_status_text: String::new(),
            sync_status_err: false,
            sync_token_input: String::new(),
            sync_show_token: false,
            sync_has_token: crate::sync::has_github_token(),
            gdrive_connected: crate::gdrive::load_tokens().is_some(),
            gdrive_email: crate::gdrive::connected_email().unwrap_or_default(),
            gdrive_session_expired: false,
            gdrive_has_secret: crate::gdrive::effective_client_secret().is_some(),
            gdrive_secret_input: String::new(),
            gdrive_waiting: false,
            gdrive_error: None,
            gdrive_auth_task: None,
            sync_detected_folders: Vec::new(),
            store_health: Vec::new(),
            local_snapshots: Vec::new(),
            sync_task: None,
            sync_test_task: None,
            sync_dirty_ms: AtomicU64::new(0),
            sync_suppress_dirty: AtomicBool::new(false),
            sync_silent: false,
            last_auto_sync_ms: 0,
            diag_events: Vec::new(),
            update_status: Arc::new(Mutex::new(UpdateStatus::default())),
            load_failed_keys,
            unavailable_yt: HashSet::new(),
            consecutive_stream_errors: 0,
            last_play_was_auto: false,
            toasts: Vec::new(),
            shot_requested: std::env::var_os("MUSIC_PLAYER_SHOT").map(PathBuf::from),
            shot_frames_waited: 0,
        };

        let needs_meta_init = !had_device_id
            || seeded_daily
            || (app.sync_meta.device_daily.is_empty() && !app.daily_stats.is_empty());
        if needs_meta_init {
            app.sync_meta.absorb_local_daily(&app.daily_stats);
            app.sync_suppress_dirty.store(true, Ordering::Relaxed);
            if seeded_daily {
                app.save_daily_stats();
            }
            app.save_sync_meta();
            app.sync_suppress_dirty.store(false, Ordering::Relaxed);
        }
        app.rebuild_track_indices();
        app.rebuild_visible_tracks();
        app.rebuild_quick_picks();
        app.refresh_stats_cache();
        app.push_yt_config();

        // Restore last playback queue & paused position if enabled
        if app.settings.resume_playback && !saved_q.is_empty() {
            app.queue = saved_q;
            let len = app.queue.len();
            app.shuffle = saved_pb.shuffle;
            let idx = saved_pb.index.min(len.saturating_sub(1));
            app.order = if app.shuffle {
                build_shuffled_order(len, Some(idx))
            } else {
                (0..len).collect()
            };
            app.order_pos = if app.shuffle { 0 } else { idx };
            let max_d = app.current_duration_secs();
            app.pos_tracker.displayed_base = if max_d > 0.0 {
                saved_pb.position.clamp(0.0, max_d)
            } else {
                saved_pb.position.max(0.0)
            };
        }

        // Optional automated view switch for visual verification harness (`MUSIC_PLAYER_VIEW`)
        if let Ok(v) = std::env::var("MUSIC_PLAYER_VIEW") {
            match v.as_str() {
                "stats" => { app.view = MainView::Stats; app.refresh_stats_cache(); }
                "history" => { app.view = MainView::History; }
                "youtube" => { app.view = MainView::YouTubeFeed; app.ensure_yt_feed_loaded(&ctx); }
                "settings" => { app.open_settings_modal(&ctx); }
                "settings:deps" => { app.open_settings_modal(&ctx); app.settings_tab = SettingsTab::Dependencies; app.refresh_dependencies(&ctx); }
                "settings:sys" => { app.open_settings_modal(&ctx); app.settings_tab = SettingsTab::System; app.refresh_diagnostics(); }
                "settings:apis" => { app.open_settings_modal(&ctx); app.settings_tab = SettingsTab::Apis; }
                "settings:backup" => { app.open_settings_modal(&ctx); app.settings_tab = SettingsTab::Backup; app.refresh_backup_info(); }
                "settings:cloud" => { app.open_settings_modal(&ctx); app.settings_tab = SettingsTab::CloudSync; app.refresh_cloud_info(); }
                "favorites" => { app.rail_mode = RailMode::Favorites; app.fav_scope = FavScope::Global; }
                "favorites:local" => {
                    if let Some(pl) = app.playlists.first() {
                        app.view = MainView::Playlist(pl.id.clone());
                        app.rebuild_visible_tracks();
                    }
                    app.rail_mode = RailMode::Favorites;
                    app.fav_scope = FavScope::Local;
                }
                "favmodal" => {
                    if let Some(pl) = app.playlists.first() {
                        app.view = MainView::Playlist(pl.id.clone());
                        app.rebuild_visible_tracks();
                    }
                    if let Some(first_path) = app.visible_tracks.first().and_then(|&i| app.tracks.get(i)).map(|t| t.path.clone()) {
                        app.open_favorite_modal(&first_path);
                    }
                }
                "import" => { app.open_import_modal(""); }
                "np" => { app.settings.ui_np_open = true; }
                "np:artwork" => { app.settings.ui_np_open = true; app.settings.artwork_theme = true; }
                "sources" => { app.sources_open = true; }
                s if s.starts_with("ytsearch:") => {
                    let q = s.trim_start_matches("ytsearch:").to_string();
                    app.search_query = q.clone();
                    app.search_youtube(&ctx, q);
                }
                _ => {}
            }
        }

        if std::env::var_os("MUSIC_PLAYER_MUTE").is_some() {
            app.audio.set_volume(0.0);
        }
        if std::env::var_os("MUSIC_PLAYER_AUTOPLAY").is_some() && !app.tracks.is_empty() {
            if let Some(local_i) = app.visible_tracks.iter().position(|&i| !app.tracks[i].is_online()) {
                app.play_visible_at(&ctx, local_i);
            }
        }
        if std::env::var_os("MUSIC_PLAYER_TEST_TOAST").is_some() {
            app.toast("Background toast test — must stay behind modal!", false);
        }

        if app.settings.dependency_check_on_launch {
            app.refresh_dependencies(&ctx);
        }
        if app.settings.update_mode != "off" && tauri::test_home().is_none() {
            app.check_for_updates(&ctx, false);
        }
        if app.settings.sync_auto
            && app.has_configured_sync_backend()
            && (tauri::test_home().is_none() || std::env::var_os("MUSIC_PLAYER_TEST_AUTOSYNC").is_some())
        {
            app.trigger_cloud_sync_impl(&ctx, SyncMode::TwoWay, true);
        }

        app
    }

    // ─── Indices & filtering ────────────────────────────────────────────────────

    pub fn rebuild_track_indices(&mut self) {
        self.track_index.clear();
        self.local_by_yt_id.clear();
        for (i, t) in self.tracks.iter().enumerate() {
            self.track_index.insert(norm_path(&t.path), i);
            if !t.is_online() {
                if let Some(id) = t.yt_id() {
                    self.local_by_yt_id.entry(id).or_insert(i);
                }
            }
        }
    }

    pub fn track_by_path(&self, path: &str) -> Option<&LibTrack> {
        if let Some(&idx) = self.track_index.get(&norm_path(path)) {
            return self.tracks.get(idx);
        }
        if path.starts_with("yt:") && self.settings.prefer_local {
            if let Some(id) = yt_id_for_path(path) {
                if let Some(&idx) = self.local_by_yt_id.get(&id) {
                    return self.tracks.get(idx);
                }
            }
        }
        self.online_meta.get(path)
    }

    pub fn cover_source_for_track(&self, t: &LibTrack) -> Option<String> {
        if !t.is_online() {
            return Some(t.path.clone());
        }
        if let Some(th) = &t.thumbnail {
            if !th.is_empty() { return Some(th.clone()); }
        }
        if let Some(id) = t.yt_id() {
            if let Some(&li) = self.local_by_yt_id.get(&id) {
                return Some(self.tracks[li].path.clone());
            }
            return Some(format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"));
        }
        None
    }

    pub fn playlist_cover_source(&self, pl_idx: usize) -> Option<String> {
        let pl = self.playlists.get(pl_idx)?;
        if pl.cover_mode == "custom" {
            if let Some(img) = &pl.image {
                if !img.is_empty() { return Some(img.clone()); }
            }
        }
        if let Some(img) = &pl.image {
            if !img.is_empty() && pl.cover_mode != "last" {
                return Some(img.clone());
            }
        }
        let iter: Box<dyn Iterator<Item = &String>> = if pl.cover_mode == "last" {
            Box::new(pl.paths.iter().rev())
        } else {
            Box::new(pl.paths.iter())
        };
        for p in iter.take(6) {
            if let Some(t) = self.track_by_path(p) {
                if let Some(src) = self.cover_source_for_track(t) {
                    return Some(src);
                }
            }
        }
        None
    }

    pub fn playlist_online_count(&self, pl_id: &str) -> usize {
        let Some(pl) = self.playlists.iter().find(|p| p.id == pl_id) else { return 0 };
        pl.paths
            .iter()
            .filter(|p| {
                p.starts_with("yt:")
                    && yt_id_for_path(p)
                        .map(|id| !self.local_by_yt_id.contains_key(&id))
                        .unwrap_or(true)
            })
            .count()
    }

    pub fn rebuild_visible_tracks(&mut self) {
        let q = self.search_query.trim().to_lowercase();
        let show_blocked = self.settings.show_blocked;
        let mut out = Vec::new();

        match &self.view {
            MainView::Library => {
                for (i, t) in self.tracks.iter().enumerate() {
                    if !show_blocked && self.blocked.contains(&t.block_key()) { continue; }
                    if matches_query(t, &q) { out.push(i); }
                }
            }
            MainView::Source(folder) => {
                for (i, t) in self.tracks.iter().enumerate() {
                    if !show_blocked && self.blocked.contains(&t.block_key()) { continue; }
                    let ok = if folder == "yt:" { t.is_online() } else { in_folder(&t.path, folder) };
                    if ok && matches_query(t, &q) { out.push(i); }
                }
            }
            MainView::Playlist(pl_id) => {
                if let Some(pl) = self.playlists.iter().find(|p| p.id == *pl_id) {
                    for p in &pl.paths {
                        let idx_opt = self.track_index.get(&norm_path(p)).copied().or_else(|| {
                            yt_id_for_path(p).and_then(|id| self.local_by_yt_id.get(&id).copied())
                        });
                        if let Some(i) = idx_opt {
                            let t = &self.tracks[i];
                            if !show_blocked && self.blocked.contains(&t.block_key()) { continue; }
                            if matches_query(t, &q) { out.push(i); }
                        }
                    }
                }
            }
            _ => {}
        }

        if self.settings.sort_mode != "default" {
            sort_track_indices(&mut out, &self.tracks, &self.settings.sort_mode);
        }
        self.visible_tracks = out;
    }

    fn rebuild_quick_picks(&mut self) {
        let mut scored: Vec<(usize, u64)> = self
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, t)| !self.blocked.contains(&t.block_key()))
            .filter_map(|(i, t)| self.plays.get(&t.path).map(|s| (i, s.n * 1000 + (s.secs as u64))))
            .collect();
        scored.sort_by(|a, b| b.1.cmp(&a.1));
        self.reco_tracks = scored.into_iter().take(10).map(|(i, _)| i).collect();
        if self.reco_tracks.len() < 6 {
            for i in 0..self.tracks.len().min(10) {
                if !self.reco_tracks.contains(&i) {
                    self.reco_tracks.push(i);
                }
            }
        }
    }

    pub fn refresh_stats_cache(&mut self) {
        self.stats_cache = compute_stats_full(
            &self.tracks,
            &self.plays,
            &self.playlists,
            &self.history,
            &self.daily_stats,
            &self.favorites,
            now_millis(),
        );
    }

    pub fn active_playlist_id(&self) -> Option<&str> {
        match &self.view {
            MainView::Playlist(id) => Some(id.as_str()),
            _ => None,
        }
    }

    pub fn open_favorite_modal(&mut self, track_path: &str) {
        let (title, artist) = self
            .track_by_path(track_path)
            .map(|t| (t.display_title().to_string(), t.display_artist().to_string()))
            .unwrap_or_else(|| {
                (
                    track_path.rsplit(['\\', '/']).next().unwrap_or(track_path).to_string(),
                    String::new(),
                )
            });
        let active_pl = self.active_playlist_id().map(str::to_string);
        let from_active = active_pl.is_some();
        let selected_playlist_id = active_pl.or_else(|| {
            // Prefer the first playlist containing this track, otherwise first playlist overall
            self.playlists
                .iter()
                .find(|pl| pl.paths.iter().any(|p| norm_path(p) == norm_path(track_path)))
                .or_else(|| self.playlists.first())
                .map(|pl| pl.id.clone())
        });
        self.modal = Some(Modal::FavoriteChoice(FavoriteChoiceState {
            track_path: track_path.to_string(),
            track_title: title,
            track_artist: artist,
            selected_playlist_id,
            from_active_playlist: from_active,
        }));
    }

    pub fn set_track_favorite(&mut self, path: &str, global: Option<bool>, playlist: Option<(&str, bool)>) {
        if let Some(g) = global {
            self.favorites.set_global(path, g);
        }
        if let Some((pid, on)) = playlist {
            self.favorites.set_in_playlist(pid, path, on);
        }
        self.save_favorites();
        if matches!(self.view, MainView::Stats) {
            self.refresh_stats_cache();
        }
    }

    // ─── Theme & Dynamic Artwork Palette ────────────────────────────────────────

    fn active_backdrop_source(&self) -> Option<String> {
        if self.settings.artwork_theme {
            if let Some(t) = self.current_track() {
                if let Some(src) = self.cover_source_for_track(t) {
                    return Some(src);
                }
            }
        }
        let bg = self.settings.bg_image.trim();
        if !bg.is_empty() {
            return Some(bg.to_string());
        }
        None
    }

    pub fn recompute_dynamic_palette(&mut self) {
        if self.settings.artwork_theme {
            if let Some((k, rgba)) = self.textures.last_sample() {
                self.last_palette_key = k.clone();
                self.dynamic_palette = theme::palette_from_pixels(
                    rgba,
                    true,
                    &self.settings.bg_text_mode,
                    self.settings.bg_dim,
                );
            }
        } else {
            self.dynamic_palette = None;
        }
        self.start_palette_transition();
    }

    fn start_palette_transition(&mut self) {
        let has_bd = self.active_backdrop_source().is_some();
        let target = Palette::from_settings(
            &self.settings,
            if self.settings.artwork_theme { self.dynamic_palette } else { None },
            has_bd,
        );
        if target == self.palette_to {
            return;
        }
        if self.settings.animations && self.settings.artwork_transition_ms > 0 {
            self.palette_from = self.palette_current;
            self.palette_to = target;
            self.palette_anim_start = Some(Instant::now());
        } else {
            self.palette_from = target;
            self.palette_to = target;
            self.palette_current = target;
            self.palette_anim_start = None;
        }
    }

    fn tick_palette(&mut self, ctx: &egui::Context) -> Palette {
        if let Some(start) = self.palette_anim_start {
            let dur = self.settings.artwork_transition_ms.max(1) as f32 / 1000.0;
            let t = (start.elapsed().as_secs_f32() / dur).clamp(0.0, 1.0);
            let eased = 1.0 - (1.0 - t) * (1.0 - t);
            self.palette_current = Palette::lerp(&self.palette_from, &self.palette_to, eased);
            if t >= 1.0 {
                self.palette_anim_start = None;
                self.palette_current = self.palette_to;
            } else {
                ctx.request_repaint_after(Duration::from_millis(33));
            }
        }
        if self.last_applied_visuals.as_ref() != Some(&self.palette_current) {
            self.palette_current.apply_visuals(ctx);
            self.last_applied_visuals = Some(self.palette_current);
        }
        self.palette_current
    }

    pub fn apply_settings_effects(&mut self, ctx: &egui::Context) {
        ctx.set_zoom_factor(self.settings.ui_scale as f32 / 100.0);
        if self.last_applied_font != self.settings.font_family {
            theme::apply_font_preset(ctx, &self.settings.font_family);
            self.last_applied_font = self.settings.font_family.clone();
        }
        self.start_palette_transition();
    }

    pub fn has_configured_sync_backend(&self) -> bool {
        (self.settings.sync_gdrive_enabled && self.gdrive_connected)
            || (self.settings.sync_github_enabled && self.sync_has_token)
            || (self.settings.sync_cloud_enabled && !self.settings.sync_cloud_dir.trim().is_empty())
    }

    pub fn is_sync_dirty(&self) -> bool {
        self.sync_dirty_ms.load(Ordering::Relaxed) != 0
    }

    pub fn mark_sync_dirty(&self) {
        let now = now_millis().max(1);
        let _ = self.sync_dirty_ms.compare_exchange(0, now, Ordering::Relaxed, Ordering::Relaxed);
    }

    // ─── Persistence helpers ────────────────────────────────────────────────────

    pub fn save_key(&self, key: &str, data: impl Into<String>) {
        if !self.sync_suppress_dirty.load(Ordering::Relaxed)
            && matches!(
                key,
                "settings"
                    | "playlists"
                    | "favorites"
                    | "follows"
                    | "plays"
                    | "daily_stats"
                    | "history"
                    | "blocked"
                    | "online"
            )
        {
            self.mark_sync_dirty();
        }
        let k = key.to_string();
        let d = data.into();
        crate::runtime::fire(async move {
            if let Err(e) = crate::store::store_save(AppHandle, k.clone(), d).await {
                let _ = crate::diagnostics::record("error", "store", &format!("save-{k}"), &e);
            }
        });
    }

    pub fn save_settings_debounced(&mut self) {
        self.settings.settings_updated_at = now_millis();
        self.last_settings_dirty = Some(Instant::now());
    }

    fn save_settings_now(&mut self) {
        self.last_settings_dirty = None;
        if self.settings.settings_updated_at == 0 {
            self.settings.settings_updated_at = now_millis();
        }
        if let Ok(json) = serde_json::to_string(&self.settings) {
            self.save_key("settings", json);
        }
    }

    pub fn save_favorites(&self) {
        if self.load_failed_keys.contains("favorites") && self.favorites.total_unique_count() == 0 {
            return;
        }
        if let Ok(json) = serde_json::to_string(&self.favorites) {
            self.save_key("favorites", json);
        }
    }

    pub fn save_plays(&self) {
        if self.load_failed_keys.contains("plays") && self.plays.is_empty() {
            return;
        }
        if let Ok(json) = serde_json::to_string(&self.plays) {
            self.save_key("plays", json);
        }
    }

    pub fn save_daily_stats(&self) {
        if self.load_failed_keys.contains("daily_stats") && self.daily_stats.is_empty() {
            return;
        }
        if let Ok(json) = serde_json::to_string(&self.daily_stats) {
            self.save_key("daily_stats", json);
        }
    }

    pub fn save_history(&self) {
        if self.load_failed_keys.contains("history") && self.history.is_empty() {
            return;
        }
        if let Ok(json) = serde_json::to_string(&self.history) {
            self.save_key("history", json);
        }
    }

    pub fn save_sync_meta(&self) {
        if self.load_failed_keys.contains("sync_meta")
            && self.sync_meta.device_daily.is_empty()
            && self.sync_meta.last_sync_at == 0
        {
            return;
        }
        if let Ok(json) = serde_json::to_string(&self.sync_meta) {
            self.save_key("sync_meta", json);
        }
    }

    pub fn save_library(&self) {
        if self.load_failed_keys.contains("library") && self.tracks.is_empty() {
            return;
        }
        let cache = LibraryCache { folders: self.folders.clone(), tracks: self.tracks.clone() };
        if let Ok(json) = serde_json::to_string(&cache) {
            self.save_key("library", json);
        }
    }

    pub fn save_playlists(&self) {
        if self.load_failed_keys.contains("playlists") && self.playlists.is_empty() {
            return;
        }
        if let Ok(json) = serde_json::to_string(&self.playlists) {
            self.save_key("playlists", json);
        }
    }

    fn save_playback_state(&mut self) {
        self.last_playback_save = Instant::now();
        let idx = self.order.get(self.order_pos).copied().unwrap_or(0);
        let pb = PlaybackSaved {
            index: idx,
            position: self.display_position_secs().floor(),
            shuffle: self.shuffle,
        };
        if let Ok(j) = serde_json::to_string(&pb) {
            self.save_key("playback", j);
        }
        if let Ok(qj) = serde_json::to_string(&self.queue) {
            self.save_key("playbackq", qj);
        }
    }

    pub fn toast(&mut self, msg: impl Into<String>, error: bool) {
        let text = msg.into();
        if error {
            let _ = crate::diagnostics::record("warn", "ui", "toast-error", &text);
        }
        self.toasts.push(ToastMsg {
            text,
            error,
            expires_at: Instant::now() + Duration::from_secs(if error { 5 } else { 3 }),
        });
        if self.toasts.len() > 3 {
            self.toasts.remove(0);
        }
    }

    // ─── Playback engine ────────────────────────────────────────────────────────

    pub fn current_track_path(&self) -> Option<&str> {
        let qi = *self.order.get(self.order_pos)?;
        self.queue.get(qi).map(|s| s.as_str())
    }

    pub fn current_track(&self) -> Option<&LibTrack> {
        let p = self.current_track_path()?;
        self.track_by_path(p)
    }

    pub fn current_duration_secs(&self) -> f64 {
        self.current_track().map(|t| t.duration_secs as f64).unwrap_or(0.0)
    }

    pub fn display_position_secs(&self) -> f64 {
        self.pos_tracker.display_secs(
            self.playing,
            self.last_audio_poll.elapsed().as_secs_f64(),
            self.current_duration_secs(),
        )
    }

    pub fn upcoming_queue_entries(&self, max_items: usize) -> Vec<(usize, String)> {
        if self.order.is_empty() || self.order_pos + 1 >= self.order.len() {
            return Vec::new();
        }
        let end = (self.order_pos + 1 + max_items).min(self.order.len());
        (self.order_pos + 1..end)
            .filter_map(|op| {
                let qi = *self.order.get(op)?;
                let p = self.queue.get(qi)?.clone();
                Some((op, p))
            })
            .collect()
    }

    pub fn play_visible_at(&mut self, ctx: &egui::Context, vis_idx: usize) {
        if self.visible_tracks.is_empty() { return; }
        let vis_idx = vis_idx.min(self.visible_tracks.len() - 1);
        let picked_path = self.tracks[self.visible_tracks[vis_idx]].path.clone();

        // Scope shuffle to entire playlist/library unless `shuffle_search_only` is enabled
        if !self.search_query.trim().is_empty() && !self.settings.shuffle_search_only {
            let scope = self.unfiltered_view_paths();
            if let Some(pos) = scope.iter().position(|p| norm_path(p) == norm_path(&picked_path)) {
                self.set_queue_and_play(ctx, scope, pos);
                return;
            }
        }
        let paths: Vec<String> = self.visible_tracks.iter().map(|&i| self.tracks[i].path.clone()).collect();
        self.set_queue_and_play(ctx, paths, vis_idx);
    }

    pub fn play_visible_shuffled(&mut self, ctx: &egui::Context) {
        if self.visible_tracks.is_empty() { return; }
        self.shuffle = true;
        self.settings.shuffle_default = true;
        let paths: Vec<String> = self.visible_tracks.iter().map(|&i| self.tracks[i].path.clone()).collect();
        self.queue = paths;
        self.order = build_shuffled_order(self.queue.len(), None);
        self.order_pos = 0;
        self.start_current(ctx, 0.0);
        self.save_settings_debounced();
    }

    pub fn play_playlist(&mut self, ctx: &egui::Context, pl_id: &str, shuffled: bool) {
        let Some(pl) = self.playlists.iter().find(|p| p.id == pl_id) else { return };
        if pl.paths.is_empty() {
            self.toast("Playlist is empty", false);
            return;
        }
        self.shuffle = shuffled;
        let paths = pl.paths.clone();
        self.queue = paths;
        self.order = if shuffled {
            build_shuffled_order(self.queue.len(), None)
        } else {
            (0..self.queue.len()).collect()
        };
        self.order_pos = 0;
        self.start_current(ctx, 0.0);
    }

    pub fn play_by_path(&mut self, ctx: &egui::Context, path: &str) {
        if let Some(pos) = self.queue.iter().position(|p| norm_path(p) == norm_path(path)) {
            if let Some(op) = self.order.iter().position(|&qi| qi == pos) {
                self.order_pos = op;
                self.start_current(ctx, 0.0);
                return;
            }
        }
        let mut all: Vec<String> = self.tracks.iter().map(|t| t.path.clone()).collect();
        let idx = if let Some(i) = all.iter().position(|p| norm_path(p) == norm_path(path)) {
            i
        } else {
            all.insert(0, path.to_string());
            0
        };
        self.set_queue_and_play(ctx, all, idx);
    }

    pub fn play_online_track(&mut self, ctx: &egui::Context, t: OnlineTrack) {
        let key = format!("yt:{}", t.id);
        let lt = LibTrack::from_online(&t);
        self.online_meta.insert(key.clone(), lt);
        self.save_online_meta();
        self.queue = vec![key];
        self.order = vec![0];
        self.order_pos = 0;
        self.start_current(ctx, 0.0);
    }

    pub fn play_order_pos(&mut self, ctx: &egui::Context, op: usize) {
        if op < self.order.len() {
            self.order_pos = op;
            self.start_current(ctx, 0.0);
        }
    }

    pub fn enqueue_play_next(&mut self, path: String) {
        if self.queue.is_empty() {
            self.queue.push(path);
            self.order = vec![0];
            self.order_pos = 0;
        } else {
            let qi = self.queue.len();
            self.queue.push(path);
            let insert_at = (self.order_pos + 1).min(self.order.len());
            self.order.insert(insert_at, qi);
            self.preloaded_next_path = None;
        }
        self.toast("Added to play next", false);
    }

    fn set_queue_and_play(&mut self, ctx: &egui::Context, paths: Vec<String>, start_idx: usize) {
        self.queue = paths;
        let len = self.queue.len();
        if self.shuffle {
            self.order = build_shuffled_order(len, Some(start_idx));
            self.order_pos = 0;
        } else {
            self.order = (0..len).collect();
            self.order_pos = start_idx.min(len.saturating_sub(1));
        }
        self.start_current(ctx, 0.0);
    }

    fn unfiltered_view_paths(&self) -> Vec<String> {
        match &self.view {
            MainView::Playlist(id) => self
                .playlists
                .iter()
                .find(|p| p.id == *id)
                .map(|p| p.paths.clone())
                .unwrap_or_default(),
            MainView::Source(folder) => self
                .tracks
                .iter()
                .filter(|t| if folder == "yt:" { t.is_online() } else { in_folder(&t.path, folder) })
                .map(|t| t.path.clone())
                .collect(),
            _ => self.tracks.iter().map(|t| t.path.clone()).collect(),
        }
    }

    fn start_current(&mut self, ctx: &egui::Context, seek_secs: f64) {
        let Some(raw_path) = self.current_track_path().map(str::to_string) else { return };
        // Prefer local downloaded file for `yt:` tracks if available
        let resolved_path = if raw_path.starts_with("yt:") && self.settings.prefer_local {
            yt_id_for_path(&raw_path)
                .and_then(|id| self.local_by_yt_id.get(&id).copied())
                .map(|i| self.tracks[i].path.clone())
                .unwrap_or(raw_path.clone())
        } else {
            raw_path.clone()
        };

        let gain = if self.settings.normalize_default {
            self.track_by_path(&resolved_path).map(|t| t.gain).unwrap_or(1.0)
        } else {
            1.0
        };

        self.flush_play_stat_time();
        self.preloaded_next_path = None;
        self.stat_logged_for_epoch = false;
        self.stat_accum_secs = 0.0;
        self.stat_last_tick = Some(Instant::now());
        self.toast_notified_for_epoch = false;
        self.pos_tracker.reset_for_track(seek_secs);
        self.last_audio_poll = Instant::now();
        self.seek_preview = None;
        self.last_scrolled_lyric = None;

        if resolved_path.starts_with("yt:") {
            let Some(yt_id) = yt_id_for_path(&resolved_path) else {
                self.pos_tracker.buffering = false;
                self.toast("Invalid YouTube track ID", true);
                return;
            };
            self.playing = false;
            self.loading_stream = true;
            let token = self.audio.begin_stream_request();
            let path_clone = resolved_path.clone();
            self.stream_task = Some(Task::spawn(ctx, async move {
                let app = AppHandle;
                let yts = app.state::<YtState>();
                let cfg = app.state::<YtCfg>();
                let res = resolve_native_stream(yts.inner(), cfg.inner(), &yt_id).await;
                StreamResolution { token, path: path_clone, gain, result: res }
            }));
        } else {
            self.loading_stream = false;
            self.stream_task = None;
            if !std::path::Path::new(&resolved_path).is_file() {
                self.toast(format!("File not found: {}", resolved_path.rsplit(['\\', '/']).next().unwrap_or(&resolved_path)), true);
                self.playing = false;
                self.pos_tracker.buffering = false;
                self.last_play_was_auto = false;
                return;
            }
            // Note: do NOT call audio.seek() before the audio worker installs the new sink!
            // `pos_tracker.pending_seek` dispatches the seek safely the instant `st.epoch == current_epoch`.
            self.consecutive_stream_errors = 0;
            self.last_play_was_auto = false;
            self.current_epoch = self.audio.play(resolved_path.clone(), gain);
            self.playing = true;
            self.push_history_entry(&resolved_path);
            self.sync_media_controls(true);
            self.sync_discord_rpc();
            self.maybe_preload_next();
            self.save_playback_state();
        }

        if self.lyrics_open || self.settings.auto_lyrics {
            self.fetch_current_lyrics(ctx, false);
        }
        ctx.request_repaint();
    }

    fn maybe_preload_next(&mut self) {
        if !self.settings.preload_next || self.settings.repeat_mode() == RepeatMode::One {
            return;
        }
        let next_pos = if self.order_pos + 1 < self.order.len() {
            Some(self.order_pos + 1)
        } else if self.settings.repeat_mode() == RepeatMode::All && !self.order.is_empty() {
            Some(0)
        } else {
            None
        };
        let Some(np) = next_pos else { return };
        let Some(&qi) = self.order.get(np) else { return };
        let Some(path) = self.queue.get(qi).cloned() else { return };
        if path.starts_with("yt:") || !std::path::Path::new(&path).is_file() {
            return;
        }
        if self.preloaded_next_path.as_deref() == Some(path.as_str()) {
            return;
        }
        let gain = if self.settings.normalize_default {
            self.track_by_path(&path).map(|t| t.gain).unwrap_or(1.0)
        } else {
            1.0
        };
        self.audio.preload(path.clone(), gain);
        self.preloaded_next_path = Some(path);
    }

    pub fn toggle_play_pause(&mut self, ctx: &egui::Context) {
        if self.playing {
            let st = self.audio.status();
            let engine_pos = (st.epoch == self.current_epoch && !st.finished).then_some(st.position);
            self.pos_tracker.on_pause(engine_pos);
            self.last_audio_poll = Instant::now();
            self.playing = false;
            self.audio.pause();
            self.flush_play_stat_time();
            self.sync_media_playback();
            self.sync_discord_rpc();
            self.save_playback_state();
        } else if self.current_epoch > 0 {
            self.audio.resume();
            self.playing = true;
            self.last_audio_poll = Instant::now();
            self.stat_last_tick = Some(Instant::now());
            self.sync_media_playback();
            self.sync_discord_rpc();
        } else if self.current_track_path().is_some() {
            let resume_at = self.pos_tracker.displayed_base;
            self.start_current(ctx, resume_at);
        } else if !self.visible_tracks.is_empty() {
            self.play_visible_at(ctx, 0);
        }
    }

    pub fn play_next(&mut self, ctx: &egui::Context, manual: bool) {
        if self.order.is_empty() { return; }
        self.last_play_was_auto = !manual;
        if manual {
            self.consecutive_stream_errors = 0;
        }
        let repeat = self.settings.repeat_mode();
        if !manual && repeat == RepeatMode::One {
            self.start_current(ctx, 0.0);
            return;
        }
        if self.order_pos + 1 < self.order.len() {
            self.order_pos += 1;
            self.start_current(ctx, 0.0);
        } else if repeat == RepeatMode::All {
            self.order_pos = 0;
            self.start_current(ctx, 0.0);
        } else if self.settings.continue_with_library && !self.tracks.is_empty() {
            let all: Vec<String> = self.tracks.iter().map(|t| t.path.clone()).collect();
            let ord = build_shuffled_order(all.len(), None);
            self.queue = all;
            self.order = ord;
            self.order_pos = 0;
            self.start_current(ctx, 0.0);
        } else {
            self.playing = false;
            self.pos_tracker.reset_for_track(0.0);
            self.pos_tracker.buffering = false;
            self.sync_media_playback();
            self.sync_discord_rpc();
        }
    }

    pub fn play_prev(&mut self, ctx: &egui::Context) {
        if self.order.is_empty() { return; }
        self.last_play_was_auto = false;
        self.consecutive_stream_errors = 0;
        if self.display_position_secs() > 3.5 {
            self.seek_to(0.0);
            return;
        }
        if self.order_pos > 0 {
            self.order_pos -= 1;
            self.start_current(ctx, 0.0);
        } else if self.settings.repeat_mode() == RepeatMode::All {
            self.order_pos = self.order.len() - 1;
            self.start_current(ctx, 0.0);
        } else {
            self.seek_to(0.0);
        }
    }

    pub fn seek_to(&mut self, secs: f64) {
        let dur = self.current_duration_secs();
        let target = if dur > 0.0 { secs.clamp(0.0, dur) } else { secs.max(0.0) };
        let dispatched = self.current_epoch > 0 && self.audio.seek_for_epoch(self.current_epoch, target);
        self.pos_tracker.request_seek(target, dispatched);
        self.last_audio_poll = Instant::now();
        self.last_scrolled_lyric = None;
        self.sync_media_playback();
    }

    pub fn set_volume(&mut self, pct: f32, sync_text: bool) {
        let v = pct.clamp(0.0, 100.0);
        self.volume = v;
        if v > 0.1 {
            self.last_nonzero_volume = v;
        }
        self.settings.default_volume = v.round() as u8;
        self.audio.set_volume((v / 100.0).powf(1.6));
        if sync_text {
            self.volume_pct_text = format!("{}", v.round() as u8);
        }
    }

    pub fn toggle_mute(&mut self) {
        if self.volume > 0.1 {
            self.last_nonzero_volume = self.volume;
            self.set_volume(0.0, true);
        } else {
            let restore = self.last_nonzero_volume.max(20.0);
            self.set_volume(restore, true);
        }
        self.save_settings_debounced();
    }

    pub fn toggle_shuffle(&mut self) {
        self.shuffle = !self.shuffle;
        self.settings.shuffle_default = self.shuffle;
        if !self.queue.is_empty() {
            let cur_qi = self.order.get(self.order_pos).copied();
            if self.shuffle {
                self.order = build_shuffled_order(self.queue.len(), cur_qi);
                self.order_pos = 0;
            } else {
                self.order = (0..self.queue.len()).collect();
                self.order_pos = cur_qi.unwrap_or(0).min(self.queue.len() - 1);
            }
            self.preloaded_next_path = None;
            if self.playing {
                self.maybe_preload_next();
            }
        }
        self.save_settings_debounced();
        self.toast(if self.shuffle { "Shuffle: on" } else { "Shuffle: off" }, false);
    }

    fn poll_audio(&mut self, ctx: &egui::Context) {
        if let Some(err) = self.audio.take_error() {
            let msg = if crate::youtube::is_permanent_unavailable(&err) {
                crate::youtube::friendly_yt_error(&err)
            } else {
                format!("Audio: {err}")
            };
            self.toast(msg, true);
            self.playing = false;
            self.pos_tracker.buffering = false;
            self.last_play_was_auto = false;
        }
        if !self.playing {
            return;
        }

        let dt = self.last_audio_poll.elapsed().as_secs_f64();
        let st = self.audio.status();
        self.last_audio_poll = Instant::now();
        let epoch_ok = st.epoch == self.current_epoch;
        let prev_pos = self.pos_tracker.displayed_base;
        let dur = self.current_duration_secs();

        if let Some(seek_target) = self.pos_tracker.reconcile(
            epoch_ok,
            st.position,
            st.paused,
            st.finished,
            st.queued,
            dt,
        ) {
            let _ = self.audio.seek_for_epoch(self.current_epoch, seek_target);
        }

        // Accumulate listening time only while audio is actually advancing (never while buffering).
        if let Some(prev) = self.stat_last_tick {
            let tick_dt = prev.elapsed().as_secs_f64().min(5.0);
            if epoch_ok && !self.pos_tracker.buffering && !st.paused && !st.finished {
                self.stat_accum_secs += tick_dt;
            }
            self.stat_last_tick = Some(Instant::now());
        }
        let threshold = if dur > 0.0 { (dur * 0.30).min(10.0).max(2.0) } else { 10.0 };
        if !self.stat_logged_for_epoch && self.stat_accum_secs >= threshold {
            self.stat_logged_for_epoch = true;
            self.record_play_count();
        }
        // Desktop track-change notification after 5s of uninterrupted playback
        if !self.toast_notified_for_epoch
            && self.settings.notify_on_change
            && self.stat_accum_secs >= 5.0
            && tauri::test_home().is_none()
        {
            self.toast_notified_for_epoch = true;
            if let Some(t) = self.current_track() {
                let title = t.display_title().to_string();
                let artist = t.display_artist().to_string();
                std::thread::spawn(move || {
                    #[cfg(target_os = "windows")]
                    {
                        let _ = tauri_winrt_notification::Toast::new(tauri::IDENTIFIER)
                            .title(&title)
                            .text1(&artist)
                            .sound(None)
                            .show();
                    }
                    #[cfg(target_os = "linux")]
                    {
                        let _ = std::process::Command::new("notify-send")
                            .args(["-a", "Music Player", "-i", "music-player", "--", &title, &artist])
                            .status();
                    }
                });
            }
        }

        if !epoch_ok {
            return;
        }
        // Gapless advance detection:
        // triggers when preloaded track dropped `queued` from >=2 -> 1 (or wrapped from near-end to 0).
        let wrapped = dur > 4.0 && prev_pos >= dur - 3.0 && st.position < 2.5 && self.pos_tracker.pending_seek.is_none();
        let queue_dropped = self.pos_tracker.seen_queued_two && st.queued == 1;
        if self.preloaded_next_path.is_some() && (queue_dropped || wrapped) {
            self.flush_play_stat_time();
            self.preloaded_next_path = None;
            if self.order_pos + 1 < self.order.len() {
                self.order_pos += 1;
            } else if self.settings.repeat_mode() == RepeatMode::All {
                self.order_pos = 0;
            }
            self.pos_tracker.on_gapless_advance(st.position, dur);
            self.stat_logged_for_epoch = false;
            self.stat_accum_secs = 0.0;
            self.stat_last_tick = Some(Instant::now());
            self.toast_notified_for_epoch = false;
            if let Some(p) = self.current_track_path().map(str::to_string) {
                self.push_history_entry(&p);
            }
            self.sync_media_controls(true);
            self.sync_discord_rpc();
            self.maybe_preload_next();
            self.save_playback_state();
            if self.lyrics_open || self.settings.auto_lyrics {
                self.fetch_current_lyrics(ctx, false);
            }
            return;
        }
        if st.finished {
            self.flush_play_stat_time();
            self.play_next(ctx, false);
            return;
        }
        if self.last_playback_save.elapsed() >= Duration::from_secs(15) {
            self.save_playback_state();
        }
        // Checkpoint listening minutes periodically during long tracks so an unexpected
        // crash or reboot never loses accumulated stats.
        if self.stat_logged_for_epoch
            && self.stat_accum_secs >= 15.0
            && self.last_stat_flush.elapsed() >= Duration::from_secs(30)
        {
            self.flush_play_stat_time_inner(true);
        }
    }

    fn record_play_count(&mut self) {
        let Some(t) = self.current_track().cloned() else { return };
        let now = now_millis();
        let add_secs = self.stat_accum_secs;
        let entry = self.plays.entry(t.path.clone()).or_insert_with(|| PlayStat {
            n: 0,
            secs: 0.0,
            first: now,
            last: now,
            title: t.display_title().to_string(),
            artist: t.display_artist().to_string(),
            album: t.album.clone(),
            extra: HashMap::new(),
        });
        entry.n += 1;
        entry.last = now;
        if entry.first == 0 { entry.first = now; }
        entry.secs += add_secs;
        self.stat_accum_secs = 0.0;
        self.last_stat_flush = Instant::now();
        let d_entry = self.daily_stats.entry(day_key_from_millis(now)).or_default();
        d_entry.plays += 1;
        d_entry.secs += add_secs;
        self.sync_meta.absorb_local_daily(&self.daily_stats);
        self.save_plays();
        self.save_daily_stats();
        self.save_sync_meta();
        if matches!(self.view, MainView::Stats) {
            self.refresh_stats_cache();
        }
    }

    fn flush_play_stat_time(&mut self) {
        self.flush_play_stat_time_inner(false);
    }

    fn flush_play_stat_time_inner(&mut self, keep_tick: bool) {
        if let Some(prev) = self.stat_last_tick.take() {
            if self.playing && !self.pos_tracker.buffering {
                self.stat_accum_secs += prev.elapsed().as_secs_f64().min(5.0);
            }
        }
        if keep_tick {
            self.stat_last_tick = Some(Instant::now());
        }
        if self.stat_logged_for_epoch && self.stat_accum_secs >= 1.0 {
            let now = now_millis();
            let add_secs = self.stat_accum_secs;
            if let Some(path) = self.current_track_path().map(str::to_string) {
                if let Some(entry) = self.plays.get_mut(&path) {
                    entry.secs += add_secs;
                    entry.last = now;
                    self.save_plays();
                }
            }
            let d_entry = self.daily_stats.entry(day_key_from_millis(now)).or_default();
            d_entry.secs += add_secs;
            self.sync_meta.absorb_local_daily(&self.daily_stats);
            self.save_daily_stats();
            self.save_sync_meta();
            self.stat_accum_secs = 0.0;
            self.last_stat_flush = Instant::now();
            if matches!(self.view, MainView::Stats) {
                self.refresh_stats_cache();
            }
        }
    }

    fn push_history_entry(&mut self, path: &str) {
        if self.settings.history_limit == 0 { return; }
        let Some(t) = self.track_by_path(path).cloned() else { return };
        self.history.retain(|h| norm_path(&h.path) != norm_path(&t.path));
        self.history.insert(0, HistoryEntry {
            path: t.path,
            title: t.title,
            artist: t.artist,
            album: t.album,
            thumbnail: t.thumbnail,
            duration_secs: t.duration_secs,
            at: now_millis(),
            extra: HashMap::new(),
        });
        self.history.truncate(self.settings.history_limit);
        self.save_history();
    }

    fn sync_media_controls(&self, playing: bool) {
        let Some(t) = self.current_track().cloned() else { return };
        let pos = self.display_position_secs();
        let art = t.thumbnail.clone().unwrap_or_default();
        let local_path = if t.is_online() { None } else { Some(t.path.clone()) };
        crate::runtime::fire(async move {
            let app = AppHandle;
            let _ = crate::mpris::media_update(
                app,
                t.display_title().to_string(),
                t.display_artist().to_string(),
                t.album,
                art,
                t.duration_secs as f64,
                local_path,
            ).await;
            let _ = crate::mpris::media_playback(app, app.state::<crate::mpris::MediaState>(), playing, pos);
        });
    }

    fn sync_media_playback(&self) {
        let app = AppHandle;
        let _ = crate::mpris::media_playback(
            app,
            app.state::<crate::mpris::MediaState>(),
            self.playing,
            self.display_position_secs(),
        );
    }

    pub fn sync_discord_rpc(&self) {
        if !self.settings.rpc_enabled || self.settings.rpc_client_id.trim().is_empty() {
            crate::runtime::fire(async {
                let _ = crate::rpc::rpc_clear(AppHandle).await;
            });
            return;
        }
        let Some(t) = self.current_track().cloned() else { return };
        let cid = self.settings.rpc_client_id.clone();
        let target = Some(self.settings.rpc_target.clone());
        let playing = self.playing;
        let pos = Some(self.display_position_secs());
        let dur = if t.duration_secs > 0 { Some(t.duration_secs as f64) } else { None };
        crate::runtime::fire(async move {
            let _ = crate::rpc::rpc_update(
                AppHandle,
                cid,
                t.display_title().to_string(),
                t.display_artist().to_string(),
                playing,
                t.thumbnail,
                dur,
                pos,
                target,
            ).await;
        });
    }

    // ─── Library & Sources actions ──────────────────────────────────────────────

    pub fn pick_and_add_source_folder(&mut self, ctx: &egui::Context) {
        if let Some(dir) = rfd::FileDialog::new().set_title("Select music folder").pick_folder() {
            self.add_source_folder(ctx, dir.to_string_lossy().to_string());
        }
    }

    pub fn open_manual_source_modal(&mut self) {
        self.modal = Some(Modal::Prompt {
            title: "Add folder path".into(),
            hint: r"D:\music".into(),
            value: String::new(),
            confirm_label: "Add".into(),
            action: PromptAction::ManualSourceFolder,
            first_focus: true,
        });
    }

    pub fn add_source_folder(&mut self, ctx: &egui::Context, raw: String) {
        let canon = crate::library::canon(&raw);
        if !std::path::Path::new(&canon).is_dir() {
            self.toast(format!("Folder does not exist: {raw}"), true);
            return;
        }
        if !self.folders.iter().any(|f| norm_path(f) == norm_path(&canon)) {
            self.folders.push(canon.clone());
            crate::library::register_root(&canon);
        }
        self.scanning = true;
        self.toast(format!("Scanning {}…", crate::models::folder_display_name(&canon)), false);
        let folders = vec![canon];
        self.scan_task = Some(Task::blocking(ctx, move || {
            let tracks = crate::library::scan_library(&folders);
            (folders, Ok(tracks), false)
        }));
    }

    pub fn rescan_all_sources(&mut self, ctx: &egui::Context) {
        if self.folders.is_empty() {
            self.toast("No source folders configured", false);
            return;
        }
        if self.scanning { return; }
        self.scanning = true;
        let folders = self.folders.clone();
        self.toast("Rescanning source folders…", false);
        self.scan_task = Some(Task::blocking(ctx, move || {
            for f in &folders {
                if !std::path::Path::new(f).is_dir() {
                    let msg = format!("Source unavailable: {f}");
                    return (folders, Err(msg), true);
                }
            }
            let tracks = crate::library::scan_library(&folders);
            (folders, Ok(tracks), true)
        }));
    }

    pub fn ask_remove_source(&mut self, folder: String) {
        self.modal = Some(Modal::Confirm {
            title: "Remove source folder?".into(),
            message: format!("Remove \"{folder}\" from Music Player? Your audio files on disk will NOT be deleted."),
            confirm_label: "Remove".into(),
            danger: true,
            action: ConfirmAction::RemoveSource(folder),
        });
    }

    pub fn remove_source_folder(&mut self, folder: &str) {
        self.folders.retain(|f| norm_path(f) != norm_path(folder));
        self.tracks.retain(|t| !in_folder(&t.path, folder));
        if matches!(&self.view, MainView::Source(s) if norm_path(s) == norm_path(folder)) {
            self.view = MainView::Library;
        }
        self.rebuild_track_indices();
        self.rebuild_visible_tracks();
        self.save_library();
        self.toast("Source folder removed", false);
    }

    pub fn toggle_block_key(&mut self, key: String) {
        if self.blocked.contains(&key) {
            self.blocked.remove(&key);
            self.toast("Track unblocked", false);
        } else {
            self.blocked.insert(key);
            self.toast("Track hidden/blocked", false);
        }
        let vec: Vec<&String> = self.blocked.iter().collect();
        if let Ok(j) = serde_json::to_string(&vec) {
            self.save_key("blocked", j);
        }
        self.rebuild_visible_tracks();
    }

    pub fn ask_delete_file(&mut self, path: String, title: String) {
        self.modal = Some(Modal::Confirm {
            title: "Delete audio file?".into(),
            message: format!("Permanently delete \"{title}\" from disk?\n{path}"),
            confirm_label: "Delete file".into(),
            danger: true,
            action: ConfirmAction::DeleteFile(path),
        });
    }

    pub fn delete_track_file(&mut self, ctx: &egui::Context, path: String) {
        if self.current_track_path().map(|c| norm_path(c) == norm_path(&path)).unwrap_or(false) {
            self.audio.stop();
            self.playing = false;
            self.pos_tracker.buffering = false;
        }
        let p_clone = path.clone();
        self.tracks.retain(|t| norm_path(&t.path) != norm_path(&path));
        for pl in &mut self.playlists {
            pl.paths.retain(|p| norm_path(p) != norm_path(&path));
        }
        self.favorites.remove_track(&path);
        self.rebuild_track_indices();
        self.rebuild_visible_tracks();
        self.save_library();
        self.save_playlists();
        self.save_favorites();
        let rctx = ctx.clone();
        crate::runtime::fire(async move {
            let _ = crate::library::delete_file(p_clone).await;
            rctx.request_repaint();
        });
        self.toast("File deleted", false);
    }

    // ─── Playlists ──────────────────────────────────────────────────────────────

    pub fn open_new_playlist_modal(&mut self) {
        self.modal = Some(Modal::Prompt {
            title: "Create playlist".into(),
            hint: "Playlist name".into(),
            value: String::new(),
            confirm_label: "Create".into(),
            action: PromptAction::NewPlaylist,
            first_focus: true,
        });
    }

    pub fn create_playlist(&mut self, name: String) {
        let pl = Playlist {
            id: uuid::Uuid::new_v4().to_string(),
            name,
            paths: Vec::new(),
            cover_mode: "first".into(),
            ..Default::default()
        };
        let id = pl.id.clone();
        self.playlists.push(pl);
        self.save_playlists();
        self.view = MainView::Playlist(id);
        self.rebuild_visible_tracks();
        self.toast("Playlist created", false);
    }

    pub fn open_rename_playlist_modal(&mut self, id: &str) {
        let cur = self.playlists.iter().find(|p| p.id == id).map(|p| p.name.clone()).unwrap_or_default();
        self.modal = Some(Modal::Prompt {
            title: "Rename playlist".into(),
            hint: "New name".into(),
            value: cur,
            confirm_label: "Rename".into(),
            action: PromptAction::RenamePlaylist(id.to_string()),
            first_focus: true,
        });
    }

    pub fn rename_playlist(&mut self, id: &str, name: String) {
        if let Some(pl) = self.playlists.iter_mut().find(|p| p.id == id) {
            pl.name = name;
            self.save_playlists();
        }
    }

    pub fn ask_delete_playlist(&mut self, id: &str) {
        let name = self.playlists.iter().find(|p| p.id == id).map(|p| p.name.clone()).unwrap_or_default();
        self.modal = Some(Modal::Confirm {
            title: "Delete playlist?".into(),
            message: format!("Delete playlist \"{name}\"? Your audio files will stay intact."),
            confirm_label: "Delete".into(),
            danger: true,
            action: ConfirmAction::DeletePlaylist(id.to_string()),
        });
    }

    pub fn delete_playlist(&mut self, id: &str) {
        self.playlists.retain(|p| p.id != id);
        self.follows.retain(|f| f.playlist_id != id);
        self.favorites.remove_playlist(id);
        if matches!(&self.view, MainView::Playlist(pid) if pid == id) {
            self.view = MainView::Library;
        }
        self.save_playlists();
        self.save_favorites();
        if let Ok(j) = serde_json::to_string(&self.follows) {
            self.save_key("follows", j);
        }
        self.rebuild_visible_tracks();
        self.toast("Playlist deleted", false);
    }

    pub fn build_smart_input_for_track(&self, t: &LibTrack, playlists: Vec<String>) -> crate::smart_dedup::SmartTrackInput {
        let is_online = t.is_online();
        let (file_bytes, ext) = if is_online {
            (0u64, "yt".to_string())
        } else {
            let p = std::path::Path::new(&t.path);
            let sz = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
            let ex = p
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("audio")
                .to_ascii_lowercase();
            (sz, ex)
        };
        let play_count = self.plays.get(&t.path).map(|ps| ps.n).unwrap_or(0).min(u32::MAX as u64) as u32;
        let is_fav = self.favorites.is_global(&t.path);
        crate::smart_dedup::SmartTrackInput {
            path: t.path.clone(),
            title: t.display_title().to_string(),
            artist: t.display_artist().to_string(),
            duration_secs: t.duration_secs,
            is_online,
            file_bytes,
            ext,
            yt_id: t.yt_id(),
            playlists,
            play_count,
            is_favorite: is_fav,
        }
    }

    pub fn open_merge_playlists_modal(&mut self) {
        let selected_ids: Vec<String> = self.playlists.iter().map(|p| p.id.clone()).collect();
        self.modal = Some(Modal::MergePlaylists(MergePlaylistsState {
            name: "All Playlists Mix".to_string(),
            selected_ids,
            smart_dedup: true,
            auto_remove_source_dups: false,
            first_focus: true,
        }));
    }

    pub fn execute_merge_playlists(&mut self, st: MergePlaylistsState) {
        let name = st.name.trim().to_string();
        if name.is_empty() {
            self.toast("Enter a playlist name", true);
            return;
        }
        let selected: HashSet<String> = st.selected_ids.iter().cloned().collect();
        if selected.is_empty() {
            self.toast("Select at least one playlist to combine", true);
            return;
        }

        let mut merged_paths: Vec<String> = Vec::new();
        let mut accepted_inputs: Vec<crate::smart_dedup::SmartTrackInput> = Vec::new();
        let mut seen_exact: HashSet<String> = HashSet::new();
        let mut skipped_dups = 0usize;
        // Track `(playlist_id, norm_path)` to remove from source playlists if `auto_remove_source_dups` is ON
        let mut source_dups_to_remove: Vec<(String, String)> = Vec::new();

        let source_pls: Vec<(String, Vec<String>)> = self
            .playlists
            .iter()
            .filter(|p| selected.contains(&p.id))
            .map(|p| (p.id.clone(), p.paths.clone()))
            .collect();

        for (pl_id, paths) in source_pls {
            for p in paths {
                let np = norm_path(&p);
                if seen_exact.contains(&np) {
                    skipped_dups += 1;
                    continue;
                }
                if st.smart_dedup {
                    if let Some(t) = self.track_by_path(&p).cloned() {
                        let cand = self.build_smart_input_for_track(&t, Vec::new());
                        if crate::smart_dedup::find_playlist_duplicate(&cand, &accepted_inputs).is_some() {
                            skipped_dups += 1;
                            if st.auto_remove_source_dups {
                                source_dups_to_remove.push((pl_id.clone(), np));
                            }
                            continue;
                        }
                        accepted_inputs.push(cand);
                    }
                }
                seen_exact.insert(np);
                merged_paths.push(p);
            }
        }

        let mut removed_from_sources = 0usize;
        if st.auto_remove_source_dups && !source_dups_to_remove.is_empty() {
            for (pl_id, np) in &source_dups_to_remove {
                if let Some(pl) = self.playlists.iter_mut().find(|p| &p.id == pl_id) {
                    let before = pl.paths.len();
                    pl.paths.retain(|x| norm_path(x) != *np);
                    removed_from_sources += before.saturating_sub(pl.paths.len());
                }
            }
        }

        let pl = Playlist {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.clone(),
            paths: merged_paths.clone(),
            cover_mode: "first".into(),
            ..Default::default()
        };
        let new_id = pl.id.clone();
        self.playlists.push(pl);
        self.save_playlists();
        self.view = MainView::Playlist(new_id);
        self.rebuild_visible_tracks();

        let msg = if removed_from_sources > 0 {
            format!(
                "Created \"{name}\" ({} tracks · {skipped_dups} duplicates skipped · {removed_from_sources} cleaned from source playlists)",
                merged_paths.len()
            )
        } else if skipped_dups > 0 {
            format!("Created \"{name}\" ({} tracks · {skipped_dups} duplicates skipped)", merged_paths.len())
        } else {
            format!("Created \"{name}\" ({} tracks)", merged_paths.len())
        };
        self.toast(msg, false);
    }

    pub fn add_track_to_playlist(&mut self, pl_id: &str, path: &str) {
        let Some(pl) = self.playlists.iter().find(|p| p.id == pl_id) else {
            return;
        };
        let target_norm = norm_path(path);
        if pl.paths.iter().any(|x| norm_path(x) == target_norm) {
            self.toast("Already in playlist", false);
            return;
        }
        if self.settings.playlist_dedup_on_add {
            if let Some(cand_track) = self.track_by_path(path).cloned() {
                let cand_input = self.build_smart_input_for_track(&cand_track, Vec::new());
                let existing_inputs: Vec<crate::smart_dedup::SmartTrackInput> = pl
                    .paths
                    .iter()
                    .filter_map(|p| self.track_by_path(p).cloned())
                    .map(|t| self.build_smart_input_for_track(&t, Vec::new()))
                    .collect();
                if let Some(hit) = crate::smart_dedup::find_playlist_duplicate(&cand_input, &existing_inputs) {
                    self.modal = Some(Modal::PlaylistDupPrompt(PlaylistDupPromptState {
                        playlist_id: pl_id.to_string(),
                        playlist_name: pl.name.clone(),
                        candidate_path: path.to_string(),
                        candidate_title: cand_track.display_title().to_string(),
                        candidate_artist: cand_track.display_artist().to_string(),
                        candidate_is_online: cand_track.is_online(),
                        existing_title: hit.existing_title,
                        existing_artist: hit.existing_artist,
                        match_kind: hit.match_kind,
                        confidence: hit.confidence,
                        reason: hit.reason,
                    }));
                    return;
                }
            }
        }
        self.add_track_to_playlist_force(pl_id, path);
    }

    pub fn add_track_to_playlist_force(&mut self, pl_id: &str, path: &str) {
        if let Some(pl) = self.playlists.iter_mut().find(|p| p.id == pl_id) {
            if !pl.paths.iter().any(|x| norm_path(x) == norm_path(path)) {
                pl.paths.push(path.to_string());
                let name = pl.name.clone();
                self.save_playlists();
                if matches!(&self.view, MainView::Playlist(id) if id == pl_id) {
                    self.rebuild_visible_tracks();
                }
                self.toast(format!("Added to {name}"), false);
            } else {
                self.toast("Already in playlist", false);
            }
        }
    }

    pub fn resolve_playlist_dup_delete(&mut self, ctx: &egui::Context, st: PlaylistDupPromptState) {
        if !st.candidate_is_online && std::path::Path::new(&st.candidate_path).is_file() {
            self.delete_track_file(ctx, st.candidate_path);
        } else {
            let np = norm_path(&st.candidate_path);
            self.tracks.retain(|t| norm_path(&t.path) != np);
            self.online_meta.retain(|k, _| norm_path(k) != np);
            for pl in &mut self.playlists {
                pl.paths.retain(|p| norm_path(p) != np);
            }
            self.favorites.remove_track(&st.candidate_path);
            self.rebuild_track_indices();
            self.rebuild_visible_tracks();
            self.save_library();
            self.save_online_meta();
            self.save_playlists();
            self.save_favorites();
            self.toast("Duplicate track removed", false);
        }
    }

    pub fn remove_track_from_playlist(&mut self, pl_id: &str, path: &str) {
        if let Some(pl) = self.playlists.iter_mut().find(|p| p.id == pl_id) {
            pl.paths.retain(|x| norm_path(x) != norm_path(path));
            self.save_playlists();
            self.rebuild_visible_tracks();
        }
    }

    #[allow(dead_code)]
    pub fn reorder_playlist(&mut self, pl_id: &str, from: usize, to: usize) {
        if let Some(pl) = self.playlists.iter_mut().find(|p| p.id == pl_id) {
            if from < pl.paths.len() && to < pl.paths.len() && from != to {
                let item = pl.paths.remove(from);
                pl.paths.insert(to, item);
                self.save_playlists();
                self.rebuild_visible_tracks();
            }
        }
    }

    /// Reorder a track by visible list indices (`from_vis` → `to_vis`) in Playlists,
    /// Main Library, or Source views (persisted to `playlists.json` or `library.json`).
    pub fn reorder_visible_track(&mut self, from_vis: usize, to_vis: usize) {
        if from_vis == to_vis
            || from_vis >= self.visible_tracks.len()
            || to_vis >= self.visible_tracks.len()
        {
            return;
        }
        let from_idx = self.visible_tracks[from_vis];
        let to_idx = self.visible_tracks[to_vis];
        if from_idx >= self.tracks.len() || to_idx >= self.tracks.len() {
            return;
        }
        match self.view.clone() {
            MainView::Playlist(pl_id) => {
                let from_path = self.tracks[from_idx].path.clone();
                let to_path = self.tracks[to_idx].path.clone();
                let match_entry = |entry: &str, target: &str| -> bool {
                    if norm_path(entry) == norm_path(target) {
                        return true;
                    }
                    match (yt_id_for_path(entry), yt_id_for_path(target)) {
                        (Some(a), Some(b)) => a == b,
                        _ => false,
                    }
                };
                let mut changed = false;
                if let Some(pl) = self.playlists.iter_mut().find(|p| p.id == pl_id) {
                    let from_pl = pl.paths.iter().position(|e| match_entry(e, &from_path));
                    let to_pl = pl.paths.iter().position(|e| match_entry(e, &to_path));
                    if let (Some(fp), Some(tp)) = (from_pl, to_pl) {
                        if fp != tp {
                            let item = pl.paths.remove(fp);
                            pl.paths.insert(tp, item);
                            changed = true;
                        }
                    }
                }
                if changed {
                    self.save_playlists();
                    self.rebuild_visible_tracks();
                }
            }
            MainView::Library | MainView::Source(_) => {
                if from_idx != to_idx {
                    let item = self.tracks.remove(from_idx);
                    self.tracks.insert(to_idx, item);
                    self.rebuild_track_indices();
                    self.rebuild_visible_tracks();
                    self.rebuild_quick_picks();
                    self.save_library();
                }
            }
            _ => {}
        }
    }

    pub fn open_playlist_visual_modal(&mut self, id: &str) {
        if let Some(pl) = self.playlists.iter().find(|p| p.id == id) {
            self.modal = Some(Modal::PlaylistVisual(PlVisualState {
                playlist_id: pl.id.clone(),
                cover_mode: pl.cover_mode.clone(),
                image: pl.image.clone().unwrap_or_default(),
                banner_image: pl.banner_image.clone().unwrap_or_default(),
                image_opacity: pl.image_opacity.unwrap_or(100),
            }));
        }
    }

    pub fn apply_playlist_visual(&mut self, st: PlVisualState) {
        if let Some(pl) = self.playlists.iter_mut().find(|p| p.id == st.playlist_id) {
            pl.cover_mode = st.cover_mode;
            pl.image = if st.image.trim().is_empty() { None } else { Some(st.image) };
            pl.banner_image = if st.banner_image.trim().is_empty() { None } else { Some(st.banner_image) };
            pl.image_opacity = if st.image_opacity == 100 { None } else { Some(st.image_opacity) };
            self.save_playlists();
            self.toast("Playlist appearance saved", false);
        }
    }

    pub fn open_add_to_playlist_modal(&mut self, t: OnlineTrack) {
        self.modal = Some(Modal::AddToPlaylist(t));
    }

    pub fn add_online_to_library(&mut self, t: &OnlineTrack, notify: bool) {
        let key = format!("yt:{}", t.id);
        let lt = LibTrack::from_online(t);
        self.online_meta.insert(key.clone(), lt.clone());
        if !self.track_index.contains_key(&norm_path(&key)) {
            self.tracks.push(lt);
            self.rebuild_track_indices();
            self.rebuild_visible_tracks();
            self.save_library();
        }
        self.save_online_meta();
        if notify {
            self.toast(format!("Added \"{}\"", widgets::truncate(&t.title, 30)), false);
        }
    }

    fn save_online_meta(&self) {
        if let Ok(j) = serde_json::to_string(&self.online_meta) {
            self.save_key("online", j);
        }
    }

    // ─── YouTube Feed / Search / Channel / Import / Follows ─────────────────────

    pub fn push_yt_config(&self) {
        let path = self.settings.ytdlp_path.clone();
        let cookies = self.settings.cookies_browser.clone();
        let args = self.settings.ytdlp_args.clone();
        // Never auto-download external binaries at startup: ffmpeg, ffprobe, and yt-dlp
        // are bundled directly next to the executable (with native Rust engine primary).
        let auto = Some(false);
        crate::runtime::fire(async move {
            let app = AppHandle;
            let _ = crate::youtube::yt_config(app.state::<YtCfg>(), path, cookies, args, auto).await;
        });
    }

    pub fn ensure_yt_feed_loaded(&mut self, ctx: &egui::Context) {
        if !self.yt_feed_loaded && self.yt_feed_task.is_none() {
            self.reload_yt_feed(ctx);
        }
    }

    pub fn reload_yt_feed(&mut self, ctx: &egui::Context) {
        self.yt_loading = true;
        self.yt_error = None;
        let limit = self.settings.yt_feed_limit;
        let region = if self.settings.yt_feed_region.is_empty() { None } else { Some(self.settings.yt_feed_region.clone()) };
        let seeds: Vec<String> = self
            .history
            .iter()
            .take(5)
            .filter(|h| !h.artist.is_empty())
            .map(|h| format!("{} {}", h.artist, h.title))
            .collect();
        self.yt_feed_task = Some(Task::spawn(ctx, async move {
            let app = AppHandle;
            let cfg = app.state::<YtCfg>();
            let (rec_res, tr_res) = tokio::join!(
                async {
                    if seeds.is_empty() {
                        Ok(Vec::new())
                    } else {
                        crate::youtube::yt_recommendations(cfg, seeds).await
                    }
                },
                crate::youtube::yt_trending(cfg, Some(limit), region),
            );
            let mut out = Vec::new();
            if let Ok(rec) = rec_res {
                if !rec.is_empty() {
                    out.push(("For you".to_string(), rec.into_iter().take(limit as usize).collect()));
                }
            }
            match tr_res {
                Ok(tr) if !tr.is_empty() => out.push(("Trending music".to_string(), tr)),
                Err(e) if out.is_empty() => return Err(e),
                _ => {}
            }
            Ok(out)
        }));
    }

    pub fn search_youtube(&mut self, ctx: &egui::Context, query: String) {
        self.view = MainView::YouTubeSearch;
        self.yt_last_query = query.clone();
        self.yt_search_meta.clear();
        self.yt_loading = true;
        self.yt_error = None;
        let limit = self.settings.search_limit;
        let inc_vid = self.settings.yt_include_videos;
        let inc_pl = self.settings.yt_include_playlists;
        self.yt_search_task = Some(Task::spawn(ctx, async move {
            let app = AppHandle;
            let cfg = app.state::<YtCfg>();
            crate::youtube::yt_search_bundle(cfg.inner(), query, limit, 8, inc_vid, inc_pl).await
        }));
    }

    pub fn open_yt_playlist_detail(&mut self, ctx: &egui::Context, hit: PlaylistHit) {
        let url = hit.url.clone();
        let count = self.settings.playlist_preview_count.clamp(5, 100);
        self.modal = Some(Modal::PlaylistDetail(PlDetailState {
            hit,
            tracks: Vec::new(),
            loading: true,
            error: None,
        }));
        self.pl_detail_task = Some(Task::spawn(ctx, async move {
            let app = AppHandle;
            crate::youtube::yt_playlist_head(app.state::<YtCfg>(), url, Some(count)).await
        }));
    }

    pub fn open_yt_channel(&mut self, ctx: &egui::Context, ch: Channel) {
        let url = ch.url.clone();
        self.yt_channel = Some(ch);
        self.yt_channel_videos.clear();
        self.view = MainView::YouTubeChannel;
        self.yt_loading = true;
        self.yt_error = None;
        self.yt_channel_task = Some(Task::spawn(ctx, async move {
            let app = AppHandle;
            crate::youtube::yt_channel_videos(app.state::<YtCfg>(), url, Some(30), Some(0)).await
        }));
    }

    pub fn open_import_modal(&mut self, prefill_url: &str) {
        self.modal = Some(Modal::Import(ImportModalState {
            url: prefill_url.to_string(),
            custom_name: String::new(),
            target_playlist_id: None,
            save_local: self.settings.auto_save_imports,
            follow: self.settings.auto_follow_imports,
            auto_download_follow: self.settings.auto_download_follows,
            busy: false,
            error: false,
            status: None,
            first_focus: true,
        }));
    }

    pub fn start_import(&mut self, ctx: &egui::Context, req: ImportModalState) {
        let sp_id = if self.settings.spotify_client_id.trim().is_empty() { None } else { Some(self.settings.spotify_client_id.clone()) };
        let sp_sec = if self.settings.spotify_client_secret.trim().is_empty() { None } else { Some(self.settings.spotify_client_secret.clone()) };
        self.import_task = Some(Task::spawn(ctx, async move {
            let app = AppHandle;
            let cfg = app.state::<YtCfg>();
            match classify_import_url(&req.url) {
                ImportUrlKind::YouTubePlaylist => {
                    let imp = crate::youtube::yt_playlist(cfg, req.url.clone()).await?;
                    Ok(ImportResult { title: imp.title, tracks: imp.tracks, is_playlist: true, req })
                }
                ImportUrlKind::YouTubeVideo(id) => {
                    let hits = crate::youtube::yt_search(cfg, id.clone(), Some(3), Some(0)).await.unwrap_or_default();
                    let found = hits.into_iter().find(|h| h.id == id).unwrap_or(OnlineTrack {
                        id: id.clone(),
                        title: format!("YouTube {id}"),
                        artist: "YouTube".into(),
                        duration_secs: crate::ytnative::video_duration(&id).await.unwrap_or(0),
                        thumbnail: format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"),
                        views: None,
                    });
                    Ok(ImportResult { title: found.title.clone(), tracks: vec![found], is_playlist: false, req })
                }
                ImportUrlKind::Spotify => {
                    use futures_util::stream::{self, StreamExt};
                    let ext = crate::importer::import_spotify(req.url.clone(), sp_id, sp_sec).await?;
                    // Bounded 3-way concurrent paced lookups preserve original track order
                    // (~3× faster than sequential while honoring the anti-429 Search lane).
                    let mapped: Vec<OnlineTrack> = stream::iter(ext.tracks.into_iter().take(60))
                        .map(|et| async move {
                            let q = format!("{} {}", et.artist, et.title);
                            crate::youtube::yt_search(cfg, q, Some(1), Some(0))
                                .await
                                .ok()
                                .and_then(|v| v.into_iter().next())
                        })
                        .buffered(3)
                        .filter_map(|opt| async move { opt })
                        .collect()
                        .await;
                    Ok(ImportResult { title: ext.name, tracks: mapped, is_playlist: true, req })
                }
                ImportUrlKind::Unknown => Err("Unsupported URL".into()),
            }
        }));
    }

    pub fn check_follow_for_playlist(&mut self, ctx: &egui::Context, pl_id: &str) {
        let Some(fol) = self.follows.iter().find(|f| f.playlist_id == pl_id).cloned() else { return };
        self.toast(format!("Checking \"{}\" for new tracks…", fol.title), false);
        let pid = pl_id.to_string();
        self.follow_task = Some(Task::spawn(ctx, async move {
            let app = AppHandle;
            let res = crate::youtube::yt_playlist(app.state::<YtCfg>(), fol.url).await;
            (pid, res)
        }));
    }

    // ─── Lyrics & Alternative Source ────────────────────────────────────────────

    pub fn fetch_current_lyrics(&mut self, ctx: &egui::Context, force: bool) {
        let Some(t) = self.current_track().cloned() else {
            self.lyrics_status = "No track playing.".into();
            self.lyrics_lines.clear();
            return;
        };
        if !force && self.lyrics_for_path == t.path && (!self.lyrics_lines.is_empty() || self.lyrics_loading) {
            return;
        }
        self.lyrics_for_path = t.path.clone();
        self.lyrics_loading = true;
        self.lyrics_lines.clear();
        self.lyrics_source.clear();
        self.lyrics_status = "Searching lyrics…".into();
        let lang = if self.settings.lyrics_language_mode == "custom" {
            Some(self.settings.lyrics_language.clone())
        } else {
            None
        };
        let yt_caps = Some(self.settings.lyrics_youtube_captions);
        let lrclib = Some(self.settings.lyrics_lrclib);
        let save_local = Some(self.settings.lyrics_save_local);
        let yt_id = t.yt_id();
        let media_path = if t.is_online() { None } else { Some(t.path.clone()) };
        let path_key = t.path.clone();
        self.lyrics_task = Some(Task::spawn(ctx, async move {
            let app = AppHandle;
            let res = crate::lyrics::lyrics_lookup(
                app,
                app.state::<YtCfg>(),
                t.display_title().to_string(),
                t.artist,
                if t.album.is_empty() { None } else { Some(t.album) },
                if t.duration_secs > 0 { Some(t.duration_secs) } else { None },
                lang,
                yt_id,
                yt_caps,
                lrclib,
                save_local,
                media_path,
            )
            .await;
            (path_key, res)
        }));
    }

    pub fn open_alternative_picker(&mut self, ctx: &egui::Context, path: &str) {
        let Some(t) = self.track_by_path(path).cloned() else { return };
        let q = format!("{} {}", t.artist, t.title).trim().to_string();
        let src_path = t.path.clone();
        self.modal = Some(Modal::AlternativePicker(AltPickerState {
            source_path: src_path.clone(),
            source_title: t.display_title().to_string(),
            loading: true,
            candidates: Vec::new(),
            error: None,
        }));
        self.alt_task = Some(Task::spawn(ctx, async move {
            let app = AppHandle;
            let res = crate::youtube::yt_search(app.state::<YtCfg>(), q, Some(10), Some(0)).await;
            (src_path, res)
        }));
    }

    pub fn apply_alternative_source(&mut self, ctx: &egui::Context, old_path: &str, replacement: OnlineTrack) {
        let new_path = format!("yt:{}", replacement.id);
        self.add_online_to_library(&replacement, false);
        for pl in &mut self.playlists {
            for p in &mut pl.paths {
                if norm_path(p) == norm_path(old_path) {
                    *p = new_path.clone();
                }
            }
        }
        self.save_playlists();
        for qp in &mut self.queue {
            if norm_path(qp) == norm_path(old_path) {
                *qp = new_path.clone();
            }
        }
        if self.current_track_path().map(|c| norm_path(c) == norm_path(&new_path)).unwrap_or(false) {
            self.start_current(ctx, 0.0);
        }
        self.rebuild_visible_tracks();
        self.toast("Replaced with alternative source", false);
    }

    // ─── Downloads queue pump ───────────────────────────────────────────────────

    pub fn download_counts(&self) -> (usize, usize) {
        let active = self.dl_items.iter().filter(|d| matches!(d.status, DlStatus::Queued | DlStatus::Running { .. })).count();
        (active, self.dl_items.len())
    }

    pub fn queue_download(&mut self, ctx: &egui::Context, id: String, title: String, artist: String, playlist_id: Option<String>) {
        if self.dl_items.iter().any(|d| d.id == id && matches!(d.status, DlStatus::Queued | DlStatus::Running { .. })) {
            return;
        }
        let dir = playlist_id
            .as_deref()
            .and_then(|pid| self.playlists.iter().find(|p| p.id == pid))
            .and_then(|p| p.download_dir.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.settings.download_dir.clone());
        self.dl_items.push(DlItem {
            id,
            title,
            artist,
            dir,
            playlist_id,
            status: DlStatus::Queued,
            bps: 0,
            status_note: None,
            auto_retries: 0,
        });
        self.dl_drawer_open = true;
        self.pump_downloads(ctx);
    }

    pub fn download_playlist_missing(&mut self, ctx: &egui::Context, pl_id: &str) {
        let Some(pl) = self.playlists.iter().find(|p| p.id == pl_id).cloned() else { return };
        let mut added = 0usize;
        for p in &pl.paths {
            if !p.starts_with("yt:") { continue; }
            let Some(id) = yt_id_for_path(p) else { continue };
            if self.local_by_yt_id.contains_key(&id) { continue; }
            if self.dlblock.contains_key(&id) { continue; }
            let (title, artist) = self
                .track_by_path(p)
                .map(|t| (t.display_title().to_string(), t.artist.clone()))
                .unwrap_or_else(|| (id.clone(), String::new()));
            self.queue_download(ctx, id, title, artist, Some(pl_id.to_string()));
            added += 1;
        }
        if added == 0 {
            self.toast("All unblocked tracks already downloaded", false);
        } else {
            self.toast(format!("Queued {added} download(s)"), false);
        }
    }

    fn pump_downloads(&mut self, ctx: &egui::Context) {
        // Hold new queued downloads while an active Anti-429 cooldown is ticking
        // so we never feed fresh requests straight into a rate-limited window.
        let gov = crate::yt_governor::snapshot();
        if gov.cooldown_secs > 0 {
            ctx.request_repaint_after(Duration::from_secs(1));
            return;
        }
        let has_cookies = !self.settings.cookies_browser.trim().is_empty();
        let cap = crate::yt_governor::effective_dl_concurrency_for(self.settings.dl_concurrency, has_cookies);
        let running = self.dl_items.iter().filter(|d| matches!(d.status, DlStatus::Running { .. })).count();
        if running >= cap { return; }
        let mut slots = cap - running;
        let quality = Some(self.settings.download_quality.clone());
        for item in &mut self.dl_items {
            if slots == 0 { break; }
            if item.status != DlStatus::Queued { continue; }
            item.status = DlStatus::Running { pct: 0 };
            item.bps = 0;
            item.status_note = None;
            slots -= 1;
            let id = item.id.clone();
            let dir = item.dir.clone();
            let pid = item.playlist_id.clone();
            let q = quality.clone();
            let done_rx = self.dl_done_rx.clone();
            let rctx = ctx.clone();
            crate::runtime::fire(async move {
                let app = AppHandle;
                let res = crate::youtube::yt_download(
                    app,
                    app.state::<YtCfg>(),
                    app.state::<DlState>(),
                    id.clone(),
                    dir,
                    q,
                )
                .await;
                let duration_secs = match &res {
                    Ok(path) => {
                        let p = crate::library::canon(path);
                        tauri::async_runtime::spawn_blocking(move || crate::audio::local_duration(&p).ok())
                            .await
                            .ok()
                            .flatten()
                    }
                    Err(_) => None,
                };
                done_rx.lock().push(DlFinished { id, playlist_id: pid, duration_secs, result: res });
                rctx.request_repaint();
            });
        }
    }

    pub fn cancel_download(&mut self, id: &str) {
        crate::youtube::yt_cancel(AppHandle.state::<DlState>(), id.to_string());
        if let Some(it) = self.dl_items.iter_mut().find(|d| d.id == id) {
            it.status = DlStatus::Cancelled;
        }
    }

    pub fn stop_all_downloads(&mut self) {
        let app = AppHandle;
        for it in &mut self.dl_items {
            if matches!(it.status, DlStatus::Queued | DlStatus::Running { .. }) {
                crate::youtube::yt_cancel(app.state::<DlState>(), it.id.clone());
                it.status = DlStatus::Cancelled;
            }
        }
    }

    pub fn retry_failed_downloads(&mut self, ctx: &egui::Context, include_blocked: bool) {
        let mut unblocked = false;
        for it in &mut self.dl_items {
            match &it.status {
                DlStatus::Failed(_) | DlStatus::Cancelled => {
                    it.status = DlStatus::Queued;
                    it.status_note = None;
                    it.auto_retries = 0;
                }
                DlStatus::Blocked(_) if include_blocked => {
                    self.dlblock.remove(&it.id);
                    unblocked = true;
                    it.status = DlStatus::Queued;
                    it.status_note = None;
                    it.auto_retries = 0;
                }
                _ => {}
            }
        }
        if unblocked {
            if let Ok(j) = serde_json::to_string(&self.dlblock) {
                self.save_key("dlblock", j);
            }
        }
        self.pump_downloads(ctx);
    }

    // ─── Settings modals, Deps, Disk, Backup, Updates ───────────────────────────

    pub fn open_settings_modal(&mut self, ctx: &egui::Context) {
        self.sources_open = false;
        self.modal = Some(Modal::Settings);
        self.refresh_diagnostics();
        match self.settings_tab {
            SettingsTab::Dependencies if self.dep_report.is_none() && !self.dep_loading => {
                self.refresh_dependencies(ctx);
            }
            SettingsTab::Disk => self.refresh_folder_sizes(ctx),
            SettingsTab::Backup => self.refresh_backup_info(),
            SettingsTab::CloudSync => self.refresh_cloud_info(),
            _ => {}
        }
    }

    /// Find the next position in `self.order` whose track is NOT marked permanently
    /// unavailable (scanning each queue slot at most once so auto-skip can never loop).
    fn next_playable_order_pos(&self) -> Option<usize> {
        let len = self.order.len();
        if len <= 1 {
            return None;
        }
        let allow_wrap = self.settings.repeat_mode() == RepeatMode::All;
        for step in 1..len {
            let pos = if self.order_pos + step < len {
                self.order_pos + step
            } else if allow_wrap {
                (self.order_pos + step) % len
            } else {
                break;
            };
            let Some(&qi) = self.order.get(pos) else { continue };
            let Some(path) = self.queue.get(qi) else { continue };
            if path.starts_with("yt:") {
                if let Some(id) = yt_id_for_path(path) {
                    if self.unavailable_yt.contains(&id) {
                        continue;
                    }
                }
            }
            return Some(pos);
        }
        None
    }

    pub fn refresh_dependencies(&mut self, ctx: &egui::Context) {
        self.dep_loading = true;
        self.dep_task = Some(Task::spawn(ctx, async {
            let app = AppHandle;
            crate::youtube::dependency_status(app.state::<YtCfg>()).await
        }));
    }

    pub fn install_dependency(&mut self, ctx: &egui::Context, id: String) {
        self.dep_loading = true;
        self.toast(format!("Installing {id}…"), false);
        self.dep_task = Some(Task::spawn(ctx, async move {
            let app = AppHandle;
            crate::youtube::dependency_install(app.state::<YtCfg>(), id).await
        }));
    }

    pub fn detect_browsers(&mut self, ctx: &egui::Context) {
        self.browser_task = Some(Task::spawn(ctx, async {
            crate::youtube::detect_browsers()
                .await
                .into_iter()
                .map(|b| b.browser)
                .collect()
        }));
    }

    pub fn probe_discord_clients(&mut self, ctx: &egui::Context) {
        let cid = self.settings.rpc_client_id.clone();
        self.rpc_status_text = "Probing Discord IPC pipes…".into();
        self.rpc_probe_task = Some(Task::spawn(ctx, async move {
            crate::rpc::rpc_clients(cid).await
        }));
    }

    pub fn refresh_folder_sizes(&mut self, ctx: &egui::Context) {
        let folders = self.folders.clone();
        self.sizes_task = Some(Task::spawn(ctx, async move {
            let mut out = Vec::new();
            for f in folders {
                let sz = crate::library::folder_size(f.clone()).await;
                out.push((f, sz));
            }
            out
        }));
    }

    pub fn open_duplicates_modal(&mut self, ctx: &egui::Context) {
        self.open_duplicates_modal_tab(ctx, DupTab::Exact, None);
    }

    pub fn open_duplicates_modal_tab(&mut self, ctx: &egui::Context, tab: DupTab, scope_pl: Option<String>) {
        let mut st = DupState {
            tab,
            smart_scope_playlist: scope_pl.clone(),
            ..Default::default()
        };
        match tab {
            DupTab::Exact => {
                st.loading = true;
                let roots = self.folders.clone();
                self.dup_task = Some(Task::spawn(ctx, async move {
                    crate::library::find_duplicate_files(roots).await
                }));
            }
            DupTab::Advanced => {
                st.smart_loading = true;
            }
        }
        self.modal = Some(Modal::Duplicates(st));
        if tab == DupTab::Advanced {
            self.start_smart_duplicates_scan(ctx, scope_pl, true);
        }
    }

    pub fn start_exact_duplicates_scan(&mut self, ctx: &egui::Context) {
        if let Some(Modal::Duplicates(st)) = &mut self.modal {
            st.loading = true;
            st.error = None;
        }
        let roots = self.folders.clone();
        self.dup_task = Some(Task::spawn(ctx, async move {
            crate::library::find_duplicate_files(roots).await
        }));
    }

    pub fn start_smart_duplicates_scan(
        &mut self,
        ctx: &egui::Context,
        scope_playlist_id: Option<String>,
        include_audio_fp: bool,
    ) {
        let progress = crate::smart_dedup::SmartScanProgress::new();
        if let Some(Modal::Duplicates(st)) = &mut self.modal {
            st.smart_loading = true;
            st.smart_groups.clear();
            st.smart_progress = Some(progress.clone());
        }
        // Build playlist membership index
        let mut pl_map: HashMap<String, Vec<String>> = HashMap::new();
        for pl in &self.playlists {
            for p in &pl.paths {
                let entry = pl_map.entry(norm_path(p)).or_default();
                if !entry.contains(&pl.name) {
                    entry.push(pl.name.clone());
                }
            }
        }

        // Collect candidate tracks inside requested scope (real library tracks + tracks actually
        // referenced in playlists — NEVER orphan `online_meta` cache entries that aren't in library/playlists!)
        let mut by_norm: HashMap<String, crate::smart_dedup::SmartTrackInput> = HashMap::new();
        let mut push_track = |t: &LibTrack| {
            let np = norm_path(&t.path);
            if by_norm.contains_key(&np) {
                return;
            }
            let pls = pl_map.get(&np).cloned().unwrap_or_default();
            by_norm.insert(np, self.build_smart_input_for_track(t, pls));
        };

        if let Some(ref pid) = scope_playlist_id {
            if let Some(pl) = self.playlists.iter().find(|p| &p.id == pid) {
                for p in &pl.paths {
                    if let Some(t) = self.track_by_path(p).cloned() {
                        push_track(&t);
                    }
                }
            }
        } else {
            for t in &self.tracks {
                push_track(t);
            }
            for pl in &self.playlists {
                for p in &pl.paths {
                    if let Some(t) = self.track_by_path(p).cloned() {
                        push_track(&t);
                    }
                }
            }
        }

        let inputs: Vec<crate::smart_dedup::SmartTrackInput> = by_norm.into_values().collect();
        let cache_file = tauri::cache_dir().ok().map(|d| d.join("audio_fp_v1.json"));
        let prog_bg = progress.clone();
        self.smart_dup_task = Some(Task::spawn(ctx, async move {
            tauri::async_runtime::spawn_blocking(move || {
                crate::smart_dedup::find_smart_duplicates_with_progress(
                    inputs,
                    include_audio_fp,
                    cache_file.as_deref(),
                    Some(&prog_bg),
                )
            })
            .await
            .unwrap_or_default()
        }));
    }

    pub fn preview_track_path(&mut self, ctx: &egui::Context, path: &str) {
        self.play_by_path(ctx, path);
    }

    pub fn execute_smart_duplicate_cleanup(&mut self, ctx: &egui::Context, st: DupState) {
        let mut removed_paths: Vec<(String, bool, Option<String>)> = Vec::new();
        for g in &st.smart_groups {
            let keeper = g.items.iter().find(|it| !it.remove).map(|it| it.path.clone());
            for it in &g.items {
                if it.remove {
                    removed_paths.push((it.path.clone(), it.is_online, keeper.clone()));
                }
            }
        }
        if removed_paths.is_empty() {
            self.toast("No tracks selected for removal", false);
            return;
        }

        let delete_files = st.smart_delete_local_files;
        let scope_pl = st.smart_scope_playlist.clone();
        let mut local_to_delete: Vec<String> = Vec::new();
        let mut removed_norm: HashSet<String> = HashSet::new();
        let mut stats_changed = false;
        let mut favs_changed = false;

        for (rem_path, is_online, keeper_opt) in &removed_paths {
            let rem_np = norm_path(rem_path);
            removed_norm.insert(rem_np.clone());

            // 1. Update playlists: replace removed copy in-place with kept copy (deduping if keeper already present)
            for pl in &mut self.playlists {
                if let Some(ref only_pid) = scope_pl {
                    if &pl.id != only_pid {
                        continue;
                    }
                }
                let has_keeper = keeper_opt
                    .as_ref()
                    .map(|k| pl.paths.iter().any(|p| norm_path(p) == norm_path(k)))
                    .unwrap_or(false);
                let mut next_paths = Vec::with_capacity(pl.paths.len());
                let mut inserted_keeper = has_keeper;
                for p in &pl.paths {
                    if norm_path(p) == rem_np {
                        if !inserted_keeper {
                            if let Some(k) = keeper_opt {
                                next_paths.push(k.clone());
                                inserted_keeper = true;
                            }
                        }
                    } else {
                        next_paths.push(p.clone());
                    }
                }
                pl.paths = next_paths;
            }

            // 2. Migrate favorites & listening plays onto the kept copy so user loses nothing
            if let Some(k) = keeper_opt {
                if self.favorites.is_global(rem_path) {
                    if !self.favorites.is_global(k) {
                        self.favorites.set_global(k, true);
                    }
                    favs_changed = true;
                }
                if let Some(old_stat) = self.plays.get(rem_path).cloned() {
                    if old_stat.n > 0 || old_stat.secs > 0.0 {
                        let entry = self.plays.entry(k.clone()).or_default();
                        entry.n = entry.n.saturating_add(old_stat.n);
                        entry.secs += old_stat.secs;
                        if entry.first == 0 || (old_stat.first > 0 && old_stat.first < entry.first) {
                            entry.first = old_stat.first;
                        }
                        if old_stat.last > entry.last {
                            entry.last = old_stat.last;
                        }
                        stats_changed = true;
                    }
                }
            }

            if delete_files {
                if !*is_online {
                    if self.current_track_path().map(|c| norm_path(c) == rem_np).unwrap_or(false) {
                        self.audio.stop();
                        self.playing = false;
                        self.pos_tracker.buffering = false;
                    }
                    local_to_delete.push(rem_path.clone());
                } else {
                    // Remove online track metadata if no playlist still references it
                    let still_used = self.playlists.iter().any(|pl| pl.paths.iter().any(|p| norm_path(p) == rem_np));
                    if !still_used {
                        self.online_meta.remove(rem_path);
                    }
                }
                self.favorites.remove_track(rem_path);
                favs_changed = true;
            }
        }

        if delete_files && !local_to_delete.is_empty() {
            let del_set: HashSet<String> = local_to_delete.iter().map(|p| norm_path(p)).collect();
            self.tracks.retain(|t| !del_set.contains(&norm_path(&t.path)));
            self.queue.retain(|p| !del_set.contains(&norm_path(p)));
            self.save_library();
            let rctx = ctx.clone();
            let files_bg = local_to_delete.clone();
            crate::runtime::fire(async move {
                for p in files_bg {
                    let _ = crate::library::delete_file(p).await;
                }
                rctx.request_repaint();
            });
        }

        self.save_playlists();
        self.save_online_meta();
        if favs_changed {
            self.save_favorites();
        }
        if stats_changed {
            self.save_plays();
            self.refresh_stats_cache();
        }
        self.rebuild_track_indices();
        self.rebuild_visible_tracks();
        self.rebuild_quick_picks();
        self.mark_sync_dirty();

        let count = removed_paths.len();
        let file_count = local_to_delete.len();
        if delete_files && file_count > 0 {
            self.toast(
                format!("Cleaned {count} duplicate track(s) ({file_count} local file(s) deleted)"),
                false,
            );
        } else {
            self.toast(format!("Removed {count} duplicate track(s) from playlists"), false);
        }
    }

    pub fn execute_duplicate_deletions(&mut self, ctx: &egui::Context, st: DupState) {
        let dels: Vec<crate::library::DuplicateDeletion> = st
            .groups
            .iter()
            .enumerate()
            .filter_map(|(gi, g)| {
                let ki = st.keep_idx.get(gi).copied().unwrap_or(0);
                let keep = g.paths.get(ki)?.clone();
                let remove: Vec<String> = g.paths.iter().enumerate().filter(|(pi, _)| *pi != ki).map(|(_, p)| p.clone()).collect();
                if remove.is_empty() { None } else { Some(crate::library::DuplicateDeletion { keep, remove }) }
            })
            .collect();
        self.toast("Removing duplicate files…", false);
        self.dup_del_task = Some(Task::spawn(ctx, async move {
            crate::library::confirm_delete_duplicates(dels).await
        }));
    }

    pub fn cleanup_download_root(&mut self, ctx: &egui::Context) {
        let dir = self.settings.download_dir.clone();
        let rctx = ctx.clone();
        crate::runtime::fire(async move {
            let _ = crate::youtube::yt_cleanup_download_root(dir).await;
            rctx.request_repaint();
        });
        self.toast("Cleaned temporary download files", false);
    }

    pub fn start_lan_share(&mut self, ctx: &egui::Context) {
        let lib_json = serde_json::to_string(&LibraryCache { folders: self.folders.clone(), tracks: self.tracks.clone() }).unwrap_or_default();
        let pl_json = serde_json::to_string(&self.playlists).unwrap_or_default();
        let files: Vec<crate::share::ShareFile> = self
            .tracks
            .iter()
            .filter(|t| !t.is_online())
            .enumerate()
            .map(|(i, t)| crate::share::ShareFile {
                key: format!("f{i}"),
                path: t.path.clone(),
            })
            .collect();
        self.share_task = Some(Task::spawn(ctx, async move {
            let app = AppHandle;
            crate::share::share_start(app.state::<crate::share::ShareState>(), lib_json, pl_json, files).await
        }));
    }

    pub fn stop_lan_share(&mut self, ctx: &egui::Context) {
        self.share_task = Some(Task::spawn(ctx, async {
            let app = AppHandle;
            let _ = crate::share::share_stop(app.state::<crate::share::ShareState>()).await;
            crate::share::share_status(app.state::<crate::share::ShareState>()).await
        }));
    }

    fn build_backup_json(&self) -> String {
        let bundle = serde_json::json!({
            "version": 2,
            "exportedAt": now_millis(),
            "deviceId": self.sync_meta.device_id,
            "settings": crate::sync::portable_settings_map(&self.settings),
            "playlists": self.playlists,
            "favorites": self.favorites,
            "follows": self.follows,
            "plays": self.plays,
            "dailyStats": self.daily_stats,
            "history": self.history,
            "blocked": self.blocked.iter().collect::<Vec<_>>(),
            "online": self.online_meta,
        });
        serde_json::to_string_pretty(&bundle).unwrap_or_default()
    }

    pub fn refresh_backup_info(&mut self) {
        if let Ok(dir) = tauri::data_dir() {
            self.store_health = crate::sync::inspect_store_health(&dir);
            self.local_snapshots = crate::sync::list_local_snapshots(&dir);
        }
    }

    pub fn refresh_cloud_info(&mut self) {
        self.sync_has_token = crate::sync::has_github_token();
        self.sync_detected_folders = crate::sync::detect_cloud_folders();
        if self.sync_status_text.is_empty() && !self.sync_meta.last_summary.is_empty() {
            self.sync_status_text = self.sync_meta.last_summary.clone();
        }
    }

    pub fn create_local_snapshot(&mut self) {
        let Ok(dir) = tauri::data_dir() else {
            self.toast("Cannot resolve app data folder", true);
            return;
        };
        let payload = self.build_backup_json();
        match crate::sync::write_rolling_snapshot(&dir, &payload) {
            Ok(info) => {
                self.refresh_backup_info();
                self.toast(format!("Snapshot saved ({})", info.name), false);
            }
            Err(e) => self.toast(format!("Snapshot failed: {e}"), true),
        }
    }

    pub fn open_data_folder(&mut self) {
        if let Ok(dir) = tauri::data_dir() {
            let _ = open::that_detached(dir);
        }
    }

    pub fn export_backup(&mut self, _ctx: &egui::Context) {
        let day = day_key_from_millis(now_millis());
        let Some(path) = rfd::FileDialog::new()
            .set_file_name(format!("music-player-backup-{day}.json"))
            .add_filter("JSON Backup", &["json"])
            .save_file()
        else { return };
        let data = self.build_backup_json();
        let p_str = path.to_string_lossy().to_string();
        crate::runtime::fire(async move {
            let _ = crate::transfer::backup_export(p_str, data).await;
        });
        self.toast("Backup exported (secrets omitted)", false);
    }

    pub fn import_backup(&mut self, ctx: &egui::Context) {
        let Some(path) = rfd::FileDialog::new().add_filter("JSON Backup", &["json"]).pick_file() else { return };
        self.import_backup_from_path(ctx, &path);
    }

    pub fn import_backup_from_path(&mut self, ctx: &egui::Context, path: &std::path::Path) {
        let Ok(raw) = std::fs::read_to_string(path) else {
            self.toast("Could not read backup file", true);
            return;
        };
        let clean = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
        let Ok(val): Result<Value, _> = serde_json::from_str(clean) else {
            self.toast("Invalid backup JSON", true);
            return;
        };
        if let Some(Value::Object(map)) = val.get("settings") {
            let (updated, _) = crate::sync::apply_portable_settings(&self.settings, map, now_millis());
            self.settings = updated;
            self.save_settings_now();
            self.apply_settings_effects(ctx);
        }
        if let Some(pls) = val.get("playlists").and_then(|v| serde_json::from_value::<Vec<Playlist>>(v.clone()).ok()) {
            self.playlists = pls;
            self.save_playlists();
        }
        if let Some(favs) = val.get("favorites").and_then(|v| serde_json::from_value::<FavoritesStore>(v.clone()).ok()) {
            self.favorites = favs;
            self.save_favorites();
        }
        if let Some(fols) = val.get("follows").and_then(|v| serde_json::from_value::<Vec<FollowEntry>>(v.clone()).ok()) {
            self.follows = fols;
            if let Ok(j) = serde_json::to_string(&self.follows) { self.save_key("follows", j); }
        }
        if let Some(plays) = val.get("plays").and_then(|v| serde_json::from_value::<HashMap<String, PlayStat>>(v.clone()).ok()) {
            self.plays = plays;
            if let Ok(j) = serde_json::to_string(&self.plays) { self.save_key("plays", j); }
        }
        if let Some(daily) = val.get("dailyStats").and_then(|v| serde_json::from_value::<BTreeMap<String, DailyListeningStat>>(v.clone()).ok()) {
            self.daily_stats = daily;
            self.save_daily_stats();
        }
        if let Some(hist) = val.get("history").and_then(|v| serde_json::from_value::<Vec<HistoryEntry>>(v.clone()).ok()) {
            self.history = hist;
            if let Ok(j) = serde_json::to_string(&self.history) { self.save_key("history", j); }
        }
        if let Some(blk) = val.get("blocked").and_then(|v| serde_json::from_value::<Vec<String>>(v.clone()).ok()) {
            self.blocked = blk.into_iter().collect();
            if let Ok(j) = serde_json::to_string(&self.blocked.iter().collect::<Vec<_>>()) { self.save_key("blocked", j); }
        }
        if let Some(onl) = val.get("online").and_then(|v| serde_json::from_value::<HashMap<String, LibTrack>>(v.clone()).ok()) {
            self.online_meta = onl;
            self.save_online_meta();
        }
        self.rebuild_visible_tracks();
        self.rebuild_quick_picks();
        self.refresh_stats_cache();
        self.refresh_backup_info();
        self.toast("Backup restored cleanly", false);
    }

    pub fn save_github_sync_token(&mut self) {
        let tok = self.sync_token_input.trim().to_string();
        match crate::sync::save_github_token(&tok) {
            Ok(()) => {
                self.sync_token_input.clear();
                self.sync_show_token = false;
                self.sync_has_token = true;
                self.sync_status_err = false;
                self.sync_status_text = "Token stored securely in Windows Credential Manager.".into();
                if self.settings.sync_github_enabled {
                    self.mark_sync_dirty();
                }
                self.toast("GitHub token saved securely", false);
            }
            Err(e) => {
                self.sync_status_err = true;
                self.sync_status_text = e.clone();
                self.toast(e, true);
            }
        }
    }

    pub fn clear_github_sync_token(&mut self) {
        match crate::sync::clear_github_token() {
            Ok(()) => {
                self.sync_token_input.clear();
                self.sync_has_token = false;
                self.sync_status_err = false;
                self.sync_status_text = "GitHub token removed from Credential Manager.".into();
                self.toast("GitHub token cleared", false);
            }
            Err(e) => self.toast(e, true),
        }
    }

    pub fn test_github_sync_connection(&mut self, ctx: &egui::Context) {
        if self.sync_busy { return; }
        let tok = if !self.sync_token_input.trim().is_empty() {
            self.sync_token_input.trim().to_string()
        } else if let Some(saved) = crate::sync::load_github_token() {
            saved
        } else {
            self.sync_status_err = true;
            self.sync_status_text = "Enter and save a GitHub token with `gist` scope first.".into();
            return;
        };
        self.sync_busy = true;
        self.sync_status_err = false;
        self.sync_status_text = "Testing GitHub connection…".into();
        self.sync_test_task = Some(Task::spawn(ctx, async move {
            crate::sync::test_github_token(tok).await
        }));
    }

    pub fn connect_google_drive(&mut self, ctx: &egui::Context) {
        if self.gdrive_waiting {
            return;
        }
        let cid = self.settings.sync_gdrive_client_id.clone();
        let sec = if self.gdrive_secret_input.trim().is_empty() {
            None
        } else {
            Some(self.gdrive_secret_input.trim().to_string())
        };
        self.gdrive_error = None;
        self.gdrive_waiting = true;
        self.sync_status_err = false;
        self.sync_status_text = "Opening browser for Google Drive sign-in…".into();
        self.gdrive_auth_task = Some(Task::spawn(ctx, async move {
            crate::gdrive::begin_auth(cid, sec).await
        }));
    }

    pub fn cancel_google_drive_auth(&mut self) {
        crate::gdrive::cancel_auth();
        self.gdrive_waiting = false;
        self.gdrive_auth_task = None;
        self.sync_status_text = "Google Drive sign-in cancelled.".into();
    }

    pub fn disconnect_google_drive(&mut self) {
        crate::gdrive::cancel_auth();
        let _ = crate::gdrive::clear_tokens();
        self.gdrive_waiting = false;
        self.gdrive_connected = false;
        self.gdrive_email.clear();
        self.gdrive_session_expired = false;
        self.gdrive_error = None;
        self.settings.sync_gdrive_enabled = false;
        self.settings.sync_gdrive_folder_id.clear();
        self.save_settings_now();
        self.sync_status_err = false;
        self.sync_status_text = "Disconnected from Google Drive.".into();
        self.toast("Google Drive disconnected", false);
    }

    pub fn save_google_drive_secret(&mut self) {
        let s = self.gdrive_secret_input.trim().to_string();
        match crate::gdrive::save_client_secret(&s) {
            Ok(()) => {
                self.gdrive_secret_input.clear();
                self.gdrive_has_secret = crate::gdrive::effective_client_secret().is_some();
                self.toast("Google OAuth client secret saved securely", false);
            }
            Err(e) => self.toast(e, true),
        }
    }

    pub fn clear_google_drive_secret(&mut self) {
        match crate::gdrive::clear_client_secret() {
            Ok(()) => {
                self.gdrive_secret_input.clear();
                self.gdrive_has_secret = crate::gdrive::effective_client_secret().is_some();
                self.toast("Google OAuth client secret cleared", false);
            }
            Err(e) => self.toast(e, true),
        }
    }

    pub fn trigger_cloud_sync(&mut self, ctx: &egui::Context, mode: SyncMode) {
        self.trigger_cloud_sync_impl(ctx, mode, false);
    }

    fn trigger_cloud_sync_impl(&mut self, ctx: &egui::Context, mode: SyncMode, silent: bool) {
        if self.sync_busy { return; }
        // Clear pending flag before spawning so edits made *while* syncing stays dirty for the next cycle.
        self.sync_dirty_ms.store(0, Ordering::Relaxed);
        self.last_auto_sync_ms = now_millis();
        self.sync_silent = silent;
        let snap = crate::sync::build_snapshot(
            &mut self.sync_meta,
            &self.settings,
            &self.playlists,
            &self.favorites,
            &self.follows,
            &self.plays,
            &self.daily_stats,
            &self.history,
            &self.blocked,
            &self.online_meta,
        );
        self.sync_suppress_dirty.store(true, Ordering::Relaxed);
        self.save_sync_meta();
        self.sync_suppress_dirty.store(false, Ordering::Relaxed);
        let gh_enabled = self.settings.sync_github_enabled;
        let gh_token = if gh_enabled { crate::sync::load_github_token() } else { None };
        let gh_gist = self.settings.sync_github_gist_id.clone();
        let cl_enabled = self.settings.sync_cloud_enabled;
        let cl_dir = self.settings.sync_cloud_dir.clone();
        let gd_enabled = self.settings.sync_gdrive_enabled && self.gdrive_connected;
        let gd_cid = self.settings.sync_gdrive_client_id.clone();
        let gd_fname = self.settings.sync_gdrive_folder_name.clone();
        let gd_fid = self.settings.sync_gdrive_folder_id.clone();
        let max_hist = self.settings.history_limit;
        self.sync_busy = true;
        self.sync_status_err = false;
        self.sync_status_text = match mode {
            SyncMode::TwoWay => "Synchronizing (merge)…".into(),
            SyncMode::PushOnly => "Pushing snapshot…".into(),
            SyncMode::PullOnly => "Pulling & merging remote snapshot…".into(),
        };
        self.sync_task = Some(Task::spawn(ctx, async move {
            crate::sync::run_sync(
                snap,
                mode,
                gh_enabled,
                gh_token,
                gh_gist,
                cl_enabled,
                cl_dir,
                gd_enabled,
                gd_cid,
                gd_fname,
                gd_fid,
                max_hist,
            )
            .await
        }));
    }

    pub fn ask_clear_history(&mut self) {
        self.modal = Some(Modal::Confirm {
            title: "Clear history?".into(),
            message: "Remove all recently played entries?".into(),
            confirm_label: "Clear".into(),
            danger: true,
            action: ConfirmAction::ClearHistory,
        });
    }

    pub fn clear_history(&mut self) {
        self.history.clear();
        self.save_key("history", "[]");
        self.toast("History cleared", false);
    }

    pub fn ask_reset_stats(&mut self) {
        self.modal = Some(Modal::Confirm {
            title: "Reset listening stats?".into(),
            message: "Clear all recorded play counts and listening minutes?".into(),
            confirm_label: "Reset".into(),
            danger: true,
            action: ConfirmAction::ResetStats,
        });
    }

    pub fn reset_stats(&mut self) {
        self.load_failed_keys.remove("plays");
        self.load_failed_keys.remove("daily_stats");
        self.load_failed_keys.remove("sync_meta");
        self.plays.clear();
        self.daily_stats.clear();
        self.sync_meta.device_daily.clear();
        self.sync_meta.last_daily_totals.clear();
        self.sync_meta.stats_reset_at = now_millis();
        self.save_plays();
        self.save_daily_stats();
        self.save_sync_meta();
        self.mark_sync_dirty();
        self.refresh_stats_cache();
        self.toast("Listening stats reset", false);
    }

    pub fn ask_reset_settings(&mut self) {
        self.modal = Some(Modal::Confirm {
            title: "Reset settings?".into(),
            message: "Restore all settings to defaults? Library and playlists are kept.".into(),
            confirm_label: "Reset".into(),
            danger: true,
            action: ConfirmAction::ResetSettings,
        });
    }

    pub fn reset_settings(&mut self, ctx: &egui::Context) {
        self.settings = Settings { setup_done: true, ..Settings::default() };
        self.save_settings_now();
        self.apply_settings_effects(ctx);
        self.rebuild_visible_tracks();
        self.toast("Settings restored to defaults", false);
    }

    pub fn refresh_diagnostics(&mut self) {
        self.diag_events = crate::diagnostics::diag_tail(40).unwrap_or_default();
    }

    pub fn check_for_updates(&mut self, ctx: &egui::Context, manual: bool) {
        let shared = self.update_status.clone();
        {
            let mut st = shared.lock();
            st.phase = UpdatePhase::Checking;
            st.message = "Checking GitHub for updates…".into();
        }
        if manual {
            self.toast("Checking for updates…", false);
        }
        let rctx = ctx.clone();
        crate::runtime::fire(async move {
            let res = crate::updater::check_latest().await;
            let mut st = shared.lock();
            match res {
                Ok(Some(rel)) => {
                    st.message = format!("Update available: v{}", rel.version);
                    st.release = Some(rel);
                    st.phase = UpdatePhase::Available;
                }
                Ok(None) => {
                    st.message = format!("Up to date (v{})", crate::updater::APP_VERSION);
                    st.phase = UpdatePhase::UpToDate;
                }
                Err(e) => {
                    st.message = if manual { e } else { format!("Current version: v{}", crate::updater::APP_VERSION) };
                    st.phase = if manual { UpdatePhase::Error(st.message.clone()) } else { UpdatePhase::Idle };
                }
            }
            drop(st);
            rctx.request_repaint();
        });
    }

    pub fn start_update_download(&mut self, ctx: &egui::Context, info: ReleaseInfo) {
        let shared = self.update_status.clone();
        {
            let mut st = shared.lock();
            st.phase = UpdatePhase::Downloading { pct: 0, bytes: 0, total: info.installer_size };
            st.message = format!("Downloading v{} (0%)…", info.version);
        }
        self.toast(format!("Downloading update v{}…", info.version), false);
        let ver = info.version.clone();
        let rctx = ctx.clone();
        crate::runtime::fire(async move {
            let res = crate::updater::download_installer(info, shared.clone()).await;
            let mut st = shared.lock();
            match res {
                Ok(path) => {
                    st.message = format!("v{ver} verified & ready — click Install & restart");
                    st.phase = UpdatePhase::ReadyToInstall(path);
                }
                Err(e) => {
                    st.message = e.clone();
                    st.phase = UpdatePhase::Error(e);
                }
            }
            drop(st);
            rctx.request_repaint();
        });
    }

    pub fn launch_ready_update(&mut self, path: &std::path::Path) {
        {
            let mut st = self.update_status.lock();
            let ver = st.release.as_ref().map(|r| r.version.as_str()).unwrap_or("update");
            st.message = format!("Installing v{ver}… restarting now");
            st.phase = UpdatePhase::Installing;
        }
        self.save_settings_now();
        self.save_playback_state();
        match crate::updater::launch_installer(path) {
            Ok(()) => {
                self.toast("Installer launched — closing to complete update…", false);
                std::process::exit(0);
            }
            Err(e) => {
                let mut st = self.update_status.lock();
                st.phase = UpdatePhase::Error(e.clone());
                st.message = e.clone();
                drop(st);
                self.toast(e, true);
            }
        }
    }

    // ─── Drain backend events & async task completions ──────────────────────────

    fn poll_events_and_tasks(&mut self, ctx: &egui::Context) {
        for (ev, val) in tauri::drain_events() {
            match ev.as_str() {
                "dl" => {
                    if let (Some(id), Some(pct)) = (val.get("id").and_then(|v| v.as_str()), val.get("pct").and_then(|v| v.as_f64())) {
                        let bps = val.get("bps").and_then(|v| v.as_u64());
                        let note = val.get("note").and_then(|v| v.as_str());
                        if let Some(it) = self.dl_items.iter_mut().find(|d| d.id == id) {
                            if matches!(it.status, DlStatus::Running { .. }) {
                                it.status = DlStatus::Running { pct: pct.clamp(0.0, 100.0).round() as u8 };
                                if let Some(b) = bps {
                                    if b > 0 { it.bps = b; }
                                }
                                if let Some(n) = note {
                                    it.status_note = (!n.trim().is_empty()).then(|| n.to_string());
                                }
                            }
                        }
                    }
                }
                "media" => {
                    if let Some(cmd) = val.as_str() {
                        match cmd {
                            "play" if !self.playing => self.toggle_play_pause(ctx),
                            "pause" if self.playing => self.toggle_play_pause(ctx),
                            "toggle" => self.toggle_play_pause(ctx),
                            "next" => self.play_next(ctx, true),
                            "previous" => self.play_prev(ctx),
                            s => {
                                if let Some(rest) = s.strip_prefix("position:") {
                                    if let Ok(p) = rest.parse::<f64>() { self.seek_to(p); }
                                } else if let Some(rest) = s.strip_prefix("seekby:") {
                                    if let Ok(d) = rest.parse::<f64>() { self.seek_to(self.display_position_secs() + d); }
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }

        // Completed downloads
        let finished: Vec<DlFinished> = std::mem::take(&mut *self.dl_done_rx.lock());
        if !finished.is_empty() {
            let mut changed_lib = false;
            for f in finished {
                match f.result {
                    Ok(saved_path) => {
                        if let Some(it) = self.dl_items.iter_mut().find(|d| d.id == f.id) {
                            it.status = DlStatus::Done;
                            it.bps = 0;
                            it.status_note = None;
                        }
                        let canon = crate::library::canon(&saved_path);
                        let old_yt = format!("yt:{}", f.id);
                        let meta = self.online_meta.get(&old_yt).cloned();
                        let lt = LibTrack {
                            path: canon.clone(),
                            title: meta.as_ref().map(|m| m.title.clone()).unwrap_or_else(|| {
                                canon.rsplit(['\\', '/']).next().unwrap_or(&f.id).to_string()
                            }),
                            artist: meta.as_ref().map(|m| m.artist.clone()).unwrap_or_default(),
                            album: meta.as_ref().map(|m| m.album.clone()).unwrap_or_else(|| "Downloads".into()),
                            duration_secs: f.duration_secs
                                .or_else(|| meta.as_ref().map(|m| m.duration_secs))
                                .unwrap_or(0),
                            gain: 1.0,
                            thumbnail: meta.and_then(|m| m.thumbnail),
                            views: None,
                            extra: HashMap::new(),
                        };
                        if !self.track_index.contains_key(&norm_path(&canon)) {
                            self.tracks.push(lt);
                        }
                        for pl in &mut self.playlists {
                            for p in &mut pl.paths {
                                if *p == old_yt { *p = canon.clone(); }
                            }
                        }
                        if let Some(pid) = f.playlist_id {
                            if let Some(pl) = self.playlists.iter_mut().find(|p| p.id == pid) {
                                if !pl.paths.iter().any(|x| norm_path(x) == norm_path(&canon)) {
                                    pl.paths.push(canon.clone());
                                }
                            }
                        }
                        changed_lib = true;
                    }
                    Err(e) => {
                        let is_canceled = e == "canceled";
                        let is_rl = !is_canceled && crate::yt_governor::is_rate_limit_error(&e);
                        let is_policy = !is_rl
                            && !is_canceled
                            && (e.contains("POLICY_BLOCKED")
                                || e.contains("4551")
                                || crate::youtube::is_permanent_unavailable(&e));
                        let display_err = crate::youtube::friendly_yt_error(&e);
                        if let Some(it) = self.dl_items.iter_mut().find(|d| d.id == f.id) {
                            it.bps = 0;
                            if is_canceled {
                                it.status = DlStatus::Cancelled;
                                it.status_note = None;
                            } else if is_rl && it.auto_retries < 2 {
                                it.auto_retries += 1;
                                it.status = DlStatus::Queued;
                                it.status_note = Some(format!("Anti-429 · auto-retry ({}/2)…", it.auto_retries));
                            } else if is_policy {
                                it.status = DlStatus::Blocked(display_err);
                                it.status_note = None;
                            } else {
                                it.status = DlStatus::Failed(display_err);
                                it.status_note = None;
                            }
                        }
                        if is_policy {
                            self.dlblock.insert(f.id, Value::String(e));
                            if let Ok(j) = serde_json::to_string(&self.dlblock) { self.save_key("dlblock", j); }
                        }
                    }
                }
            }
            if changed_lib {
                self.rebuild_track_indices();
                self.rebuild_visible_tracks();
                self.save_library();
                self.save_playlists();
            }
            self.pump_downloads(ctx);
        }
        // Keep the Anti-429 countdown badge fresh and auto-refill slots once cooldown clears.
        let has_queued_dl = self.dl_items.iter().any(|d| d.status == DlStatus::Queued);
        if has_queued_dl || self.dl_drawer_open {
            let gov_cd = crate::yt_governor::snapshot().cooldown_secs;
            if gov_cd > 0 {
                ctx.request_repaint_after(Duration::from_secs(1));
            } else if has_queued_dl {
                self.pump_downloads(ctx);
            }
        }

        // Stream URL resolution
        if let Some(res) = self.stream_task.as_mut().and_then(|t| t.take()) {
            self.stream_task = None;
            self.loading_stream = false;
            if self.audio.stream_request_current(res.token) {
                match res.result {
                    Ok(url) => {
                        let ytid = yt_id_for_path(&res.path).unwrap_or_default();
                        self.consecutive_stream_errors = 0;
                        self.last_play_was_auto = false;
                        if !ytid.is_empty() {
                            self.unavailable_yt.remove(&ytid);
                        }
                        let rr = if !ytid.is_empty() {
                            Some(Arc::new(move || {
                                let app = AppHandle;
                                let yts = app.state::<YtState>();
                                let cfg = app.state::<YtCfg>();
                                if let Some(reason) = crate::youtube::cached_unavailable(yts.inner(), &ytid) {
                                    return Err(reason);
                                }
                                crate::youtube::invalidate_url(yts.inner(), &ytid);
                                // Prefer in-process ANDROID_VR resolver (matches stream::YT_UA)
                                match tauri::async_runtime::block_on(crate::ytnative::stream_url(&ytid)) {
                                    Ok(fresh) => {
                                        crate::youtube::cache_url(yts.inner(), &ytid, fresh.clone());
                                        Ok(fresh)
                                    }
                                    Err(_) => crate::youtube::resolve(yts.inner(), cfg.inner(), &ytid),
                                }
                            }) as Arc<dyn Fn() -> Result<String, String> + Send + Sync>)
                        } else {
                            None
                        };
                        self.current_epoch = self.audio.play_url_current(url, res.gain, rr, res.token);
                        self.playing = true;
                        self.last_audio_poll = Instant::now();
                        self.push_history_entry(&res.path);
                        self.sync_media_controls(true);
                        self.sync_discord_rpc();
                        self.save_playback_state();
                    }
                    Err(e) => {
                        self.pos_tracker.buffering = false;
                        let ytid = yt_id_for_path(&res.path).unwrap_or_default();
                        if !ytid.is_empty() && crate::youtube::is_permanent_unavailable(&e) {
                            self.unavailable_yt.insert(ytid);
                        }
                        let title = self
                            .track_by_path(&res.path)
                            .map(|t| t.display_title().to_string())
                            .unwrap_or_else(|| res.path.clone());
                        let friendly = crate::youtube::friendly_yt_error(&e);
                        self.toast(format!("{title}: {friendly}"), true);
                        // On automatic track advance, skip past at most 3 unavailable tracks
                        // without ever looping back onto already-failed IDs.
                        if self.last_play_was_auto && self.consecutive_stream_errors < 3 && self.order.len() > 1 {
                            self.consecutive_stream_errors += 1;
                            if let Some(next_pos) = self.next_playable_order_pos() {
                                self.order_pos = next_pos;
                                self.start_current(ctx, 0.0);
                            } else {
                                self.last_play_was_auto = false;
                            }
                        } else {
                            self.last_play_was_auto = false;
                        }
                    }
                }
            }
        }

        // Folder scan
        if let Some((scanned_folders, res, full_rescan)) = self.scan_task.as_mut().and_then(|t| t.take()) {
            self.scan_task = None;
            self.scanning = false;
            match res {
                Ok(found) => {
                    let count = found.len();
                    let prev_order: HashMap<String, usize> = self
                        .tracks
                        .iter()
                        .enumerate()
                        .map(|(i, t)| (norm_path(&t.path), i))
                        .collect();
                    if full_rescan {
                        // Preserve online `yt:` tracks and replace local tracks cleanly
                        let online: Vec<LibTrack> = self.tracks.iter().filter(|t| t.is_online()).cloned().collect();
                        self.tracks = found.into_iter().map(LibTrack::from_core).collect();
                        self.tracks.extend(online);
                    } else {
                        for f in &scanned_folders {
                            self.tracks.retain(|t| !in_folder(&t.path, f));
                        }
                        self.tracks.extend(found.into_iter().map(LibTrack::from_core));
                    }
                    preserve_track_order(&mut self.tracks, &prev_order);
                    self.load_failed_keys.remove("library");
                    self.rebuild_track_indices();
                    self.rebuild_visible_tracks();
                    self.rebuild_quick_picks();
                    self.refresh_stats_cache();
                    self.save_library();
                    self.toast(format!("Scan complete ({count} tracks)"), false);
                }
                Err(e) => self.toast(e, true),
            }
        }

        // Lyrics
        if let Some((pkey, res)) = self.lyrics_task.as_mut().and_then(|t| t.take()) {
            self.lyrics_task = None;
            self.lyrics_loading = false;
            if pkey == self.lyrics_for_path {
                match res {
                    Ok(lr) => {
                        self.lyrics_source = lr.source;
                        self.lyrics_lines = parse_lyrics(&lr.content, &lr.format);
                        self.lyrics_status = if self.lyrics_lines.is_empty() {
                            "No lyrics available for this track.".into()
                        } else {
                            String::new()
                        };
                    }
                    Err(e) => {
                        self.lyrics_status = friendly_lyrics_status(&e);
                        self.lyrics_lines.clear();
                    }
                }
            }
        }

        // YouTube search
        if let Some(res) = self.yt_search_task.as_mut().and_then(|t| t.take()) {
            self.yt_search_task = None;
            self.yt_loading = false;
            match res {
                Ok((vids, pls, ch, cached, ms)) => {
                    self.yt_videos = vids;
                    self.yt_playlists = pls;
                    self.yt_channel_hit = ch;
                    self.yt_search_meta = if cached {
                        "cached".to_string()
                    } else if ms >= 1000 {
                        format!("{:.1} s", ms as f32 / 1000.0)
                    } else {
                        format!("{ms} ms")
                    };
                }
                Err(e) => self.yt_error = Some(crate::youtube::friendly_yt_error(&e)),
            }
        }

        // YouTube feed
        if let Some(res) = self.yt_feed_task.as_mut().and_then(|t| t.take()) {
            self.yt_feed_task = None;
            self.yt_loading = false;
            self.yt_feed_loaded = true;
            match res {
                Ok(secs) => self.yt_feed_sections = secs,
                Err(e) => self.yt_error = Some(e),
            }
        }

        // YouTube channel
        if let Some(res) = self.yt_channel_task.as_mut().and_then(|t| t.take()) {
            self.yt_channel_task = None;
            self.yt_loading = false;
            match res {
                Ok(vids) => self.yt_channel_videos = vids,
                Err(e) => self.yt_error = Some(e),
            }
        }

        // YouTube playlist detail modal
        if let Some(res) = self.pl_detail_task.as_mut().and_then(|t| t.take()) {
            self.pl_detail_task = None;
            if let Some(Modal::PlaylistDetail(st)) = &mut self.modal {
                st.loading = false;
                match res {
                    Ok(imp) => st.tracks = imp.tracks,
                    Err(e) => st.error = Some(e),
                }
            }
        }

        // Import task
        if let Some(res) = self.import_task.as_mut().and_then(|t| t.take()) {
            self.import_task = None;
            match res {
                Ok(imp) => {
                    let count = imp.tracks.len();
                    let mut paths = Vec::with_capacity(count);
                    for t in &imp.tracks {
                        self.add_online_to_library(t, false);
                        paths.push(format!("yt:{}", t.id));
                    }
                    let target_pl_id = if imp.is_playlist {
                        let name = if imp.req.custom_name.trim().is_empty() { imp.title.clone() } else { imp.req.custom_name.trim().to_string() };
                        let pl = Playlist {
                            id: uuid::Uuid::new_v4().to_string(),
                            name: name.clone(),
                            paths: paths.clone(),
                            source_url: Some(imp.req.url.clone()),
                            cover_mode: "first".into(),
                            ..Default::default()
                        };
                        let pid = pl.id.clone();
                        self.playlists.push(pl);
                        self.save_playlists();
                        if imp.req.follow {
                            let known: Vec<String> = imp.tracks.iter().map(|t| t.id.clone()).collect();
                            self.follows.push(FollowEntry {
                                id: uuid::Uuid::new_v4().to_string(),
                                url: imp.req.url.clone(),
                                title: name,
                                playlist_id: pid.clone(),
                                auto_download: imp.req.auto_download_follow,
                                enabled: true,
                                last_checked: now_millis(),
                                known_ids: known,
                                extra: HashMap::new(),
                            });
                            if let Ok(j) = serde_json::to_string(&self.follows) { self.save_key("follows", j); }
                        }
                        self.view = MainView::Playlist(pid.clone());
                        Some(pid)
                    } else if let Some(pid) = imp.req.target_playlist_id.clone() {
                        for p in &paths { self.add_track_to_playlist(&pid, p); }
                        Some(pid)
                    } else {
                        None
                    };
                    if imp.req.save_local {
                        for t in imp.tracks {
                            self.queue_download(ctx, t.id, t.title, t.artist, target_pl_id.clone());
                        }
                    }
                    self.rebuild_visible_tracks();
                    self.modal = None;
                    self.toast(format!("Imported {count} track(s)"), false);
                }
                Err(e) => {
                    if let Some(Modal::Import(st)) = &mut self.modal {
                        st.busy = false;
                        st.error = true;
                        st.status = Some(e);
                    } else {
                        self.toast(e, true);
                    }
                }
            }
        }

        // Follow check task
        if let Some((pid, res)) = self.follow_task.as_mut().and_then(|t| t.take()) {
            self.follow_task = None;
            match res {
                Ok(imp) => {
                    let mut added = 0usize;
                    let auto_dl = self.follows.iter().find(|f| f.playlist_id == pid).map(|f| f.auto_download).unwrap_or(false);
                    for t in imp.tracks {
                        let yt_key = format!("yt:{}", t.id);
                        let exists = self.playlists.iter().find(|p| p.id == pid).map(|pl| {
                            pl.paths.iter().any(|p| p == &yt_key || yt_id_for_path(p).as_deref() == Some(t.id.as_str()))
                        }).unwrap_or(true);
                        if !exists {
                            self.add_online_to_library(&t, false);
                            if let Some(pl) = self.playlists.iter_mut().find(|p| p.id == pid) {
                                pl.paths.push(yt_key);
                            }
                            if auto_dl {
                                self.queue_download(ctx, t.id, t.title, t.artist, Some(pid.clone()));
                            }
                            added += 1;
                        }
                    }
                    if let Some(fol) = self.follows.iter_mut().find(|f| f.playlist_id == pid) {
                        fol.last_checked = now_millis();
                    }
                    if added > 0 {
                        self.save_playlists();
                        self.rebuild_visible_tracks();
                        self.toast(format!("Added {added} new track(s) from followed playlist"), false);
                    } else {
                        self.toast("Followed playlist is already up to date", false);
                    }
                    if let Ok(j) = serde_json::to_string(&self.follows) { self.save_key("follows", j); }
                }
                Err(e) => self.toast(format!("Follow check failed: {e}"), true),
            }
        }

        // Duplicates scan & deletion
        if let Some(res) = self.dup_task.as_mut().and_then(|t| t.take()) {
            self.dup_task = None;
            if let Some(Modal::Duplicates(st)) = &mut self.modal {
                st.loading = false;
                match res {
                    Ok(groups) => {
                        st.keep_idx = vec![0; groups.len()];
                        st.groups = groups;
                    }
                    Err(e) => st.error = Some(e),
                }
            }
        }
        if let Some(res) = self.dup_del_task.as_mut().and_then(|t| t.take()) {
            self.dup_del_task = None;
            match res {
                Ok(results) => {
                    self.toast(format!("Duplicate cleanup finished ({} processed)", results.len()), false);
                    self.rescan_all_sources(ctx);
                }
                Err(e) => self.toast(format!("Cleanup error: {e}"), true),
            }
        }
        if let Some(groups) = self.smart_dup_task.as_mut().and_then(|t| t.take()) {
            self.smart_dup_task = None;
            if let Some(Modal::Duplicates(st)) = &mut self.modal {
                st.smart_loading = false;
                st.smart_scanned = true;
                st.smart_progress = None;
                st.smart_groups = groups;
            }
        }

        // Alternative source picker
        if let Some((spath, res)) = self.alt_task.as_mut().and_then(|t| t.take()) {
            self.alt_task = None;
            if let Some(Modal::AlternativePicker(st)) = &mut self.modal {
                if st.source_path == spath {
                    st.loading = false;
                    match res {
                        Ok(cands) => st.candidates = cands,
                        Err(e) => st.error = Some(e),
                    }
                }
            }
        }

        // Dependencies / browsers / RPC / folder sizes / LAN share
        if let Some(res) = self.dep_task.as_mut().and_then(|t| t.take()) {
            self.dep_task = None;
            self.dep_loading = false;
            match res {
                Ok(rep) => self.dep_report = Some(rep),
                Err(e) => self.toast(format!("Dependencies: {e}"), true),
            }
        }
        if let Some(b) = self.browser_task.as_mut().and_then(|t| t.take()) {
            self.browser_task = None;
            self.detected_browsers = b;
        }
        if let Some(res) = self.rpc_probe_task.as_mut().and_then(|t| t.take()) {
            self.rpc_probe_task = None;
            self.rpc_status_text = match res {
                Ok(list) if list.is_empty() => "No running Discord client found.".into(),
                Ok(list) => format!("Found {} Discord IPC pipe(s).", list.len()),
                Err(e) => format!("RPC error: {e}"),
            };
        }
        if let Some(sz) = self.sizes_task.as_mut().and_then(|t| t.take()) {
            self.sizes_task = None;
            self.folder_sizes = sz;
        }
        if let Some(res) = self.share_task.as_mut().and_then(|t| t.take()) {
            self.share_task = None;
            match res {
                Ok(st) => self.share_status = Some(st),
                Err(e) => self.toast(format!("LAN share: {e}"), true),
            }
        }
        if let Some(res) = self.sync_test_task.as_mut().and_then(|t| t.take()) {
            self.sync_test_task = None;
            self.sync_busy = false;
            match res {
                Ok(msg) => {
                    self.sync_status_err = false;
                    self.sync_status_text = msg.clone();
                    self.toast(msg, false);
                }
                Err(e) => {
                    let clean = crate::sync::redact_secrets(&e);
                    self.sync_status_err = true;
                    self.sync_status_text = clean.clone();
                    self.toast(clean, true);
                }
            }
        }
        if let Some(res) = self.gdrive_auth_task.as_mut().and_then(|t| t.take()) {
            self.gdrive_auth_task = None;
            if let Err(e) = res {
                self.gdrive_waiting = false;
                self.gdrive_error = Some(e.clone());
                self.sync_status_err = true;
                self.sync_status_text = e.clone();
                self.toast(e, true);
            }
        }
        if self.gdrive_waiting {
            match crate::gdrive::poll_auth() {
                crate::gdrive::GoogleAuthPoll::Waiting => {
                    ctx.request_repaint_after(Duration::from_millis(350));
                }
                crate::gdrive::GoogleAuthPoll::Idle => {
                    self.gdrive_waiting = false;
                }
                crate::gdrive::GoogleAuthPoll::Ready(tokens) => {
                    self.gdrive_waiting = false;
                    self.gdrive_connected = true;
                    self.gdrive_email = tokens.email;
                    self.gdrive_session_expired = false;
                    self.gdrive_error = None;
                    self.gdrive_secret_input.clear();
                    self.gdrive_has_secret = crate::gdrive::effective_client_secret().is_some();
                    self.settings.sync_gdrive_enabled = true;
                    self.settings.sync_auto = true;
                    self.save_settings_now();
                    self.toast("Google Drive connected — syncing…", false);
                    self.trigger_cloud_sync_impl(ctx, SyncMode::TwoWay, false);
                }
                crate::gdrive::GoogleAuthPoll::Failed(err) => {
                    self.gdrive_waiting = false;
                    self.gdrive_error = Some(err.clone());
                    self.sync_status_err = true;
                    self.sync_status_text = err.clone();
                    self.toast(err, true);
                }
            }
        }
        if let Some(out) = self.sync_task.as_mut().and_then(|t| t.take()) {
            self.sync_task = None;
            self.sync_busy = false;
            let was_silent = self.sync_silent;
            self.sync_silent = false;
            let ok = out.all_ok();
            let summary = crate::sync::redact_secrets(&out.summary());
            if let Some(new_id) = out.new_gist_id {
                self.settings.sync_github_gist_id = new_id;
            }
            if let Some(new_fid) = out.new_gdrive_folder_id {
                self.settings.sync_gdrive_folder_id = new_fid;
            }
            if out.gdrive_session_expired {
                self.gdrive_session_expired = true;
            } else if out.outcomes.iter().any(|o| o.target == "Google Drive" && o.ok) {
                self.gdrive_session_expired = false;
                self.gdrive_error = None;
                if self.gdrive_email.is_empty() {
                    self.gdrive_email = crate::gdrive::connected_email().unwrap_or_default();
                }
            }
            // Suppress dirty re-marking while persisting the merged snapshot locally,
            // preserving any dirty flag raised by user actions that happened mid-flight.
            self.sync_suppress_dirty.store(true, Ordering::Relaxed);
            if out.apply_remote && out.outcomes.iter().any(|o| o.ok) {
                // Re-merge against live state so plays/favorites/edits during the async network call are never lost.
                let live_local = crate::sync::build_snapshot(
                    &mut self.sync_meta,
                    &self.settings,
                    &self.playlists,
                    &self.favorites,
                    &self.follows,
                    &self.plays,
                    &self.daily_stats,
                    &self.history,
                    &self.blocked,
                    &self.online_meta,
                );
                let snap = crate::sync::merge_snapshots(&live_local, &out.merged, self.settings.history_limit);
                let (new_set, changed_set) = crate::sync::apply_portable_settings(
                    &self.settings,
                    &snap.settings,
                    snap.settings_updated_at,
                );
                self.settings = new_set;
                self.playlists = snap.playlists;
                self.favorites = snap.favorites;
                self.follows = snap.follows;
                self.plays = snap.plays;
                self.daily_stats = snap.daily_stats;
                self.history = snap.history;
                self.blocked = snap.blocked.into_iter().collect();
                self.online_meta = snap.online;
                self.sync_meta.device_daily = snap.device_daily;
                self.sync_meta.last_daily_totals = self.daily_stats.clone();
                self.sync_meta.stats_reset_at = snap.stats_reset_at;
                self.save_playlists();
                self.save_favorites();
                self.save_plays();
                self.save_daily_stats();
                self.save_history();
                if let Ok(j) = serde_json::to_string(&self.follows) { self.save_key("follows", j); }
                if let Ok(j) = serde_json::to_string(&self.blocked.iter().collect::<Vec<_>>()) { self.save_key("blocked", j); }
                self.save_online_meta();
                if changed_set {
                    self.apply_settings_effects(ctx);
                }
                self.rebuild_visible_tracks();
                self.rebuild_quick_picks();
                self.refresh_stats_cache();
            }
            if ok {
                self.settings.sync_last_at = out.synced_at;
                self.sync_meta.last_sync_at = out.synced_at;
            } else {
                // Retry automatically after backoff on transient network/cloud lock failure.
                self.mark_sync_dirty();
            }
            self.sync_meta.last_summary = summary.clone();
            self.save_settings_now();
            self.save_sync_meta();
            self.sync_suppress_dirty.store(false, Ordering::Relaxed);
            self.sync_status_err = !ok;
            self.sync_status_text = summary.clone();
            if !ok {
                let _ = crate::diagnostics::record("warn", "sync", "cloud-sync", &summary);
            }
            if !was_silent {
                self.toast(summary, !ok);
            }
        }

        // Debounced settings persistence
        if let Some(dirty_at) = self.last_settings_dirty {
            if dirty_at.elapsed() >= Duration::from_millis(350) {
                self.save_settings_now();
            } else {
                ctx.request_repaint_after(Duration::from_millis(200));
            }
        }

        // Debounced background auto-sync after local stats / favorites / playlists / settings change
        if self.settings.sync_auto
            && self.has_configured_sync_backend()
            && !self.sync_busy
            && (tauri::test_home().is_none() || std::env::var_os("MUSIC_PLAYER_TEST_AUTOSYNC").is_some())
        {
            let dirty_ms = self.sync_dirty_ms.load(Ordering::Relaxed);
            if dirty_ms > 0 {
                let now_ms = now_millis();
                let debounce_ms: u64 = 35_000;
                let cooldown_ms: u64 = if self.sync_status_err { 300_000 } else { 60_000 };
                let wait_dirty = (dirty_ms + debounce_ms).saturating_sub(now_ms);
                let wait_cool = (self.last_auto_sync_ms + cooldown_ms).saturating_sub(now_ms);
                let wait_ms = wait_dirty.max(wait_cool);
                if wait_ms == 0 {
                    self.trigger_cloud_sync_impl(ctx, SyncMode::TwoWay, true);
                } else {
                    ctx.request_repaint_after(Duration::from_millis(wait_ms.min(60_000)));
                }
            }
        }

        // Expire toasts (only schedule repaint if a toast is actually visible!)
        let now = Instant::now();
        self.toasts.retain(|t| t.expires_at > now);
        if let Some(next_exp) = self.toasts.iter().map(|t| t.expires_at).min() {
            ctx.request_repaint_after(next_exp.saturating_duration_since(now) + Duration::from_millis(50));
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let mut toggle_play = false;
        let mut focus_search = false;
        let mut toggle_mute = false;
        let mut seek_delta = 0.0f64;
        let mut vol_delta = 0.0f32;
        ctx.input_mut(|i| {
            if i.consume_key(egui::Modifiers::NONE, egui::Key::Space) { toggle_play = true; }
            if i.consume_key(egui::Modifiers::COMMAND, egui::Key::F) || i.consume_key(egui::Modifiers::NONE, egui::Key::Slash) {
                focus_search = true;
            }
            if i.consume_key(egui::Modifiers::NONE, egui::Key::M) { toggle_mute = true; }
            if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft) { seek_delta = -5.0; }
            if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight) { seek_delta = 5.0; }
            if i.consume_key(egui::Modifiers::SHIFT, egui::Key::ArrowLeft) { seek_delta = -15.0; }
            if i.consume_key(egui::Modifiers::SHIFT, egui::Key::ArrowRight) { seek_delta = 15.0; }
            if i.consume_key(egui::Modifiers::COMMAND, egui::Key::ArrowUp) { vol_delta = 5.0; }
            if i.consume_key(egui::Modifiers::COMMAND, egui::Key::ArrowDown) { vol_delta = -5.0; }
        });
        if toggle_play && self.modal.is_none() { self.toggle_play_pause(ctx); }
        if focus_search && self.modal.is_none() { self.focus_search = true; }
        if toggle_mute && self.modal.is_none() { self.toggle_mute(); }
        if seek_delta != 0.0 && self.modal.is_none() { self.seek_to(self.display_position_secs() + seek_delta); }
        if vol_delta != 0.0 && self.modal.is_none() {
            self.set_volume(self.volume + vol_delta, true);
            self.save_settings_debounced();
        }
    }

    fn show_toasts(&self, ctx: &egui::Context, p: &Palette) {
        if self.toasts.is_empty() { return; }
        let screen = ctx.content_rect();
        let mut y = screen.bottom() - 104.0;
        let opaque_bg = Color32::from_rgb(p.bg1.r(), p.bg1.g(), p.bg1.b());
        let max_toast_w = (screen.width() - 40.0).max(160.0);
        // Order::Middle places toasts strictly BEHIND modals (`Order::Foreground`)!
        for (i, t) in self.toasts.iter().rev().enumerate() {
            let font = egui::FontId::proportional(12.5);
            let g = ctx.fonts_mut(|f| f.layout_no_wrap(t.text.clone(), font.clone(), p.tx1));
            let w = (g.size().x + 28.0).clamp(120.0, max_toast_w);
            let h = 34.0;
            y -= h + 6.0;
            let pos = Pos2::new(screen.center().x - w * 0.5, y);
            egui::Area::new(egui::Id::unique(("mp-toast", i)))
                .order(egui::Order::Middle)
                .interactable(false)
                .fixed_pos(pos)
                .show(ctx, |ui| {
                    let _no_shadow = crate::widgets::suppress_text_shadow();
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), egui::Sense::hover());
                    let bd = if t.error { p.bad } else { p.border_strong };
                    ui.painter().rect_filled(rect, CornerRadius::same(9), opaque_bg);
                    ui.painter().rect_stroke(rect, CornerRadius::same(9), Stroke::new(1.0, bd), egui::StrokeKind::Inside);
                    let fitted = crate::widgets::elide(ui, &t.text, &font, (w - 24.0).max(60.0));
                    crate::widgets::paint_text_crisp(
                        ui.painter(),
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        &fitted,
                        font,
                        if t.error { p.bad } else { p.tx1 },
                    );
                });
        }
    }
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.palette_current.bg0.to_normalized_gamma_f32()
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if !self.first_frame_done {
            self.first_frame_done = true;
            let _ = crate::diagnostics::record(
                "info",
                "startup",
                "first-frame",
                &format!(
                    "Native UI ready in {} ms ({} tracks, {} playlists)",
                    self.started.elapsed().as_millis(),
                    self.tracks.len(),
                    self.playlists.len()
                ),
            );
        }

        // Check completed texture decodes & recompute dynamic artwork palette if new cover arrived
        if let Some((key, rgba)) = self.textures.begin_frame(&ctx) {
            if self.settings.artwork_theme && key != self.last_palette_key {
                self.last_palette_key = key;
                self.dynamic_palette = theme::palette_from_pixels(
                    &rgba,
                    true,
                    &self.settings.bg_text_mode,
                    self.settings.bg_dim,
                );
                self.start_palette_transition();
            }
        }

        self.poll_events_and_tasks(&ctx);
        self.poll_audio(&ctx);
        self.handle_shortcuts(&ctx);

        // Request static CPU pre-blurred background (if artworkTheme or custom wallpaper active)
        let bd_src = self.active_backdrop_source();
        let bd_tex = self.textures.backdrop(&ctx, bd_src.as_deref(), self.settings.bg_blur);
        if bd_src.is_none() && self.palette_to.has_backdrop {
            self.start_palette_transition();
        }
        let p = self.tick_palette(&ctx);
        widgets::set_text_shadow_for_palette(&p);

        // Paint static pre-blurred wallpaper once onto background layer (0% GPU blur shader cost!)
        let screen = ctx.content_rect();
        let bg_painter = ctx.layer_painter(egui::LayerId::background());
        bg_painter.rect_filled(screen, CornerRadius::ZERO, p.bg0);
        if let Some(tex_id) = bd_tex {
            // Subtle cover crop (`1.12x`) so blurred edges stay seamless
            let uv = Rect::from_min_max(Pos2::new(0.06, 0.06), Pos2::new(0.94, 0.94));
            bg_painter.image(tex_id, screen, uv, Color32::WHITE);
            // Keep bright/light covers vibrant instead of turning muddy grey under default dim
            let dim_scale = if p.light_surface { 0.62 } else { 1.0 };
            let dim_alpha = ((self.settings.bg_dim.min(90) as f32 / 100.0) * dim_scale * 255.0).round() as u8;
            if dim_alpha > 0 {
                bg_painter.rect_filled(screen, CornerRadius::ZERO, Color32::from_black_alpha(dim_alpha));
            }
            widgets::update_backdrop_sampler(
                self.textures.last_sample(),
                screen,
                dim_alpha,
                p.panel_fill(),
                p.light_surface,
            );
        } else {
            widgets::clear_backdrop_sampler();
        }

        // Order matters! Top & Bottom panels are attached FIRST so they ALWAYS span 100% width
        // even when the Sidebar, Now Playing drawer, or Downloads drawer is open!
        views::topbar::show(self, ui, &p);
        views::player_bar::show(self, ui, &p);
        views::sidebar::show(self, ui, &p);
        views::drawers::show_downloads(self, ui, &p);
        views::drawers::show_now_playing(self, ui, &p);

        // Main central rounded panel
        let cr = CornerRadius::same(p.radius.round() as u8);
        let left_m = if self.settings.ui_playlists && self.settings.ui_layout != "focus" { 4 } else { 8 };
        let right_m = if self.settings.ui_np_open || self.dl_drawer_open { 4 } else { 8 };
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(Color32::TRANSPARENT).inner_margin(egui::Margin {
                left: left_m,
                right: right_m,
                top: 8,
                bottom: 8,
            }))
            .show(ui, |ui| {
                egui::Frame::new()
                    .fill(p.panel_fill())
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(cr)
                    .inner_margin(egui::Margin::symmetric(14, 12))
                    .show(ui, |ui| {
                        ui.set_min_size(ui.available_size());
                        views::library::show_search_bar(self, ui, &p);
                        ui.add_space(10.0);
                        match self.view {
                            MainView::Library | MainView::Source(_) | MainView::Playlist(_) => {
                                views::library::show_library(self, ui, &p);
                            }
                            MainView::History => views::library::show_history(self, ui, &p),
                            MainView::Stats => views::stats::show(self, ui, &p),
                            MainView::YouTubeFeed | MainView::YouTubeSearch | MainView::YouTubeChannel => {
                                views::youtube::show(self, ui, &p);
                            }
                        }
                    });
            });

        // Toasts live at Order::Middle (BEHIND modal backdrop blur/dim at Order::Foreground!)
        self.show_toasts(&ctx, &p);
        views::modals::show(self, &ctx, &p);

        // Optional automated screenshot capture for visual verification (`MUSIC_PLAYER_SHOT=<path>`)
        if let Some(shot_path) = self.shot_requested.clone() {
            let min_ms: u64 = std::env::var("MUSIC_PLAYER_SHOT_DELAY_MS")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(900);
            let max_ms: u64 = min_ms.max(8500);
            let elapsed = self.started.elapsed().as_millis() as u64;
            let async_busy = self.yt_loading || self.dep_loading;
            let ready = (elapsed >= min_ms && !async_busy) || elapsed >= max_ms;
            if ready {
                // Wait 2 extra settle frames after async finishes so thumbnails upload
                self.shot_frames_waited = self.shot_frames_waited.saturating_add(1);
                if self.shot_frames_waited >= 6 {
                    let exit_after = std::env::var_os("MUSIC_PLAYER_SHOT_EXIT").is_some();
                    let c2 = ctx.clone();
                    let sp = shot_path.clone();
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
                        egui::ScreenshotCallback::new(move |image| {
                            let w = image.size[0] as u32;
                            let h = image.size[1] as u32;
                            let raw: Vec<u8> = image.pixels.iter().flat_map(|c| [c.r(), c.g(), c.b(), c.a()]).collect();
                            if let Some(buf) = image::RgbaImage::from_raw(w, h, raw) {
                                let _ = buf.save(&sp);
                            }
                            if exit_after {
                                c2.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                        }),
                    ));
                    self.shot_requested = None;
                } else {
                    ctx.request_repaint_after(Duration::from_millis(160));
                }
            } else {
                ctx.request_repaint_after(Duration::from_millis(180));
            }
        }

        // STRICTLY EVENT-DRIVEN REPAINT SCHEDULER:
        // - Paused / idle / minimized (not playing): 0 scheduled repaints -> 0.0% GPU & 0.0% CPU!
        // - Actively playing & minimized: 1 Hz timer (auto-next/SMTC/RPC only, zero visual churn).
        // - Actively playing & visible: 4 Hz (250 ms) smooth seekbar/timestamp/lyrics updates.
        if self.playing {
            let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
            let interval = if minimized {
                Duration::from_millis(1000)
            } else if self.seek_preview.is_some() {
                Duration::from_millis(50)
            } else {
                Duration::from_millis(250)
            };
            ctx.request_repaint_after(interval);
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.flush_play_stat_time();
        self.sync_meta.absorb_local_daily(&self.daily_stats);
        self.audio.stop();

        // Fast synchronous Cloud Folder merge+write on exit (<20 ms local disk, zero network block)
        // so OneDrive/Drive/Dropbox/Syncthing carries the latest listening stats immediately.
        if self.settings.sync_auto
            && self.settings.sync_cloud_enabled
            && !self.settings.sync_cloud_dir.trim().is_empty()
        {
            let cloud_dir = PathBuf::from(self.settings.sync_cloud_dir.trim());
            let target_file = cloud_dir.join(crate::sync::SYNC_FILENAME);
            if self.is_sync_dirty() || !target_file.exists() {
                let snap = crate::sync::build_snapshot(
                    &mut self.sync_meta,
                    &self.settings,
                    &self.playlists,
                    &self.favorites,
                    &self.follows,
                    &self.plays,
                    &self.daily_stats,
                    &self.history,
                    &self.blocked,
                    &self.online_meta,
                );
                if let Ok((merged, bytes)) =
                    crate::sync::sync_cloud_folder_now(&cloud_dir, snap, self.settings.history_limit)
                {
                    let ts = now_millis();
                    self.plays = merged.plays;
                    self.daily_stats = merged.daily_stats;
                    self.sync_meta.device_daily = merged.device_daily;
                    self.sync_meta.last_daily_totals = self.daily_stats.clone();
                    self.sync_meta.stats_reset_at = merged.stats_reset_at;
                    self.sync_meta.last_sync_at = ts;
                    self.sync_meta.last_summary = format!("Cloud folder: OK ({} KB)", (bytes / 1024).max(1));
                    self.settings.sync_last_at = ts;
                }
            }
        }

        // Synchronous atomic flush ensures settings, playback position, favorites, history, and
        // listening stats are guaranteed durable on disk even on immediate exit (never overwriting
        // files that failed to load on startup).
        if let Ok(dir) = tauri::data_dir() {
            if let Ok(j) = serde_json::to_string(&self.settings) {
                let _ = crate::store::save_key_sync(&dir, "settings", &j);
            }
            let idx = self.order.get(self.order_pos).copied().unwrap_or(0);
            let pb = PlaybackSaved {
                index: idx,
                position: self.display_position_secs().floor(),
                shuffle: self.shuffle,
            };
            if let Ok(j) = serde_json::to_string(&pb) {
                let _ = crate::store::save_key_sync(&dir, "playback", &j);
            }
            if let Ok(j) = serde_json::to_string(&self.queue) {
                let _ = crate::store::save_key_sync(&dir, "playbackq", &j);
            }
            if !(self.load_failed_keys.contains("plays") && self.plays.is_empty()) {
                if let Ok(j) = serde_json::to_string(&self.plays) {
                    let _ = crate::store::save_key_sync(&dir, "plays", &j);
                }
            }
            if !(self.load_failed_keys.contains("daily_stats") && self.daily_stats.is_empty()) {
                if let Ok(j) = serde_json::to_string(&self.daily_stats) {
                    let _ = crate::store::save_key_sync(&dir, "daily_stats", &j);
                }
            }
            if !(self.load_failed_keys.contains("history") && self.history.is_empty()) {
                if let Ok(j) = serde_json::to_string(&self.history) {
                    let _ = crate::store::save_key_sync(&dir, "history", &j);
                }
            }
            if !(self.load_failed_keys.contains("favorites") && self.favorites.total_unique_count() == 0) {
                if let Ok(j) = serde_json::to_string(&self.favorites) {
                    let _ = crate::store::save_key_sync(&dir, "favorites", &j);
                }
            }
            if !(self.load_failed_keys.contains("sync_meta")
                && self.sync_meta.device_daily.is_empty()
                && self.sync_meta.last_sync_at == 0)
            {
                if let Ok(j) = serde_json::to_string(&self.sync_meta) {
                    let _ = crate::store::save_key_sync(&dir, "sync_meta", &j);
                }
            }
        }
    }
}

fn matches_query(t: &LibTrack, q: &str) -> bool {
    if q.is_empty() { return true; }
    t.title.to_lowercase().contains(q)
        || t.artist.to_lowercase().contains(q)
        || t.album.to_lowercase().contains(q)
}

fn parse_or_default<T: serde::de::DeserializeOwned + Default>(raw: &str) -> T {
    if raw.trim().is_empty() {
        T::default()
    } else {
        serde_json::from_str(raw).unwrap_or_default()
    }
}

/// Resolve a YouTube stream URL using the same fast, UA-matching order as the core backend:
/// 1. Fresh positive cache
/// 2. Fresh negative cache (instant return, 0 yt-dlp spawns, 0 log spam)
/// 3. In-process `ytnative::stream_url` (`ANDROID_VR` — matches `stream::YT_UA`, prevents 403s)
/// 4. `yt-dlp` fallback (handles region locks where `gl=US` fails and user browser cookies).
async fn resolve_native_stream(
    yts: &YtState,
    cfg: &YtCfg,
    id: &str,
) -> Result<String, String> {
    if let Some(u) = crate::youtube::cached_url(yts, id) {
        return Ok(u);
    }
    if let Some(reason) = crate::youtube::cached_unavailable(yts, id) {
        return Err(reason);
    }
    match crate::ytnative::stream_url(id).await {
        Ok(u) => {
            crate::youtube::cache_url(yts, id, u.clone());
            Ok(u)
        }
        Err(native_err) => {
            match crate::youtube::resolve_async(yts, cfg, id).await {
                Ok(u) => Ok(u),
                Err(dlp_err) => {
                    if crate::youtube::is_permanent_unavailable(&dlp_err) {
                        Err(dlp_err)
                    } else if crate::youtube::is_permanent_unavailable(&native_err) {
                        crate::youtube::cache_unavailable(yts, id, native_err.clone());
                        Err(native_err)
                    } else {
                        Err(dlp_err)
                    }
                }
            }
        }
    }
}

/// Convert raw lyrics lookup failures into calm, human-friendly empty-state copy
/// so missing lyrics never surface as raw HTTP/URL error dumps in the Now Playing drawer.
fn friendly_lyrics_status(err: &str) -> String {
    let l = err.to_ascii_lowercase();
    if l.contains("instrumental") {
        return "Instrumental track — no lyrics available.".into();
    }
    if l.contains("timed out")
        || l.contains("timeout")
        || l.contains("dns")
        || l.contains("failed to connect")
        || l.contains("network is unreachable")
        || l.contains("offline")
    {
        return "Lyrics unavailable offline — check your connection and try again.".into();
    }
    "No lyrics available for this track.".into()
}

/// Keep previously ordered tracks (including custom drag-and-drop ranks) in their exact
/// relative sequence after a library rescan, appending newly discovered files at the end.
fn preserve_track_order(tracks: &mut [LibTrack], prev_order: &HashMap<String, usize>) {
    if prev_order.is_empty() {
        return;
    }
    tracks.sort_by_key(|t| prev_order.get(&norm_path(&t.path)).copied().unwrap_or(usize::MAX));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_track(path: &str) -> LibTrack {
        LibTrack {
            path: path.into(),
            title: path.into(),
            artist: String::new(),
            album: String::new(),
            duration_secs: 180,
            gain: 1.0,
            thumbnail: None,
            views: None,
            extra: Default::default(),
        }
    }

    #[test]
    fn preserve_track_order_keeps_dragged_ranks_and_appends_new_files() {
        let prev = HashMap::from([
            (norm_path("C:\\m\\c.mp3"), 0usize),
            (norm_path("C:\\m\\a.mp3"), 1usize),
            (norm_path("C:\\m\\b.mp3"), 2usize),
        ]);
        let mut rescanned = vec![
            mk_track("C:\\m\\a.mp3"),
            mk_track("C:\\m\\b.mp3"),
            mk_track("C:\\m\\c.mp3"),
            mk_track("C:\\m\\d.mp3"),
        ];
        preserve_track_order(&mut rescanned, &prev);
        let paths: Vec<&str> = rescanned.iter().map(|t| t.path.as_str()).collect();
        assert_eq!(paths, vec!["C:\\m\\c.mp3", "C:\\m\\a.mp3", "C:\\m\\b.mp3", "C:\\m\\d.mp3"]);
    }
}
