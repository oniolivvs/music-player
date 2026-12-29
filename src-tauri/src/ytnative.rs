//! Native YouTube backend — rustypipe (Innertube client, the NewPipe approach)
//! + pooled keep-alive async `reqwest` (gzip/brotli, IP-family-pinned CDN) +
//! parallel byte-range `.m4a` downloader + adaptive anti-429 governor.
//!
//! No `yt-dlp` or `ffmpeg` subprocess needed on the fast path, eliminating
//! PyInstaller cold starts, extra watch-page hits, and lossy MP3 re-encoding.
//! Every function mirrors the shape of its `yt-dlp` twin in `youtube.rs`
//! (`OnlineTrack` / `PlaylistHit` / `PlaylistImport` / `Channel`).

use crate::yt_governor::{
    self, is_bot_check_error, is_rate_limit_error, is_rate_limit_status, jitter_ms, norm_query_key,
    parse_retry_after_secs, sleep_async, Lane, SingleFlight, TtlCache, CDN_CHUNK_BYTES,
};
use crate::youtube::{Channel, DlState, OnlineTrack, PlaylistHit, PlaylistImport};
use rustypipe::client::RustyPipe;
use rustypipe::model::{ChannelItem, PlaylistItem, VideoItem, YouTubeItem};
use rustypipe::param::search_filter::{ItemType, SearchFilter};
use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::Emitter;

static STORAGE: OnceLock<PathBuf> = OnceLock::new();
static RP: OnceLock<RustyPipe> = OnceLock::new();

const SEARCH_CACHE_TTL: Duration = Duration::from_secs(10 * 60);
const BROWSE_CACHE_TTL: Duration = Duration::from_secs(5 * 60);
const PLAYER_CACHE_TTL: Duration = Duration::from_secs(20 * 60);
const VISITOR_RAM_TTL: Duration = Duration::from_secs(3 * 3600);
const VISITOR_DISK_TTL_SECS: u64 = 2 * 3600;

/// Unified search payload returned from a single unfiltered Innertube request
/// (plus at most 1 filtered playlist query when playlists are wanted and absent
/// from page 1) — eliminates 3× duplicate requests & multi-page continuation storms.
#[derive(Clone, Debug, Default)]
pub struct SearchBundle {
    pub videos: Vec<OnlineTrack>,
    pub playlists: Vec<PlaylistHit>,
    pub channel: Option<Channel>,
}

#[derive(Clone, Debug)]
struct AudioFmt {
    bitrate: u64,
    content_length: Option<u64>,
    url: String,
}

#[derive(Clone, Debug)]
struct VrPlayerInfo {
    title: String,
    artist: String,
    duration_secs: u64,
    formats: Vec<AudioFmt>,
    user_agent: &'static str,
}

// ─── Bounded TTL caches & single-flight coalescers ──────────────────────────

fn bundle_cache() -> &'static TtlCache<SearchBundle> {
    static C: OnceLock<TtlCache<SearchBundle>> = OnceLock::new();
    C.get_or_init(|| TtlCache::new(96))
}
fn vid_cache() -> &'static TtlCache<Vec<OnlineTrack>> {
    static C: OnceLock<TtlCache<Vec<OnlineTrack>>> = OnceLock::new();
    C.get_or_init(|| TtlCache::new(96))
}
fn pl_search_cache() -> &'static TtlCache<Vec<PlaylistHit>> {
    static C: OnceLock<TtlCache<Vec<PlaylistHit>>> = OnceLock::new();
    C.get_or_init(|| TtlCache::new(64))
}
fn ch_search_cache() -> &'static TtlCache<Option<Channel>> {
    static C: OnceLock<TtlCache<Option<Channel>>> = OnceLock::new();
    C.get_or_init(|| TtlCache::new(96))
}
fn pl_cache() -> &'static TtlCache<PlaylistImport> {
    static C: OnceLock<TtlCache<PlaylistImport>> = OnceLock::new();
    C.get_or_init(|| TtlCache::new(48))
}
fn ch_vids_cache() -> &'static TtlCache<Vec<OnlineTrack>> {
    static C: OnceLock<TtlCache<Vec<OnlineTrack>>> = OnceLock::new();
    C.get_or_init(|| TtlCache::new(48))
}
fn ch_pls_cache() -> &'static TtlCache<Vec<PlaylistHit>> {
    static C: OnceLock<TtlCache<Vec<PlaylistHit>>> = OnceLock::new();
    C.get_or_init(|| TtlCache::new(48))
}
fn player_cache() -> &'static TtlCache<VrPlayerInfo> {
    static C: OnceLock<TtlCache<VrPlayerInfo>> = OnceLock::new();
    C.get_or_init(|| TtlCache::new(160))
}

fn bundle_flight() -> &'static SingleFlight<SearchBundle> {
    static F: OnceLock<SingleFlight<SearchBundle>> = OnceLock::new();
    F.get_or_init(SingleFlight::new)
}
fn vid_flight() -> &'static SingleFlight<Vec<OnlineTrack>> {
    static F: OnceLock<SingleFlight<Vec<OnlineTrack>>> = OnceLock::new();
    F.get_or_init(SingleFlight::new)
}
fn pl_search_flight() -> &'static SingleFlight<Vec<PlaylistHit>> {
    static F: OnceLock<SingleFlight<Vec<PlaylistHit>>> = OnceLock::new();
    F.get_or_init(SingleFlight::new)
}
fn ch_search_flight() -> &'static SingleFlight<Option<Channel>> {
    static F: OnceLock<SingleFlight<Option<Channel>>> = OnceLock::new();
    F.get_or_init(SingleFlight::new)
}
fn player_flight() -> &'static SingleFlight<VrPlayerInfo> {
    static F: OnceLock<SingleFlight<VrPlayerInfo>> = OnceLock::new();
    F.get_or_init(SingleFlight::new)
}
fn visitor_flight() -> &'static SingleFlight<String> {
    static F: OnceLock<SingleFlight<String>> = OnceLock::new();
    F.get_or_init(SingleFlight::new)
}

/// Drop cached player URLs for `id` (e.g. after a 403/410 from `googlevideo.com`).
pub fn invalidate_player_cache(id: &str) {
    player_cache().remove(id);
}

// ─── Pooled keep-alive async HTTP clients (with gzip/brotli & IP pinning) ───

fn build_pooled_client(
    idle_per_host: usize,
    total_timeout: Option<Duration>,
    read_timeout: Option<Duration>,
    bind_v6: Option<bool>,
) -> Result<reqwest::Client, String> {
    let mut b = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(8))
        .pool_max_idle_per_host(idle_per_host)
        .pool_idle_timeout(Duration::from_secs(90))
        .tcp_nodelay(true);
    if let Some(t) = total_timeout {
        b = b.timeout(t);
    }
    if let Some(rt) = read_timeout {
        b = b.read_timeout(rt);
    }
    if let Some(v6) = bind_v6 {
        let addr = if v6 {
            std::net::IpAddr::V6(std::net::Ipv6Addr::UNSPECIFIED)
        } else {
            std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED)
        };
        b = b.local_address(addr);
    }
    b.build().map_err(|e| format!("http client: {e}"))
}

/// Pooled keep-alive client for general web/HTML/thumbnail requests (`youtube.com`, `i.ytimg.com`).
fn http_web() -> Result<&'static reqwest::Client, String> {
    static WEB: OnceLock<reqwest::Client> = OnceLock::new();
    if let Some(c) = WEB.get() {
        return Ok(c);
    }
    let bind = if cfg!(target_os = "android") { Some(false) } else { None };
    let c = build_pooled_client(6, Some(Duration::from_secs(20)), Some(Duration::from_secs(15)), bind)?;
    let _ = WEB.set(c);
    WEB.get().ok_or_else(|| "http web client unavailable".to_string())
}

/// Dedicated pooled keep-alive client for `ANDROID_VR` Innertube `player` requests
/// (kept separate from `http_web()` so Firefox HTML and `ANDROID_VR` JSON never
/// share the same keep-alive socket).
fn http_vr_api() -> Result<&'static reqwest::Client, String> {
    static VR: OnceLock<reqwest::Client> = OnceLock::new();
    if let Some(c) = VR.get() {
        return Ok(c);
    }
    let bind = if cfg!(target_os = "android") { Some(false) } else { None };
    let c = build_pooled_client(4, Some(Duration::from_secs(20)), Some(Duration::from_secs(15)), bind)?;
    let _ = VR.set(c);
    VR.get().ok_or_else(|| "http vr api client unavailable".to_string())
}

fn http_cdn_any() -> Result<&'static reqwest::Client, String> {
    static CDN: OnceLock<reqwest::Client> = OnceLock::new();
    if let Some(c) = CDN.get() {
        return Ok(c);
    }
    let c = build_pooled_client(12, None, Some(Duration::from_secs(20)), None)?;
    let _ = CDN.set(c);
    CDN.get().ok_or_else(|| "http cdn client unavailable".to_string())
}

fn http_cdn_for(url: &str) -> Result<&'static reqwest::Client, String> {
    let want_v6 = if cfg!(target_os = "android") {
        Some(false)
    } else {
        url_wants_ipv6(url)
    };
    match want_v6 {
        Some(false) => {
            static V4: OnceLock<Option<reqwest::Client>> = OnceLock::new();
            let opt = V4.get_or_init(|| {
                build_pooled_client(12, None, Some(Duration::from_secs(20)), Some(false)).ok()
            });
            match opt {
                Some(c) => Ok(c),
                None => http_cdn_any(),
            }
        }
        Some(true) => {
            static V6: OnceLock<Option<reqwest::Client>> = OnceLock::new();
            let opt = V6.get_or_init(|| {
                build_pooled_client(12, None, Some(Duration::from_secs(20)), Some(true)).ok()
            });
            match opt {
                Some(c) => Ok(c),
                None => http_cdn_any(),
            }
        }
        None => http_cdn_any(),
    }
}

/// Detect whether a signed `googlevideo.com` URL requires IPv6 (`Some(true)`)
/// or IPv4 (`Some(false)`) based on its `ip=` query parameter.
pub fn url_wants_ipv6(url: &str) -> Option<bool> {
    let q = url.split_once('?')?.1;
    for kv in q.split('&') {
        if let Some(v) = kv.strip_prefix("ip=") {
            return Some(v.contains(':') || v.contains("%3A") || v.contains("%3a"));
        }
    }
    None
}

pub fn is_googlevideo_url(url: &str) -> bool {
    reqwest::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .is_some_and(|h| h == "googlevideo.com" || h.ends_with(".googlevideo.com"))
}

pub fn parse_clen(url: &str) -> Option<u64> {
    reqwest::Url::parse(url).ok()?.query_pairs().find_map(|(k, v)| {
        (k == "clen").then(|| v.parse::<u64>().ok()).flatten()
    })
}

fn with_query(url: &str, extra: &str) -> String {
    if url.contains('?') {
        format!("{url}&{extra}")
    } else {
        format!("{url}?{extra}")
    }
}

/// Called once at app setup with the app-data dir (rustypipe caches client
/// versions + visitor data there). Before/without it, a temp dir is used.
pub fn init_storage(dir: PathBuf) {
    let _ = STORAGE.set(dir);
}

fn storage_dir() -> PathBuf {
    STORAGE
        .get()
        .cloned()
        .unwrap_or_else(|| std::env::temp_dir().join("musicplayer-rustypipe"))
}

fn rp() -> Result<&'static RustyPipe, String> {
    if let Some(r) = RP.get() {
        return Ok(r);
    }
    let dir = storage_dir();
    let _ = std::fs::create_dir_all(&dir);
    let cb = reqwest::ClientBuilder::new()
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(20))
        .pool_max_idle_per_host(6)
        .pool_idle_timeout(Duration::from_secs(90))
        .tcp_nodelay(true);
    #[cfg(target_os = "android")]
    let cb = cb.local_address(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED));
    // NB: do NOT set a custom user_agent here — rustypipe needs its own per-client
    // UAs for search/browse (the VR UA is used ONLY for our ANDROID_VR player + CDN).
    let client = RustyPipe::builder()
        .storage_dir(dir)
        .build_with_client(cb)
        .map_err(|e| format!("native yt client: {e}"))?;
    let _ = RP.set(client);
    RP.get().ok_or_else(|| "native yt client unavailable".to_string())
}

fn es(e: impl std::fmt::Display) -> String {
    format!("native yt: {e}")
}

fn note_search_outcome<T>(res: Result<T, String>) -> Result<T, String> {
    match &res {
        Ok(_) => yt_governor::record_success(Lane::Search),
        Err(e) if is_rate_limit_error(e) => {
            yt_governor::record_rate_limit(Lane::Search, None, e);
        }
        Err(_) => {}
    }
    res
}

fn thumb(id: &str) -> String {
    format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg")
}

fn vid_to_track(v: &VideoItem) -> OnlineTrack {
    OnlineTrack {
        thumbnail: v.thumbnail.last().map(|t| t.url.clone()).unwrap_or_else(|| thumb(&v.id)),
        title: v.name.clone(),
        artist: v
            .channel
            .as_ref()
            .map(|c| c.name.clone())
            .unwrap_or_else(|| "Unknown Artist".to_string()),
        duration_secs: v.duration.map(u64::from).unwrap_or(0),
        views: v.view_count,
        id: v.id.clone(),
    }
}

fn pl_to_hit(p: &PlaylistItem) -> PlaylistHit {
    PlaylistHit {
        url: format!("https://www.youtube.com/playlist?list={}", p.id),
        title: p.name.clone(),
        author: p.channel.as_ref().map(|c| c.name.clone()).unwrap_or_default(),
        thumbnail: p.thumbnail.last().map(|t| t.url.clone()).unwrap_or_default(),
        count: p.video_count.unwrap_or(0),
    }
}

fn ch_to_channel(c: &ChannelItem) -> Channel {
    Channel {
        title: c.name.clone(),
        url: format!("https://www.youtube.com/channel/{}", c.id),
        thumbnail: c.avatar.first().map(|t| t.url.clone()).unwrap_or_default(),
    }
}

/// Avoid firing a slow 2nd continuation round-trip when page 1 (`offset == 0`)
/// already delivered ≥ 75 % of a large requested limit (e.g. 17/20 videos).
fn should_extend_page(got: usize, limit: u32, offset: u32) -> bool {
    let want = (offset + limit) as usize;
    if got >= want {
        return false;
    }
    if offset == 0 && limit >= 12 {
        let good_enough = ((limit as usize) * 3).div_ceil(4);
        got < good_enough
    } else {
        true
    }
}

/// "list=" query param, or the raw input when it already looks like an id.
fn playlist_id(url: &str) -> String {
    let u = url.trim();
    if let Some(pos) = u.find("list=") {
        u[pos + 5..]
            .split(['&', '#'])
            .next()
            .unwrap_or("")
            .to_string()
    } else {
        u.rsplit('/').next().unwrap_or(u).to_string()
    }
}

/// Channel id (UC…) from any channel URL form; @handles etc. are resolved.
async fn channel_id(url: &str) -> Result<String, String> {
    let u = url.trim().trim_end_matches('/');
    if let Some(pos) = u.find("/channel/") {
        return Ok(u[pos + 9..].split(['/', '?']).next().unwrap_or("").to_string());
    }
    use rustypipe::model::UrlTarget;
    let _permit = yt_governor::acquire(Lane::Search).await;
    let res = rp()?.query().resolve_url(u, false).await.map_err(es);
    match note_search_outcome(res)? {
        UrlTarget::Channel { id, .. } => Ok(id),
        _ => Err("not a channel URL".into()),
    }
}

// ─── Unified & filtered cached search (single-flight + anti-429 paced) ──────

/// Fetch videos, playlists, and top channel for `q` in **1 single** Innertube
/// request (`search::<YouTubeItem>`) instead of 3 duplicate requests + multi-page
/// unfiltered continuations. Only sends 1 extra filtered `ItemType::Playlist`
/// call when `include_playlists` is true and page 1 contained zero playlists.
/// Returns `(bundle, was_cached)`.
pub async fn search_bundle(
    q: &str,
    video_limit: u32,
    playlist_limit: u32,
    include_videos: bool,
    include_playlists: bool,
) -> Result<(SearchBundle, bool), String> {
    let norm = norm_query_key(q);
    if norm.is_empty() {
        return Ok((SearchBundle::default(), true));
    }
    let key = format!(
        "{norm}|v:{}:{}|p:{}:{}",
        include_videos as u8, video_limit, include_playlists as u8, playlist_limit
    );
    if let Some(hit) = bundle_cache().get(&key, SEARCH_CACHE_TTL) {
        return Ok((hit, true));
    }
    let q_owned = q.trim().to_string();
    let key_clone = key.clone();
    let bundle = bundle_flight()
        .run(&key, || async move {
            let rp = rp()?;
            let mut res = {
                let _permit = yt_governor::acquire(Lane::Search).await;
                note_search_outcome(rp.query().search::<YouTubeItem, _>(&q_owned).await.map_err(es))?
            };

            let mut videos = Vec::new();
            let mut playlists = Vec::new();
            let mut channel: Option<Channel> = None;
            let mut seen_vid = HashSet::new();
            let mut seen_pl = HashSet::new();

            let mut absorb = |items: &[YouTubeItem]| -> usize {
                for item in items {
                    match item {
                        YouTubeItem::Video(v) if include_videos => {
                            if seen_vid.insert(v.id.clone()) {
                                videos.push(vid_to_track(v));
                            }
                        }
                        YouTubeItem::Playlist(p) if include_playlists => {
                            if seen_pl.insert(p.id.clone()) {
                                playlists.push(pl_to_hit(p));
                            }
                        }
                        YouTubeItem::Channel(c) if channel.is_none() => {
                            channel = Some(ch_to_channel(c));
                        }
                        _ => {}
                    }
                }
                videos.len()
            };
            let got_vids = absorb(&res.items.items);

            // Extend page 2 only when videos are noticeably below target (never for 1-2 items).
            if include_videos && should_extend_page(got_vids, video_limit, 0) {
                let before = res.items.items.len();
                let want_raw = before + (video_limit as usize).saturating_sub(got_vids) + 6;
                let _permit = yt_governor::acquire(Lane::Search).await;
                if note_search_outcome(res.items.extend_limit(rp.query(), want_raw).await.map_err(es)).is_ok()
                    && res.items.items.len() > before
                {
                    let _ = absorb(&res.items.items[before..]);
                }
            }

            // If playlists are requested and unfiltered page 1 had none, issue at most 1
            // filtered `ItemType::Playlist` request (returns ~20 playlists on page 1).
            if include_playlists && playlists.is_empty() && playlist_limit > 0 {
                let filter = SearchFilter::default().item_type(ItemType::Playlist);
                let _permit = yt_governor::acquire(Lane::Search).await;
                if let Ok(pr) = note_search_outcome(
                    rp.query().search_filter::<PlaylistItem, _>(&q_owned, &filter).await.map_err(es),
                ) {
                    for p in pr.items.items.iter().take(playlist_limit as usize) {
                        if seen_pl.insert(p.id.clone()) {
                            playlists.push(pl_to_hit(p));
                        }
                    }
                }
            }

            videos.truncate(video_limit as usize);
            playlists.truncate(playlist_limit as usize);

            let out = SearchBundle { videos, playlists, channel };
            // Cross-populate narrower caches so follow-up lookups are instant 0 ms hits.
            ch_search_cache().insert(norm.clone(), out.channel.clone(), SEARCH_CACHE_TTL);
            if include_videos && !out.videos.is_empty() {
                vid_cache().insert(format!("{norm}|0|{video_limit}"), out.videos.clone(), SEARCH_CACHE_TTL);
            }
            if include_playlists && !out.playlists.is_empty() {
                pl_search_cache().insert(format!("{norm}|0|{playlist_limit}"), out.playlists.clone(), SEARCH_CACHE_TTL);
            }
            bundle_cache().insert(key_clone, out.clone(), SEARCH_CACHE_TTL);
            Ok(out)
        })
        .await?;
    Ok((bundle, false))
}

pub async fn search(q: &str, limit: u32, offset: u32) -> Result<Vec<OnlineTrack>, String> {
    let norm = norm_query_key(q);
    if norm.is_empty() {
        return Ok(Vec::new());
    }
    let key = format!("{norm}|{offset}|{limit}");
    if let Some(hit) = vid_cache().get(&key, SEARCH_CACHE_TTL) {
        return Ok(hit);
    }
    let q_owned = q.trim().to_string();
    let key_clone = key.clone();
    vid_flight()
        .run(&key, || async move {
            let rp = rp()?;
            let filter = SearchFilter::default().item_type(ItemType::Video);
            let mut res = {
                let _permit = yt_governor::acquire(Lane::Search).await;
                note_search_outcome(
                    rp.query().search_filter::<VideoItem, _>(&q_owned, &filter).await.map_err(es),
                )?
            };
            let want = (offset + limit) as usize;
            if should_extend_page(res.items.items.len(), limit, offset) {
                let _permit = yt_governor::acquire(Lane::Search).await;
                let _ = note_search_outcome(res.items.extend_limit(rp.query(), want).await.map_err(es));
            }
            let out: Vec<OnlineTrack> = res
                .items
                .items
                .iter()
                .skip(offset as usize)
                .take(limit as usize)
                .map(vid_to_track)
                .collect();
            vid_cache().insert(key_clone, out.clone(), SEARCH_CACHE_TTL);
            Ok(out)
        })
        .await
}

pub async fn search_playlists(q: &str, limit: u32, offset: u32) -> Result<Vec<PlaylistHit>, String> {
    let norm = norm_query_key(q);
    if norm.is_empty() {
        return Ok(Vec::new());
    }
    let key = format!("{norm}|{offset}|{limit}");
    if let Some(hit) = pl_search_cache().get(&key, SEARCH_CACHE_TTL) {
        return Ok(hit);
    }
    let q_owned = q.trim().to_string();
    let key_clone = key.clone();
    pl_search_flight()
        .run(&key, || async move {
            let rp = rp()?;
            // Filtered playlist search returns ~20 playlists on page 1 instead of chasing
            // 4-8 unfiltered continuation pages looking for rare inline playlists.
            let filter = SearchFilter::default().item_type(ItemType::Playlist);
            let mut res = {
                let _permit = yt_governor::acquire(Lane::Search).await;
                note_search_outcome(
                    rp.query().search_filter::<PlaylistItem, _>(&q_owned, &filter).await.map_err(es),
                )?
            };
            let want = (offset + limit) as usize;
            if offset > 0 && res.items.items.len() < want {
                let _permit = yt_governor::acquire(Lane::Search).await;
                let _ = note_search_outcome(res.items.extend_limit(rp.query(), want).await.map_err(es));
            }
            let out: Vec<PlaylistHit> = res
                .items
                .items
                .iter()
                .skip(offset as usize)
                .take(limit as usize)
                .map(pl_to_hit)
                .collect();
            pl_search_cache().insert(key_clone, out.clone(), SEARCH_CACHE_TTL);
            Ok(out)
        })
        .await
}

pub async fn channel_search(q: &str) -> Result<Option<Channel>, String> {
    let norm = norm_query_key(q);
    if norm.is_empty() {
        return Ok(None);
    }
    if let Some(hit) = ch_search_cache().get(&norm, SEARCH_CACHE_TTL) {
        return Ok(hit);
    }
    let q_owned = q.trim().to_string();
    let key_clone = norm.clone();
    ch_search_flight()
        .run(&norm, || async move {
            let rp = rp()?;
            let filter = SearchFilter::default().item_type(ItemType::Channel);
            let _permit = yt_governor::acquire(Lane::Search).await;
            let res = note_search_outcome(
                rp.query().search_filter::<ChannelItem, _>(&q_owned, &filter).await.map_err(es),
            )?;
            let out = res.items.items.first().map(ch_to_channel);
            ch_search_cache().insert(key_clone, out.clone(), SEARCH_CACHE_TTL);
            Ok(out)
        })
        .await
}

pub async fn channel_videos(url: &str, limit: u32, offset: u32) -> Result<Vec<OnlineTrack>, String> {
    let key = format!("{}|{offset}|{limit}", url.trim().to_ascii_lowercase());
    if let Some(hit) = ch_vids_cache().get(&key, BROWSE_CACHE_TTL) {
        return Ok(hit);
    }
    let rp = rp()?;
    let id = channel_id(url).await?;
    let mut ch = {
        let _permit = yt_governor::acquire(Lane::Search).await;
        note_search_outcome(rp.query().channel_videos(&id).await.map_err(es))?
    };
    let want = (offset + limit) as usize;
    if should_extend_page(ch.content.items.len(), limit, offset) {
        let _permit = yt_governor::acquire(Lane::Search).await;
        let _ = note_search_outcome(ch.content.extend_limit(rp.query(), want).await.map_err(es));
    }
    let out: Vec<OnlineTrack> = ch
        .content
        .items
        .iter()
        .skip(offset as usize)
        .take(limit as usize)
        .map(vid_to_track)
        .collect();
    ch_vids_cache().insert(key, out.clone(), BROWSE_CACHE_TTL);
    Ok(out)
}

pub async fn channel_playlists(url: &str, limit: u32, offset: u32) -> Result<Vec<PlaylistHit>, String> {
    let key = format!("{}|{offset}|{limit}", url.trim().to_ascii_lowercase());
    if let Some(hit) = ch_pls_cache().get(&key, BROWSE_CACHE_TTL) {
        return Ok(hit);
    }
    let rp = rp()?;
    let id = channel_id(url).await?;
    let mut ch = {
        let _permit = yt_governor::acquire(Lane::Search).await;
        note_search_outcome(rp.query().channel_playlists(&id).await.map_err(es))?
    };
    let want = (offset + limit) as usize;
    if should_extend_page(ch.content.items.len(), limit, offset) {
        let _permit = yt_governor::acquire(Lane::Search).await;
        let _ = note_search_outcome(ch.content.extend_limit(rp.query(), want).await.map_err(es));
    }
    let out: Vec<PlaylistHit> = ch
        .content
        .items
        .iter()
        .skip(offset as usize)
        .take(limit as usize)
        .map(pl_to_hit)
        .collect();
    ch_pls_cache().insert(key, out.clone(), BROWSE_CACHE_TTL);
    Ok(out)
}

pub async fn channel_all(url: &str) -> Result<Vec<OnlineTrack>, String> {
    let rp = rp()?;
    let id = channel_id(url).await?;
    let mut ch = {
        let _permit = yt_governor::acquire(Lane::Search).await;
        note_search_outcome(rp.query().channel_videos(&id).await.map_err(es))?
    };
    let _permit = yt_governor::acquire(Lane::Search).await;
    let _ = note_search_outcome(ch.content.extend_limit(rp.query(), 1000).await.map_err(es));
    Ok(ch.content.items.iter().map(vid_to_track).collect())
}

pub async fn playlist(url: &str) -> Result<PlaylistImport, String> {
    let pid = playlist_id(url);
    let key = format!("full|{pid}");
    if let Some(hit) = pl_cache().get(&key, BROWSE_CACHE_TTL) {
        return Ok(hit);
    }
    let rp = rp()?;
    let first = {
        let _permit = yt_governor::acquire(Lane::Search).await;
        note_search_outcome(rp.query().playlist(&pid).await.map_err(es))
    };
    let out = match first {
        Ok(mut pl) => {
            let _permit = yt_governor::acquire(Lane::Search).await;
            let _ = note_search_outcome(pl.videos.extend_limit(rp.query(), 1000).await.map_err(es));
            PlaylistImport {
                title: pl.name.clone(),
                tracks: pl.videos.items.iter().map(vid_to_track).collect(),
            }
        }
        Err(e) if is_rate_limit_error(&e) => return Err(e),
        Err(_) => scrape_playlist(url, 5000).await?,
    };
    pl_cache().insert(key, out.clone(), BROWSE_CACHE_TTL);
    Ok(out)
}

pub async fn playlist_preview(url: &str, count: u32) -> Result<Vec<String>, String> {
    let head = playlist_head(url, count).await?;
    Ok(head.tracks.into_iter().take(count as usize).map(|t| t.title).collect())
}

/// First `count` tracks of a playlist as full items (detail window preview).
pub async fn playlist_head(url: &str, count: u32) -> Result<PlaylistImport, String> {
    let pid = playlist_id(url);
    if let Some(full) = pl_cache().get(&format!("full|{pid}"), BROWSE_CACHE_TTL) {
        return Ok(PlaylistImport {
            title: full.title,
            tracks: full.tracks.into_iter().take(count as usize).collect(),
        });
    }
    let key = format!("head|{pid}|{count}");
    if let Some(hit) = pl_cache().get(&key, BROWSE_CACHE_TTL) {
        return Ok(hit);
    }
    let rp = rp()?;
    let first = {
        let _permit = yt_governor::acquire(Lane::Search).await;
        note_search_outcome(rp.query().playlist(&pid).await.map_err(es))
    };
    let out = match first {
        Ok(mut pl) => {
            if (pl.videos.items.len() as u32) < count {
                let _permit = yt_governor::acquire(Lane::Search).await;
                let _ = note_search_outcome(pl.videos.extend_limit(rp.query(), count as usize).await.map_err(es));
            }
            PlaylistImport {
                title: pl.name.clone(),
                tracks: pl.videos.items.iter().take(count as usize).map(vid_to_track).collect(),
            }
        }
        Err(e) if is_rate_limit_error(&e) => return Err(e),
        Err(_) => scrape_playlist(url, count).await?,
    };
    pl_cache().insert(key, out.clone(), BROWSE_CACHE_TTL);
    Ok(out)
}

/// Schema-tolerant playlist extractor over pooled compressed async `reqwest`.
async fn scrape_playlist(url: &str, limit: u32) -> Result<PlaylistImport, String> {
    let id = playlist_id(url);
    let page = format!("https://www.youtube.com/playlist?list={id}");
    let _permit = yt_governor::acquire(Lane::Search).await;
    let resp = http_web()?
        .get(&page)
        .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124 Safari/537.36")
        .header("Accept-Language", "en-US,en;q=0.9")
        .header("Cookie", "SOCS=CAISEwgDEgk0ODE3Nzk3MjQaAmVuIAEaBgiA_LyaBg; CONSENT=YES+")
        .send()
        .await
        .map_err(|e| format!("playlist page: {e}"))?;
    let status = resp.status().as_u16();
    if is_rate_limit_status(status) {
        let ra = parse_retry_after_secs(resp.headers().get("retry-after").and_then(|v| v.to_str().ok()));
        yt_governor::record_rate_limit(Lane::Search, ra, &format!("playlist HTTP {status}"));
        return Err(format!("playlist page HTTP {status}"));
    }
    if !resp.status().is_success() {
        return Err(format!("playlist page HTTP {status}"));
    }
    yt_governor::record_success(Lane::Search);
    let body = resp.text().await.map_err(|e| e.to_string())?;
    let json = extract_initial_data(&body).ok_or("could not read the playlist page")?;
    let v: serde_json::Value = serde_json::from_str(&json).map_err(|e| e.to_string())?;

    let title = body
        .find("<title>")
        .and_then(|i| body[i + 7..].find("</title>").map(|j| body[i + 7..i + 7 + j].to_string()))
        .map(|t| html_unescape(t.trim_end_matches(" - YouTube").trim()))
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| "Playlist".to_string());
    let mut tracks = Vec::new();
    collect_playlist_videos(&v, &mut tracks, limit as usize);
    if tracks.is_empty() {
        return Err("no tracks found on the playlist page".into());
    }
    Ok(PlaylistImport { title, tracks })
}

fn html_unescape(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
}

fn extract_initial_data(html: &str) -> Option<String> {
    let start = html.find("ytInitialData")?;
    let brace = html[start..].find('{')? + start;
    let bytes = html.as_bytes();
    let mut depth = 0i32;
    let mut in_str = false;
    let mut esc = false;
    for i in brace..bytes.len() {
        let c = bytes[i];
        if in_str {
            if esc { esc = false; }
            else if c == b'\\' { esc = true; }
            else if c == b'"' { in_str = false; }
        } else {
            match c {
                b'"' => in_str = true,
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(html[brace..=i].to_string());
                    }
                }
                _ => {}
            }
        }
    }
    None
}

fn find_str(v: &serde_json::Value, key: &str) -> Option<String> {
    match v {
        serde_json::Value::Object(m) => {
            if let Some(s) = m.get(key).and_then(|x| x.as_str()) {
                if !s.is_empty() { return Some(s.to_string()); }
            }
            if let Some(t) = m.get(key) {
                if let Some(s) = text_of(t) { if !s.is_empty() { return Some(s); } }
            }
            m.values().find_map(|x| find_str(x, key))
        }
        serde_json::Value::Array(a) => a.iter().find_map(|x| find_str(x, key)),
        _ => None,
    }
}

fn text_of(v: &serde_json::Value) -> Option<String> {
    if let Some(s) = v.get("simpleText").and_then(|x| x.as_str()) {
        return Some(s.to_string());
    }
    if let Some(runs) = v.get("runs").and_then(|x| x.as_array()) {
        let s: String = runs.iter().filter_map(|r| r["text"].as_str()).collect();
        if !s.is_empty() { return Some(s); }
    }
    v.as_str().map(str::to_string)
}

fn collect_playlist_videos(v: &serde_json::Value, out: &mut Vec<OnlineTrack>, limit: usize) {
    let mut seen = HashSet::new();
    walk_videos(v, out, &mut seen, limit);
}

fn walk_videos(
    v: &serde_json::Value,
    out: &mut Vec<OnlineTrack>,
    seen: &mut HashSet<String>,
    limit: usize,
) {
    if out.len() >= limit { return; }
    match v {
        serde_json::Value::Object(m) => {
            let track = m
                .get("lockupViewModel")
                .and_then(lockup_to_track)
                .or_else(|| m.get("playlistVideoRenderer").and_then(video_renderer_to_track));
            if let Some(t) = track {
                if seen.insert(t.id.clone()) {
                    out.push(t);
                    if out.len() >= limit { return; }
                }
            }
            for val in m.values() {
                walk_videos(val, out, seen, limit);
                if out.len() >= limit { return; }
            }
        }
        serde_json::Value::Array(a) => {
            for val in a {
                walk_videos(val, out, seen, limit);
                if out.len() >= limit { return; }
            }
        }
        _ => {}
    }
}

fn lockup_to_track(lm: &serde_json::Value) -> Option<OnlineTrack> {
    if lm["contentType"].as_str() != Some("LOCKUP_CONTENT_TYPE_VIDEO") {
        return None;
    }
    let id = lm["contentId"].as_str()?.to_string();
    let title = lm["metadata"]["lockupMetadataViewModel"]["title"]["content"]
        .as_str()
        .unwrap_or("Untitled")
        .to_string();
    let meta = &lm["metadata"]["lockupMetadataViewModel"]["metadata"]["contentMetadataViewModel"];
    let artist = meta["metadataRows"][0]["metadataParts"][0]["text"]["content"]
        .as_str()
        .map(str::to_string)
        .or_else(|| find_str(&lm["metadata"], "a11yLabel").map(|s| s.rsplit(' ').next().unwrap_or("").to_string()))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "YouTube".to_string());
    let duration_secs = find_hms(lm).unwrap_or(0);
    Some(OnlineTrack { thumbnail: thumb(&id), title, artist, duration_secs, views: None, id })
}

fn find_hms(v: &serde_json::Value) -> Option<u64> {
    match v {
        serde_json::Value::Object(m) => {
            if let Some(s) = m.get("text").and_then(|x| x.as_str()) {
                if s.matches(':').count() >= 1 && s.chars().all(|c| c.is_ascii_digit() || c == ':') {
                    if let Some(sec) = parse_hms(s) { return Some(sec); }
                }
            }
            m.values().find_map(find_hms)
        }
        serde_json::Value::Array(a) => a.iter().find_map(find_hms),
        _ => None,
    }
}

fn video_renderer_to_track(r: &serde_json::Value) -> Option<OnlineTrack> {
    let id = r["videoId"].as_str()?.to_string();
    let title = r.get("title").and_then(text_of).unwrap_or_else(|| "Untitled".to_string());
    let artist = r
        .get("shortBylineText")
        .and_then(text_of)
        .or_else(|| r.get("videoInfo").and_then(text_of))
        .unwrap_or_else(|| "Unknown Artist".to_string());
    let duration_secs = r["lengthSeconds"]
        .as_str()
        .and_then(|s| s.parse::<u64>().ok())
        .or_else(|| r.get("lengthText").and_then(text_of).and_then(|t| parse_hms(&t)))
        .unwrap_or(0);
    Some(OnlineTrack { thumbnail: thumb(&id), title, artist, duration_secs, views: None, id })
}

fn parse_hms(s: &str) -> Option<u64> {
    let parts: Vec<u64> = s.trim().split(':').filter_map(|p| p.trim().parse().ok()).collect();
    match parts.as_slice() {
        [s] => Some(*s),
        [m, s] => Some(m * 60 + s),
        [h, m, s] => Some(h * 3600 + m * 60 + s),
        _ => None,
    }
}

// ─── Multi-profile Innertube player resolution (VISIONOS → ANDROID_VR → IOS) ─

pub const VISIONOS_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Safari/605.1.15";
const VISIONOS_VERSION: &str = "0.1";
/// Must match `crate::stream::YT_UA` (the fetch UA).
pub const VR_UA: &str = "com.google.android.apps.youtube.vr.oculus/1.65.10 (Linux; U; Android 12L; en_US; Quest 3 Build/SQ3A.220605.009.A1) gzip";
const VR_VERSION: &str = "1.65.10";
pub const IOS_UA: &str = "com.google.ios.youtube/20.10.4 (iPhone16,2; U; CPU iOS 18_3_2 like Mac OS X;)";
const IOS_VERSION: &str = "20.10.4";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlayerProfile {
    VisionOs,
    AndroidVr,
    Ios,
}

impl PlayerProfile {
    const ALL: [Self; 3] = [Self::VisionOs, Self::AndroidVr, Self::Ios];

    fn user_agent(self) -> &'static str {
        match self {
            Self::VisionOs => VISIONOS_UA,
            Self::AndroidVr => VR_UA,
            Self::Ios => IOS_UA,
        }
    }
}

static VISITOR: OnceLock<Mutex<Option<(Instant, String)>>> = OnceLock::new();

/// Drop cached `visitorData` (RAM + disk) after a bot-check or 403 wave so the
/// next request mints a fresh session token instead of repeating a burned one.
pub fn invalidate_visitor_data() {
    if let Some(cell) = VISITOR.get() {
        *cell.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    let _ = std::fs::remove_file(visitor_cache_path());
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn is_valid_visitor_token(s: &str) -> bool {
    let len = s.len();
    (12..=1024).contains(&len)
        && s.starts_with("Cg")
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'%' | b'='))
}

fn extract_visitor_from_html(html: &str) -> Option<String> {
    let vd = html
        .split_once("\"visitorData\":\"")
        .and_then(|(_, r)| r.split_once('"'))
        .map(|(v, _)| v.to_string())?;
    is_valid_visitor_token(&vd).then_some(vd)
}

fn visitor_cache_path() -> PathBuf {
    storage_dir().join("visitor_data_cache.json")
}

fn read_cached_visitor_disk() -> Option<String> {
    let raw = std::fs::read_to_string(visitor_cache_path()).ok()?;
    let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let saved_at = v["savedAt"].as_u64()?;
    let token = v["visitorData"].as_str()?;
    if now_unix_secs().saturating_sub(saved_at) < VISITOR_DISK_TTL_SECS && is_valid_visitor_token(token) {
        Some(token.to_string())
    } else {
        None
    }
}

fn write_cached_visitor_disk(token: &str) {
    let path = visitor_cache_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let payload = serde_json::json!({ "savedAt": now_unix_secs(), "visitorData": token });
    let _ = std::fs::write(path, payload.to_string());
}

/// Fast single-flight `visitorData` lookup: RAM cache (3h) → disk cache (2h) →
/// Tier 1 Innertube `/youtubei/v1/visitor_id` (~1 KB JSON) → Tier 2 homepage bootstrap.
async fn visitor_data_async() -> Result<String, String> {
    let cell = VISITOR.get_or_init(|| Mutex::new(None));
    if let Some((at, vd)) = cell.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        if at.elapsed() < VISITOR_RAM_TTL {
            return Ok(vd.clone());
        }
    }
    visitor_flight()
        .run("visitor", || async move {
            if let Some((at, vd)) = cell.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
                if at.elapsed() < VISITOR_RAM_TTL {
                    return Ok(vd.clone());
                }
            }
            if let Some(vd) = read_cached_visitor_disk() {
                *cell.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), vd.clone()));
                return Ok(vd);
            }
            // Tier 1: tiny Innertube visitor_id endpoint (never hits EU consent redirects)
            if let Ok(api) = http_vr_api() {
                let body = serde_json::json!({
                    "context": { "client": {
                        "clientName": "VISIONOS",
                        "clientVersion": VISIONOS_VERSION,
                        "deviceMake": "Apple",
                        "deviceModel": "RealityDevice14,1",
                        "osName": "visionOS",
                        "osVersion": "1.3.21O771",
                        "hl": "en",
                    }}
                });
                if let Ok(resp) = api
                    .post("https://www.youtube.com/youtubei/v1/visitor_id?prettyPrint=false")
                    .header("User-Agent", VISIONOS_UA)
                    .header("X-YouTube-Client-Name", "101")
                    .header("X-YouTube-Client-Version", VISIONOS_VERSION)
                    .json(&body)
                    .send()
                    .await
                {
                    if resp.status().is_success() {
                        if let Ok(v) = resp.json::<serde_json::Value>().await {
                            if let Some(vd) = v["responseContext"]["visitorData"]
                                .as_str()
                                .filter(|s| is_valid_visitor_token(s))
                            {
                                let vd = vd.to_string();
                                *cell.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), vd.clone()));
                                write_cached_visitor_disk(&vd);
                                return Ok(vd);
                            }
                        }
                    }
                }
            }
            // Tier 2: compressed homepage HTML fallback
            let client = http_web()?;
            let resp = client
                .get("https://www.youtube.com/")
                .header("User-Agent", "Mozilla/5.0 (X11; Linux x86_64; rv:128.0) Gecko/20100101 Firefox/128.0")
                .header("Accept-Language", "en")
                .header("Cookie", "SOCS=CAI")
                .send()
                .await
                .map_err(es)?;
            let status = resp.status().as_u16();
            if is_rate_limit_status(status) {
                let ra = parse_retry_after_secs(resp.headers().get("retry-after").and_then(|v| v.to_str().ok()));
                yt_governor::record_rate_limit(Lane::Player, ra, &format!("visitorData HTTP {status}"));
                return Err(format!("native yt: HTTP {status}"));
            }
            let html = resp.text().await.map_err(es)?;
            let vd = extract_visitor_from_html(&html).ok_or("could not obtain visitorData")?;
            *cell.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), vd.clone()));
            write_cached_visitor_disk(&vd);
            Ok(vd)
        })
        .await
}

fn vr_title_artist(v: &serde_json::Value, id: &str) -> (String, String) {
    let d = &v["videoDetails"];
    (
        d["title"].as_str().filter(|s| !s.is_empty()).unwrap_or(&format!("YouTube {id}")).to_string(),
        d["author"].as_str().unwrap_or_default().to_string(),
    )
}

fn vr_duration(v: &serde_json::Value) -> u64 {
    v["videoDetails"]["lengthSeconds"]
        .as_str()
        .and_then(|s| s.parse::<u64>().ok())
        .or_else(|| v["microformat"]["playerMicroformatRenderer"]["lengthSeconds"].as_str().and_then(|s| s.parse::<u64>().ok()))
        .unwrap_or(0)
}

fn parse_vr_player(v: &serde_json::Value, id: &str, user_agent: &'static str) -> Result<VrPlayerInfo, String> {
    let status = v["playabilityStatus"]["status"].as_str().unwrap_or("");
    if status != "OK" {
        let reason = v["playabilityStatus"]["reason"]
            .as_str()
            .or_else(|| v["playabilityStatus"]["errorScreen"]["playerErrorMessageRenderer"]["reason"]["simpleText"].as_str())
            .unwrap_or(status);
        return Err(format!("unplayable: {reason}"));
    }
    let fmts = v["streamingData"]["adaptiveFormats"]
        .as_array()
        .ok_or("no adaptiveFormats")?;
    let mut formats: Vec<AudioFmt> = fmts
        .iter()
        .filter_map(|f| {
            let mime = f["mimeType"].as_str()?;
            if !mime.contains("audio/mp4") {
                return None;
            }
            let url = f["url"].as_str()?.to_string();
            let bitrate = f["bitrate"].as_u64().unwrap_or(0);
            let content_length = f["contentLength"]
                .as_str()
                .and_then(|s| s.parse::<u64>().ok())
                .or_else(|| f["contentLength"].as_u64())
                .or_else(|| parse_clen(&url));
            Some(AudioFmt { bitrate, content_length, url })
        })
        .collect();
    if formats.is_empty() {
        return Err("no audio/mp4 stream".into());
    }
    formats.sort_by_key(|f| f.bitrate);
    let (title, artist) = vr_title_artist(v, id);
    let duration_secs = vr_duration(v);
    Ok(VrPlayerInfo { title, artist, duration_secs, formats, user_agent })
}

fn pick_audio_format(info: &VrPlayerInfo, max_kbps: Option<u64>) -> Result<&AudioFmt, String> {
    let pick = match max_kbps {
        Some(cap) => info
            .formats
            .iter()
            .rev()
            .find(|f| f.bitrate <= cap.saturating_mul(1000))
            .or_else(|| info.formats.first()),
        None => info.formats.last(),
    };
    pick.ok_or_else(|| "no audio/mp4 stream".into())
}

async fn fetch_player_profile(id: &str, profile: PlayerProfile) -> Result<VrPlayerInfo, String> {
    let vd = visitor_data_async().await?;
    let (client_obj, hdr_name, hdr_ver) = match profile {
        PlayerProfile::VisionOs => (
            serde_json::json!({
                "clientName": "VISIONOS",
                "clientVersion": VISIONOS_VERSION,
                "deviceMake": "Apple",
                "deviceModel": "RealityDevice14,1",
                "osName": "visionOS",
                "osVersion": "1.3.21O771",
                "hl": "en",
                "gl": "US",
                "visitorData": vd,
            }),
            "101",
            VISIONOS_VERSION,
        ),
        PlayerProfile::AndroidVr => (
            serde_json::json!({
                "clientName": "ANDROID_VR",
                "clientVersion": VR_VERSION,
                "deviceMake": "Oculus",
                "deviceModel": "Quest 3",
                "androidSdkVersion": 32,
                "osName": "Android",
                "osVersion": "12L",
                "hl": "en",
                "gl": "US",
                "visitorData": vd,
            }),
            "28",
            VR_VERSION,
        ),
        PlayerProfile::Ios => (
            serde_json::json!({
                "clientName": "IOS",
                "clientVersion": IOS_VERSION,
                "deviceMake": "Apple",
                "deviceModel": "iPhone16,2",
                "osName": "iPhone",
                "osVersion": "18.3.2.22D82",
                "hl": "en",
                "gl": "US",
                "visitorData": vd,
            }),
            "5",
            IOS_VERSION,
        ),
    };
    let body = serde_json::json!({
        "context": { "client": client_obj },
        "videoId": id,
        "contentCheckOk": true,
        "racyCheckOk": true,
    });
    let _permit = yt_governor::acquire(Lane::Player).await;
    let resp = http_vr_api()?
        .post("https://www.youtube.com/youtubei/v1/player?prettyPrint=false")
        .header("User-Agent", profile.user_agent())
        .header("X-YouTube-Client-Name", hdr_name)
        .header("X-YouTube-Client-Version", hdr_ver)
        .header("X-Goog-Visitor-Id", &vd)
        .json(&body)
        .send()
        .await
        .map_err(es)?;
    let status = resp.status().as_u16();
    if is_rate_limit_status(status) {
        let ra = parse_retry_after_secs(resp.headers().get("retry-after").and_then(|v| v.to_str().ok()));
        yt_governor::record_rate_limit(Lane::Player, ra, &format!("player HTTP {status}"));
        return Err(format!("native yt: HTTP {status} Too Many Requests"));
    }
    if !resp.status().is_success() {
        return Err(format!("native yt: player HTTP {status}"));
    }
    let v: serde_json::Value = resp.json().await.map_err(es)?;
    let parsed = parse_vr_player(&v, id, profile.user_agent());
    if parsed.is_ok() {
        yt_governor::record_success(Lane::Player);
    }
    parsed
}

/// Cached, single-flight, multi-profile Innertube player resolution
/// (`VISIONOS` → `ANDROID_VR` → `IOS`) with automatic `visitorData` rotation
/// before escalating to a global rate-limit cooldown.
async fn vr_player_info(id: &str, force_refresh: bool) -> Result<VrPlayerInfo, String> {
    if force_refresh {
        player_cache().remove(id);
    } else if let Some(hit) = player_cache().get(id, PLAYER_CACHE_TTL) {
        return Ok(hit);
    }
    let id_owned = id.to_string();
    let flight_key = if force_refresh {
        format!("refresh:{id}")
    } else {
        id.to_string()
    };
    player_flight()
        .run(&flight_key, || async move {
            if !force_refresh {
                if let Some(hit) = player_cache().get(&id_owned, PLAYER_CACHE_TTL) {
                    return Ok(hit);
                }
            }
            let mut last_err = String::new();
            let mut rotated_visitor = false;
            let mut all_bot_checked = true;
            for profile in PlayerProfile::ALL {
                match fetch_player_profile(&id_owned, profile).await {
                    Ok(info) => {
                        player_cache().insert(id_owned.clone(), info.clone(), PLAYER_CACHE_TTL);
                        return Ok(info);
                    }
                    Err(e) => {
                        if crate::youtube::is_permanent_unavailable(&e) {
                            return Err(e);
                        }
                        if is_bot_check_error(&e) {
                            // Rotate visitorData once and fall through to next Innertube profile
                            // BEFORE poisoning the global governor cooldown.
                            if !rotated_visitor {
                                rotated_visitor = true;
                                invalidate_visitor_data();
                            }
                            last_err = e;
                            sleep_async(Duration::from_millis(260 + jitter_ms(220))).await;
                            continue;
                        }
                        all_bot_checked = false;
                        if is_rate_limit_error(&e) {
                            // Real HTTP 429/503 already recorded by fetch_player_profile.
                            return Err(e);
                        }
                        last_err = e;
                        sleep_async(Duration::from_millis(180 + jitter_ms(140))).await;
                    }
                }
            }
            if all_bot_checked && is_bot_check_error(&last_err) {
                yt_governor::record_rate_limit(Lane::Player, None, &last_err);
            }
            Err(last_err)
        })
        .await
}

fn page_number_after(body: &str, key: &str) -> Option<u64> {
    let needle = format!("\"{key}\"");
    body.match_indices(&needle).find_map(|(start, _)| {
        let rest = &body[start + needle.len()..];
        let colon = rest.find(':')?;
        let value = rest.get(colon + 1..)?.trim_start();
        let value = value.strip_prefix('"').unwrap_or(value);
        let digits = value.bytes().take_while(|b| b.is_ascii_digit()).count();
        (digits > 0).then(|| value.get(..digits)?.parse::<u64>().ok()).flatten()
    })
}

/// The VR player endpoint is the best stream resolver but can return
/// LOGIN_REQUIRED when YouTube rotates its bot checks. The public watch page
/// still embeds the duration, so use it as a metadata-only fallback.
fn watch_duration(id: &str) -> Result<u64, String> {
    let page = format!("https://www.youtube.com/watch?v={id}");
    let body = ureq::get(&page)
        .timeout(Duration::from_secs(15))
        .set("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124 Safari/537.36")
        .set("Accept-Language", "en-US,en;q=0.9")
        .set("Cookie", "SOCS=CAISEwgDEgk0ODE3Nzk3MjQaAmVuIAEaBgiA_LyaBg; CONSENT=YES+")
        .call()
        .map_err(|e| format!("watch page: {e}"))?
        .into_string()
        .map_err(|e| e.to_string())?;
    let seconds = page_number_after(&body, "lengthSeconds")
        .or_else(|| page_number_after(&body, "approxDurationMs").map(|ms| ms / 1000))
        .filter(|seconds| *seconds > 0)
        .ok_or("watch page did not contain a duration")?;
    Ok(seconds)
}

/// Resolve only the duration for imported online tracks whose JSON metadata
/// did not contain one (reuses cached `VrPlayerInfo` when available).
pub async fn video_duration(id: &str) -> Result<u64, String> {
    match vr_player_info(id, false).await {
        Ok(info) if info.duration_secs > 0 => Ok(info.duration_secs),
        primary_res => {
            let primary_err = primary_res.err();
            if let Some(ref e) = primary_err {
                if is_rate_limit_error(e) {
                    return Err(e.clone());
                }
            }
            let id = id.to_string();
            tauri::async_runtime::spawn_blocking(move || {
                watch_duration(&id).map_err(|fallback| match primary_err {
                    Some(p) => format!("player duration: {p}; {fallback}"),
                    None => fallback,
                })
            })
            .await
            .map_err(|e| format!("native yt duration worker failed: {e}"))?
        }
    }
}

/// Best playable stream URL via the `ANDROID_VR` client (capped at 96 kbps AAC
/// for smooth, stutter-free streaming; populates the full `VrPlayerInfo` cache
/// so downloading the track right after costs 0 extra YouTube API calls).
pub async fn stream_url(id: &str) -> Result<String, String> {
    let info = vr_player_info(id, false).await?;
    Ok(pick_audio_format(&info, Some(96))?.url.clone())
}

// ─── High-speed async parallel-range `.m4a` downloader ──────────────────────

fn safe_filename(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let t = cleaned.trim().trim_matches('.').to_string();
    if t.is_empty() { "Untitled".into() } else { t }
}

/// Lock-free positional write at exact file offset (`seek_write` on Windows),
/// avoiding full-file RAM buffering for long mixes.
#[cfg(target_os = "windows")]
fn write_all_at(file: &std::fs::File, mut data: &[u8], mut offset: u64) -> std::io::Result<()> {
    use std::os::windows::fs::FileExt;
    while !data.is_empty() {
        let n = file.seek_write(data, offset)?;
        if n == 0 {
            return Err(std::io::Error::new(std::io::ErrorKind::WriteZero, "short positional write"));
        }
        data = &data[n..];
        offset += n as u64;
    }
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn write_all_at(file: &std::fs::File, data: &[u8], offset: u64) -> std::io::Result<()> {
    use std::os::unix::fs::FileExt;
    file.write_all_at(data, offset)
}

async fn fetch_thumb_bytes(id: &str) -> Option<Vec<u8>> {
    let client = http_web().ok()?;
    let resp = client.get(thumb(id)).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let bytes = resp.bytes().await.ok()?;
    if bytes.is_empty() || bytes.len() > 2 * 1024 * 1024 {
        return None;
    }
    Some(bytes.to_vec())
}

struct SharedUrl {
    url: String,
    generation: u64,
}

fn is_canceled(dls: &DlState, id: &str) -> bool {
    dls.canceled.lock().unwrap_or_else(|e| e.into_inner()).contains(id)
}

fn emit_dl_progress(
    app: &tauri::AppHandle,
    id: &str,
    done: u64,
    total: u64,
    started: Instant,
    last_pct: &AtomicU64,
    last_emit_ms: &AtomicU64,
) {
    let Some(pct) = done.saturating_mul(100).checked_div(total) else { return };
    let pct = pct.min(100);
    let now_ms = started.elapsed().as_millis() as u64;
    let prev_pct = last_pct.load(Ordering::Relaxed);
    let prev_ms = last_emit_ms.load(Ordering::Relaxed);
    if pct == prev_pct && now_ms.saturating_sub(prev_ms) < 250 && pct < 100 {
        return;
    }
    last_pct.store(pct, Ordering::Relaxed);
    last_emit_ms.store(now_ms, Ordering::Relaxed);
    let secs = started.elapsed().as_secs_f64();
    let bps = if secs >= 0.08 { (done as f64 / secs) as u64 } else { 0 };
    if bps > 0 {
        yt_governor::update_live_dl_bps(bps);
    }
    let _ = app.emit("dl", serde_json::json!({ "id": id, "pct": pct, "bps": bps }));
}

/// Download a byte-range file in parallel bounded chunks (`&range=s-e` query param
/// for `googlevideo.com`, or HTTP `Range: bytes=s-e` for generic/test HTTP servers).
/// Only failed sub-ranges are retried; HTTP 403/410 calls `refresh_url` once per generation.
#[allow(clippy::too_many_arguments)]
async fn download_parallel_ranges<F, Fut>(
    initial_url: String,
    use_query_range: bool,
    total: u64,
    part_path: &Path,
    user_agent: &'static str,
    worker_count: usize,
    chunk_bytes: u64,
    cancel_check: Arc<dyn Fn() -> bool + Send + Sync>,
    on_progress: Arc<dyn Fn(u64) + Send + Sync>,
    refresh_url: Arc<F>,
) -> Result<u64, String>
where
    F: Fn() -> Fut + Send + Sync + 'static,
    Fut: std::future::Future<Output = Result<String, String>> + Send + 'static,
{
    let file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(part_path)
        .map_err(|e| e.to_string())?;
    file.set_len(total).map_err(|e| format!("preallocate: {e}"))?;
    let file = Arc::new(file);

    let mut ranges: Vec<(u64, u64)> = Vec::new();
    let mut off = 0u64;
    while off < total {
        let end = off.saturating_add(chunk_bytes).min(total) - 1;
        ranges.push((off, end));
        off = end + 1;
    }
    let ranges = Arc::new(ranges);
    let next_idx = Arc::new(AtomicUsize::new(0));
    let written_total = Arc::new(AtomicU64::new(0));
    let failed = Arc::new(AtomicBool::new(false));
    let shared_url = Arc::new(Mutex::new(SharedUrl { url: initial_url, generation: 0 }));
    let workers = worker_count.clamp(1, ranges.len().max(1));

    let mut handles = Vec::with_capacity(workers);
    for _ in 0..workers {
        let file = file.clone();
        let ranges = ranges.clone();
        let next_idx = next_idx.clone();
        let written_total = written_total.clone();
        let failed = failed.clone();
        let shared_url = shared_url.clone();
        let cancel_check = cancel_check.clone();
        let on_progress = on_progress.clone();
        let refresh_url = refresh_url.clone();

        handles.push(tauri::async_runtime::spawn(async move {
            loop {
                if failed.load(Ordering::Acquire) {
                    return Ok::<(), String>(());
                }
                if cancel_check() {
                    failed.store(true, Ordering::Release);
                    return Err("canceled".into());
                }
                let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                let Some(&(start, end)) = ranges.get(idx) else {
                    return Ok(());
                };
                let mut pos = start;
                let mut attempts = 0u32;
                while pos <= end {
                    if failed.load(Ordering::Acquire) {
                        return Ok(());
                    }
                    if cancel_check() {
                        failed.store(true, Ordering::Release);
                        return Err("canceled".into());
                    }
                    let (base_url, seen_gen) = {
                        let g = shared_url.lock().unwrap_or_else(|e| e.into_inner());
                        (g.url.clone(), g.generation)
                    };
                    let client = http_cdn_for(&base_url)?;
                    let _permit = yt_governor::acquire(Lane::MediaCdn).await;
                    let req = if use_query_range {
                        let ranged = with_query(&base_url, &format!("range={pos}-{end}"));
                        client.get(&ranged).header("User-Agent", user_agent)
                    } else {
                        client
                            .get(&base_url)
                            .header("User-Agent", user_agent)
                            .header("Range", format!("bytes={pos}-{end}"))
                    };
                    let resp = match req.send().await {
                        Ok(r) => r,
                        Err(e) => {
                            attempts += 1;
                            if attempts >= 4 {
                                failed.store(true, Ordering::Release);
                                return Err(format!("chunk fetch: {e}"));
                            }
                            sleep_async(Duration::from_millis(200 * attempts as u64 + jitter_ms(180))).await;
                            continue;
                        }
                    };
                    let status = resp.status().as_u16();
                    if is_rate_limit_status(status) {
                        let ra = parse_retry_after_secs(
                            resp.headers().get("retry-after").and_then(|v| v.to_str().ok()),
                        );
                        let wait = yt_governor::record_rate_limit(
                            Lane::MediaCdn,
                            ra,
                            &format!("CDN HTTP {status}"),
                        );
                        drop(_permit);
                        attempts += 1;
                        if attempts >= 4 || wait > Duration::from_secs(20) {
                            failed.store(true, Ordering::Release);
                            return Err(format!("stream fetch HTTP {status} Too Many Requests"));
                        }
                        sleep_async(wait).await;
                        continue;
                    }
                    if status == 403 || status == 410 {
                        drop(_permit);
                        attempts += 1;
                        if attempts >= 3 {
                            failed.store(true, Ordering::Release);
                            return Err(format!("stream fetch HTTP {status} (URL expired)"));
                        }
                        // Only re-resolve if a peer worker hasn't already bumped the generation.
                        let cur_gen = shared_url.lock().unwrap_or_else(|e| e.into_inner()).generation;
                        if cur_gen == seen_gen {
                            let fresh = refresh_url().await?;
                            let mut g = shared_url.lock().unwrap_or_else(|e| e.into_inner());
                            if g.generation == seen_gen {
                                g.url = fresh;
                                g.generation += 1;
                            }
                        }
                        continue;
                    }
                    if !resp.status().is_success() {
                        attempts += 1;
                        if attempts >= 3 {
                            failed.store(true, Ordering::Release);
                            return Err(format!("stream fetch HTTP {status}"));
                        }
                        sleep_async(Duration::from_millis(200 * attempts as u64 + jitter_ms(150))).await;
                        continue;
                    }
                    // If a non-googlevideo server ignored Range on a non-zero offset, abort cleanly.
                    if !use_query_range && pos > 0 && status != 206 {
                        failed.store(true, Ordering::Release);
                        return Err("server ignored Range request".into());
                    }

                    let mut resp = resp;
                    let mut read_err = None;
                    let mut got_this_try = 0u64;
                    while pos <= end {
                        if cancel_check() {
                            failed.store(true, Ordering::Release);
                            return Err("canceled".into());
                        }
                        match resp.chunk().await {
                            Ok(Some(bytes)) => {
                                if bytes.is_empty() {
                                    continue;
                                }
                                let remain = (end - pos + 1) as usize;
                                let slice = if bytes.len() > remain { &bytes[..remain] } else { &bytes[..] };
                                write_all_at(&file, slice, pos).map_err(|e| {
                                    failed.store(true, Ordering::Release);
                                    e.to_string()
                                })?;
                                let n = slice.len() as u64;
                                pos += n;
                                got_this_try += n;
                                let done = written_total.fetch_add(n, Ordering::Relaxed) + n;
                                on_progress(done);
                            }
                            Ok(None) => break,
                            Err(e) => {
                                read_err = Some(e.to_string());
                                break;
                            }
                        }
                    }

                    if pos > end {
                        yt_governor::record_success(Lane::MediaCdn);
                        break;
                    }
                    // Short/truncated chunk: only retry the remaining tail `pos..=end`.
                    if got_this_try == 0 || read_err.is_some() {
                        attempts += 1;
                    } else {
                        // Server voluntarily ended a sub-range after sending useful bytes; still bound retries.
                        attempts += 1;
                    }
                    if attempts >= 4 {
                        failed.store(true, Ordering::Release);
                        return Err(read_err.unwrap_or_else(|| "chunk ended early".into()));
                    }
                    sleep_async(Duration::from_millis(160 * attempts as u64 + jitter_ms(140))).await;
                }
            }
        }));
    }

    let mut first_err: Option<String> = None;
    for h in handles {
        match h.await {
            Ok(Ok(())) => {}
            Ok(Err(e)) if first_err.is_none() => first_err = Some(e),
            Ok(Err(e)) if e == "canceled" => first_err = Some(e),
            Err(e) if first_err.is_none() => first_err = Some(format!("download worker: {e}")),
            _ => {}
        }
    }
    if let Some(e) = first_err {
        return Err(e);
    }
    let mut f_ref = &*file;
    f_ref.flush().map_err(|e| e.to_string())?;
    let done = written_total.load(Ordering::Acquire);
    if done < total {
        return Err(format!("stream ended early ({done}/{total} bytes)"));
    }
    Ok(done)
}

async fn download_single_stream(
    app: &tauri::AppHandle,
    dls: &DlState,
    id: &str,
    mut info: VrPlayerInfo,
    max_kbps: Option<u64>,
    part_path: &Path,
    started: Instant,
) -> Result<u64, String> {
    let last_pct = AtomicU64::new(u64::MAX);
    let last_emit_ms = AtomicU64::new(0);
    let mut last_err = String::new();
    for attempt in 0..3 {
        if is_canceled(dls, id) {
            return Err("canceled".into());
        }
        if attempt > 0 {
            info = vr_player_info(id, true).await?;
        }
        let fmt = pick_audio_format(&info, max_kbps)?;
        let url = fmt.url.clone();
        let known_total = fmt.content_length.unwrap_or(0);
        let client = http_cdn_for(&url)?;
        let _permit = yt_governor::acquire(Lane::MediaCdn).await;
        let resp = match client.get(&url).header("User-Agent", info.user_agent).send().await {
            Ok(r) => r,
            Err(e) => {
                last_err = e.to_string();
                sleep_async(Duration::from_millis(200 * (attempt + 1) as u64 + jitter_ms(160))).await;
                continue;
            }
        };
        let status = resp.status().as_u16();
        if is_rate_limit_status(status) {
            let ra = parse_retry_after_secs(resp.headers().get("retry-after").and_then(|v| v.to_str().ok()));
            let wait = yt_governor::record_rate_limit(Lane::MediaCdn, ra, &format!("CDN HTTP {status}"));
            drop(_permit);
            last_err = format!("HTTP {status} Too Many Requests");
            if wait > Duration::from_secs(20) {
                return Err(format!("stream fetch: {last_err}"));
            }
            sleep_async(wait).await;
            continue;
        }
        if status == 403 || status == 410 {
            invalidate_player_cache(id);
            last_err = format!("HTTP {status} (stream URL expired)");
            continue;
        }
        if !resp.status().is_success() {
            last_err = format!("HTTP {status}");
            continue;
        }
        let total = resp.content_length().unwrap_or(known_total);
        let mut out = std::fs::File::create(part_path).map_err(|e| e.to_string())?;
        let mut resp = resp;
        let mut done: u64 = 0;
        let mut ok_read = true;
        while let Some(chunk) = match resp.chunk().await {
            Ok(c) => c,
            Err(e) => {
                last_err = format!("stream read: {e}");
                ok_read = false;
                None
            }
        } {
            if is_canceled(dls, id) {
                drop(out);
                return Err("canceled".into());
            }
            out.write_all(&chunk).map_err(|e| e.to_string())?;
            done += chunk.len() as u64;
            emit_dl_progress(app, id, done, total, started, &last_pct, &last_emit_ms);
        }
        out.flush().map_err(|e| e.to_string())?;
        if ok_read && (total == 0 || done >= total) && done > 0 {
            yt_governor::record_success(Lane::MediaCdn);
            return Ok(done);
        }
        if ok_read {
            last_err = "stream ended early".into();
        }
    }
    Err(format!("stream fetch: {last_err}"))
}

/// Download the best AAC stream to `<dir>/<title> [<id>].m4a` with title /
/// artist / album / cover tags. Uses pooled keep-alive async HTTP + parallel
/// `&range=` CDN chunks (1.5 MiB × 1–4 adaptive workers) + concurrent thumbnail
/// fetch + `lofty` tag write (no `yt-dlp` cold start, no lossy MP3 re-encode).
pub async fn download(
    app: tauri::AppHandle,
    dls: &DlState,
    id: &str,
    dir: &str,
    quality: &str,
) -> Result<String, String> {
    let started = Instant::now();
    // Respect caller's existing cancel flag (cleared once at yt_download entry).
    if is_canceled(dls, id) {
        return Err("canceled".into());
    }
    let info = vr_player_info(id, false).await?;
    let max_kbps = if quality == "best" || quality.is_empty() {
        None
    } else {
        quality.parse::<u64>().ok()
    };
    let fmt = pick_audio_format(&info, max_kbps)?.clone();
    let title = info.title.clone();
    let artist = info.artist.clone();

    let path = format!("{dir}/{} [{id}].m4a", safe_filename(&title));
    let part = format!("{path}.part");
    let part_path = PathBuf::from(&part);

    // Fetch cover thumbnail concurrently while audio chunks download (~0 ms added latency).
    let thumb_id = id.to_string();
    let thumb_task = tauri::async_runtime::spawn(async move { fetch_thumb_bytes(&thumb_id).await });

    let total = fmt.content_length.unwrap_or(0);
    let workers = yt_governor::chunks_per_download(total);
    let dl_res = if workers > 1 && total > 0 && is_googlevideo_url(&fmt.url) {
        let cancel_set = dls.canceled.clone_ref_check(id);
        let last_pct = Arc::new(AtomicU64::new(u64::MAX));
        let last_emit_ms = Arc::new(AtomicU64::new(0));
        let app_c = app.clone();
        let id_p = id.to_string();
        let on_progress = Arc::new(move |done: u64| {
            emit_dl_progress(&app_c, &id_p, done, total, started, &last_pct, &last_emit_ms);
        });
        let id_r = id.to_string();
        let refresh = Arc::new(move || {
            let id_r = id_r.clone();
            async move {
                let fresh_info = vr_player_info(&id_r, true).await?;
                Ok(pick_audio_format(&fresh_info, max_kbps)?.url.clone())
            }
        });
        download_parallel_ranges(
            fmt.url,
            true,
            total,
            &part_path,
            info.user_agent,
            workers,
            CDN_CHUNK_BYTES,
            cancel_set,
            on_progress,
            refresh,
        )
        .await
    } else {
        download_single_stream(&app, dls, id, info, max_kbps, &part_path, started).await
    };

    let bytes_done = match dl_res {
        Ok(b) => b,
        Err(e) => {
            let _ = std::fs::remove_file(&part_path);
            if e == "canceled" {
                dls.canceled.lock().unwrap_or_else(|x| x.into_inner()).remove(id);
            }
            return Err(e);
        }
    };

    if is_canceled(dls, id) {
        let _ = std::fs::remove_file(&part_path);
        dls.canceled.lock().unwrap_or_else(|x| x.into_inner()).remove(id);
        return Err("canceled".into());
    }

    let rename_part = part_path.clone();
    let rename_dst = PathBuf::from(&path);
    tauri::async_runtime::spawn_blocking(move || {
        crate::store::rename_retrying(&rename_part, &rename_dst).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())??;

    // Await already-in-flight cover art (usually done long before the audio finished).
    let cover = thumb_task.await.ok().flatten();
    let tag_path = path.clone();
    let tag_title = title.clone();
    let tag_artist = artist.clone();
    let _ = tauri::async_runtime::spawn_blocking(move || {
        write_tags_with_cover(&tag_path, &tag_title, &tag_artist, cover)
    })
    .await;

    let elapsed = started.elapsed();
    yt_governor::record_download_finished(bytes_done, elapsed);
    let final_bps = if elapsed.as_secs_f64() > 0.01 {
        (bytes_done as f64 / elapsed.as_secs_f64()) as u64
    } else {
        0
    };
    let _ = app.emit("dl", serde_json::json!({ "id": id, "pct": 100, "bps": final_bps }));
    Ok(path)
}

trait CancelCheckExt {
    fn clone_ref_check(&self, id: &str) -> Arc<dyn Fn() -> bool + Send + Sync>;
}

impl CancelCheckExt for Arc<Mutex<HashSet<String>>> {
    fn clone_ref_check(&self, id: &str) -> Arc<dyn Fn() -> bool + Send + Sync> {
        let set = self.clone();
        let id = id.to_string();
        Arc::new(move || set.lock().unwrap_or_else(|e| e.into_inner()).contains(&id))
    }
}

fn write_tags_with_cover(
    path: &str,
    title: &str,
    artist: &str,
    cover_jpeg: Option<Vec<u8>>,
) -> Result<(), String> {
    use lofty::config::WriteOptions;
    use lofty::picture::{MimeType, Picture, PictureType};
    use lofty::prelude::*;
    use lofty::probe::Probe;
    let mut tagged = Probe::open(path)
        .map_err(|e| e.to_string())?
        .read()
        .map_err(|e| e.to_string())?;
    let tag = match tagged.primary_tag_mut() {
        Some(t) => t,
        None => {
            let ty = tagged.primary_tag_type();
            tagged.insert_tag(lofty::tag::Tag::new(ty));
            tagged.primary_tag_mut().ok_or("no tag")?
        }
    };
    tag.set_title(title.to_string());
    tag.set_artist(artist.to_string());
    if let Some(bytes) = cover_jpeg {
        if !bytes.is_empty() {
            tag.push_picture(Picture::new_unchecked(
                PictureType::CoverFront,
                Some(MimeType::Jpeg),
                None,
                bytes,
            ));
        }
    }
    tagged
        .save_to_path(path, WriteOptions::default())
        .map_err(|e| e.to_string())
}

/// True when the native backend is the only option (Android: yt-dlp's glibc
/// binary cannot run on bionic).
pub fn forced() -> bool {
    cfg!(target_os = "android")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visitor_data_parser_extracts_valid_html_token() {
        let sample = r#"{"INNERTUBE_CONTEXT":{"client":{"visitorData":"Cgt1bml0VGVzdFRva2VuMTIz"}}}"#;
        assert_eq!(
            extract_visitor_from_html(sample).as_deref(),
            Some("Cgt1bml0VGVzdFRva2VuMTIz")
        );
        let long_tok = format!("Cgt{}", "A".repeat(600));
        assert!(is_valid_visitor_token(&long_tok));
        assert_eq!(extract_visitor_from_html("not json"), None);
        assert!(!is_valid_visitor_token("short"));
        assert!(!is_valid_visitor_token("bad token with spaces"));
    }

    #[test]
    fn url_helpers_detect_ip_family_clen_and_extend_threshold() {
        let v4 = "https://rr1---sn-abc.googlevideo.com/videoplayback?clen=4194304&ip=203.0.113.5";
        let v6 = "https://rr1---sn-abc.googlevideo.com/videoplayback?clen=12345&ip=2001%3Adb8%3A%3A1";
        assert!(is_googlevideo_url(v4));
        assert!(!is_googlevideo_url("https://example.com/file.m4a"));
        assert_eq!(url_wants_ipv6(v4), Some(false));
        assert_eq!(url_wants_ipv6(v6), Some(true));
        assert_eq!(parse_clen(v4), Some(4_194_304));

        // 16/20 on page 1 (>=75%) avoids wasting a 2nd continuation RTT.
        assert!(!should_extend_page(16, 20, 0));
        assert!(should_extend_page(10, 20, 0));
        // Explicit offset > 0 always fetches full requested page.
        assert!(should_extend_page(35, 20, 20));
    }

    #[test]
    fn parallel_range_download_reassembles_exact_bytes_and_handles_truncation() {
        use sha2::{Digest, Sha256};

        // 640 KiB deterministic payload split into 5 × 128 KiB chunks across 3 workers.
        let payload: Vec<u8> = (0..(640 * 1024usize))
            .map(|i| ((i.wrapping_mul(31) ^ (i >> 7)) & 0xFF) as u8)
            .collect();
        let expected_hash = format!("{:x}", Sha256::digest(&payload));

        let server = tiny_http::Server::http("127.0.0.1:0").expect("bind loopback");
        let addr = server.server_addr().to_ip().unwrap();
        let url = format!("http://{addr}/videoplayback?clen={}", payload.len());
        let data = Arc::new(payload);
        let hits = Arc::new(AtomicUsize::new(0));
        let injected_short = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));

        let srv_data = data.clone();
        let srv_hits = hits.clone();
        let srv_short = injected_short.clone();
        let srv_stop = stop.clone();
        let srv_thread = std::thread::spawn(move || {
            while !srv_stop.load(Ordering::Relaxed) {
                let Ok(Some(req)) = server.recv_timeout(Duration::from_millis(50)) else {
                    continue;
                };
                srv_hits.fetch_add(1, Ordering::Relaxed);
                let q = req.url().split_once('?').map(|(_, q)| q).unwrap_or("");
                let range_str = q.split('&').find_map(|kv| kv.strip_prefix("range=")).unwrap_or("");
                let (s, e) = range_str.split_once('-').unwrap();
                let start: usize = s.parse().unwrap();
                let end: usize = e.parse().unwrap();
                let slice = if start == 128 * 1024 && !srv_short.swap(true, Ordering::SeqCst) {
                    // Simulate transient truncated chunk on first request for chunk #1
                    &srv_data[start..(start + 32 * 1024)]
                } else {
                    &srv_data[start..=end.min(srv_data.len() - 1)]
                };
                let resp = tiny_http::Response::from_data(slice.to_vec()).with_status_code(200);
                let _ = req.respond(resp);
            }
        });

        let out = std::env::temp_dir().join(format!("mp-parallel-dl-{}.part", std::process::id()));
        let _ = std::fs::remove_file(&out);
        let out_c = out.clone();
        let url_c = url.clone();
        let total = data.len() as u64;

        let done = tauri::async_runtime::block_on(async move {
            download_parallel_ranges(
                url_c.clone(),
                true,
                total,
                &out_c,
                "MusicPlayerTest/1.0",
                3,
                128 * 1024,
                Arc::new(|| false),
                Arc::new(|_| {}),
                Arc::new(move || {
                    let u = url_c.clone();
                    async move { Ok(u) }
                }),
            )
            .await
        })
        .expect("parallel download ok");

        stop.store(true, Ordering::Relaxed);
        let _ = srv_thread.join();

        assert_eq!(done, total);
        let actual = std::fs::read(&out).unwrap();
        let _ = std::fs::remove_file(&out);
        assert_eq!(actual.len(), data.len());
        assert_eq!(format!("{:x}", Sha256::digest(&actual)), expected_hash);
        // 5 chunks + 1 tail-resume request for the intentionally truncated chunk #1 = 6 hits.
        assert_eq!(hits.load(Ordering::Relaxed), 6);
    }

    #[test]
    #[ignore = "explicit live YouTube search & parallel-range download benchmark"]
    fn live_youtube_speed_smoke() {
        tauri::async_runtime::block_on(async {
            let tmp = std::env::temp_dir().join(format!("mp-yt-bench-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&tmp);
            std::fs::create_dir_all(&tmp).unwrap();
            init_storage(tmp.join("storage"));

            let t0 = Instant::now();
            let (b1, c1) = search_bundle("yoasobi idol", 20, 8, true, true)
                .await
                .expect("cold unified search ok");
            let cold_ms = t0.elapsed().as_millis();
            assert!(!c1);
            assert!(!b1.videos.is_empty(), "expected video results");

            let t1 = Instant::now();
            let (b2, c2) = search_bundle("  YOASOBI   Idol ", 20, 8, true, true)
                .await
                .expect("warm unified search ok");
            let warm_us = t1.elapsed().as_micros();
            assert!(c2);
            assert_eq!(b1.videos.len(), b2.videos.len());

            // Benchmark stream resolve + parallel-range .m4a download on the repo's
            // standard public test video (same default as `audio.rs` smoke test).
            let vid = std::env::var("MUSICPLAYER_TEST_VIDEO").unwrap_or_else(|_| "dQw4w9WgXcQ".into());
            let t_vd = Instant::now();
            let vd = visitor_data_async().await.expect("visitorData ok");
            let vd_ms = t_vd.elapsed().as_millis();
            assert!(is_valid_visitor_token(&vd));

            // Resolve player info once (measures API latency + warms VrPlayerInfo cache).
            let t_res = Instant::now();
            let info = vr_player_info(&vid, false).await.expect("vr_player_info ok");
            let res_ms = t_res.elapsed().as_millis();
            let t_res_warm = Instant::now();
            let _ = vr_player_info(&vid, false).await.expect("cached vr_player_info ok");
            let res_warm_us = t_res_warm.elapsed().as_micros();

            // Download full .m4a using parallel &range= chunks + concurrent thumbnail + lofty tags
            // (portable across both `native` and `src-tauri` test targets).
            let fmt = pick_audio_format(&info, None).expect("audio/mp4 format").clone();
            let total = fmt.content_length.expect("content_length known");
            let workers = yt_governor::chunks_per_download(total);
            let dl_dir = tmp.join("dl");
            std::fs::create_dir_all(&dl_dir).unwrap();
            let saved_path = dl_dir.join(format!("{} [{}].m4a", safe_filename(&info.title), vid));
            let part_path = dl_dir.join(format!("{} [{}].m4a.part", safe_filename(&info.title), vid));
            let t_dl = Instant::now();
            let tid = vid.clone();
            let thumb_h = tauri::async_runtime::spawn(async move { fetch_thumb_bytes(&tid).await });
            let rid = vid.clone();
            let bytes = download_parallel_ranges(
                fmt.url.clone(),
                true,
                total,
                &part_path,
                crate::stream::YT_UA,
                workers,
                CDN_CHUNK_BYTES,
                Arc::new(|| false),
                Arc::new(|_| {}),
                Arc::new(move || {
                    let rid = rid.clone();
                    async move {
                        let fresh = vr_player_info(&rid, true).await?;
                        Ok(pick_audio_format(&fresh, None)?.url.clone())
                    }
                }),
            )
            .await
            .expect("native parallel download ok");
            std::fs::rename(&part_path, &saved_path).unwrap();
            let cover = thumb_h.await.ok().flatten();
            let saved_str = saved_path.to_string_lossy().into_owned();
            write_tags_with_cover(&saved_str, &info.title, &info.artist, cover).expect("lofty tags ok");
            let dl_ms = t_dl.elapsed().as_millis().max(1);
            let mbps = (bytes as f64 / (1024.0 * 1024.0)) / (dl_ms as f64 / 1000.0);
            let dur = crate::audio::local_duration(&saved_str).expect("rodio/symphonia decodes m4a");
            let snap = yt_governor::snapshot();
            println!(
                "BENCH_OK: search_cold={}ms (v={}, p={}, ch={}) search_cached={}us visitor={}ms resolve={}ms resolve_cached={}us workers={} dl={}ms bytes={} speed={:.2}MB/s decoded_dur={}s (meta={}s) api_calls={} cache_hits={} rl_hits={}",
                cold_ms,
                b1.videos.len(),
                b1.playlists.len(),
                b1.channel.is_some(),
                warm_us,
                vd_ms,
                res_ms,
                res_warm_us,
                workers,
                dl_ms,
                bytes,
                mbps,
                dur,
                info.duration_secs,
                snap.api_calls,
                snap.cache_hits,
                snap.rate_limit_hits
            );
            assert!(bytes > 100_000);
            assert!(dur > 10);
            assert_eq!(snap.rate_limit_hits, 0, "expected 0 rate-limit hits");
            let _ = std::fs::remove_dir_all(&tmp);
        });
    }
}
