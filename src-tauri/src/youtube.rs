//! YouTube integration via the yt-dlp CLI — flat-playlist extraction for
//! search/playlists and multi-client rotation to dodge bot checks. Stream URLs
//! are resolved on demand and cached (they expire server-side), so a track the
//! user already looked at starts instantly.

use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::io::BufRead;
use std::process::{Child, Command, Stdio};

/// Every URL that reaches yt-dlp goes through here first.
///
/// yt-dlp takes the URL as a POSITIONAL argument, and a positional that starts
/// with `-` is parsed as an OPTION instead. Options like `--config-locations`,
/// `--paths`, `--load-info-json` or `--exec` then hand control of the process to
/// whoever supplied the string. That string is not always the user typing in a
/// box: Google-Drive sync bundles carry `follows[]`, and each follow's `url` is
/// fed straight to `yt_playlist` on a timer. Requiring a real YouTube https URL
/// makes the `-…` shape unrepresentable, and the `--` in the argv lists below is
/// the second lock on the same door.
pub fn check_yt_url(url: &str) -> Result<(), String> {
    const HOSTS: [&str; 6] = [
        "https://www.youtube.com/",
        "https://youtube.com/",
        "https://m.youtube.com/",
        "https://music.youtube.com/",
        "https://youtu.be/",
        "https://www.youtu.be/",
    ];
    if url.len() > 2048 {
        return Err("URL too long".into());
    }
    // A control character would let a crafted value break out of a log line or
    // an argv boundary on some shells; none can appear in a legitimate URL.
    if url.chars().any(|c| c.is_control()) {
        return Err("invalid URL".into());
    }
    if HOSTS.iter().any(|h| url.starts_with(h)) {
        Ok(())
    } else {
        Err("only YouTube links are supported".into())
    }
}

/// yt-dlp video ids are exactly 11 chars of [A-Za-z0-9_-]. Anything else is
/// either a bug or an attempt to smuggle an option/path through the id.
pub fn check_yt_id(id: &str) -> Result<(), String> {
    if id.len() == 11 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        Ok(())
    } else {
        Err("invalid video id".into())
    }
}

/// Piped on Windows, yt-dlp prints in the ANSI code page and drops what it cannot
/// encode. A path holding `é` was not valid UTF-8 and one holding `藤` came back
/// altered, so a finished download looked failed and was retried with every client.
const YTDLP_UTF8: [&str; 2] = ["--encoding", "utf-8"];

#[allow(unused_mut)]
fn sys_cmd(prog: &str) -> Command {
    let mut cmd = Command::new(prog);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd
}
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, State};

/// Resolved stream URLs stay valid for hours on googlevideo; keep them well
/// under that so we never hand rodio a dead link.
const RESOLVE_TTL: Duration = Duration::from_secs(45 * 60);
/// Permanently unavailable videos (deleted, private, geo-blocked, Music Premium)
/// are cached negatively so repeated clicks, retries, or stream re-resolvers
/// return immediately instead of spawning yt-dlp in a loop and flooding logs.
const UNAVAILABLE_TTL: Duration = Duration::from_secs(30 * 60);
const MAX_RESOLVE_CACHE: usize = 512;

/// Prefer AAC-in-mp4: rodio/symphonia decodes it (opus/webm is unsupported).
const FORMAT: &str = "bestaudio[ext=m4a]/bestaudio[acodec^=mp4a]/bestaudio[acodec=aac]/best[ext=mp4]";

#[derive(Default, Clone)]
pub struct YtState {
    cache: Arc<Mutex<HashMap<String, (Instant, String)>>>, // shared cache, cheap clones for blocking workers
    failed: Arc<Mutex<HashMap<String, (Instant, String)>>>, // negative cache for permanently unavailable IDs
}

/// Live download processes, so the frontend can cancel them.
#[derive(Clone, Default)]
pub struct DlState {
    pub procs: Arc<Mutex<HashMap<String, Arc<Mutex<Child>>>>>,
    pub canceled: Arc<Mutex<HashSet<String>>>,
}

#[derive(Clone, Debug, Serialize)]
pub struct OnlineTrack {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub duration_secs: u64,
    pub thumbnail: String,
    /// View count when the flat-playlist entry carries one (search results do,
    /// some playlist dumps don't) — powers the mini-YouTube result cards.
    pub views: Option<u64>,
}

#[derive(Clone, Serialize)]
pub struct PlaylistImport {
    pub title: String,
    pub tracks: Vec<OnlineTrack>,
}

/// User-facing yt-dlp configuration (fed by the setup wizard / Settings via
/// `yt_config`): explicit binary path + optional browser to take cookies from
/// (the script's anti-bot option). Auto-detection fills `bin` when unset.
#[derive(Default, Clone)]
pub struct YtCfg {
    bin: Arc<Mutex<Option<String>>>,
    explicit_bin: Arc<Mutex<bool>>,
    cookies: Arc<Mutex<String>>, // browser name for --cookies-from-browser, "" = off
    extra_args: Arc<Mutex<Vec<String>>>, // validated download-only options
}

/// Prefer the built-in pure-Rust YouTube engine (`VISIONOS` / `ANDROID_VR` / `IOS` + `rustypipe`)
/// on desktop when the user has not explicitly configured `yt-dlp`, browser cookies, or custom
/// download flags. Avoids spawning subprocesses and keeps downloads 5–10× faster.
fn prefer_native_windows(cfg: &YtCfg) -> bool {
    if crate::ytnative::forced() {
        return true;
    }
    if !cfg!(any(target_os = "windows", target_os = "linux")) {
        return false;
    }
    let explicit = *cfg.explicit_bin.lock().unwrap_or_else(|e| e.into_inner());
    let has_cookies = !cfg.cookies.lock().unwrap_or_else(|e| e.into_inner()).is_empty();
    let has_args = !cfg.extra_args.lock().unwrap_or_else(|e| e.into_inner()).is_empty();
    !explicit && !has_cookies && !has_args
}

/// Detect an installed JavaScript runtime (`deno`, `node`, `bun`, `quickjs`) so
/// `yt-dlp 2026+` can solve YouTube's EJS `n`-challenge cleanly (critical when
/// browser cookies are linked, because `yt-dlp` only enables `deno` by default
/// and ignores `node` unless `--js-runtimes` is explicitly passed).
fn detect_js_runtime() -> Option<(&'static str, String)> {
    static CACHED: OnceLock<Option<(&'static str, String)>> = OnceLock::new();
    CACHED
        .get_or_init(|| {
            let exe_dir = current_exe_dir();
            let managed = managed_bin_dir();
            let runtimes: &[(&str, &str)] = &[
                ("deno", "deno"),
                ("node", "node"),
                ("bun", "bun"),
                ("quickjs", "qjs"),
            ];
            for &(kind, bin_name) in runtimes {
                let mut candidates = tool_candidates_for(bin_name, None, exe_dir.as_deref(), &managed);
                if cfg!(target_os = "windows") && kind == "node" {
                    candidates.push(r"C:\Program Files\nodejs\node.exe".into());
                    candidates.push(r"C:\Program Files (x86)\nodejs\node.exe".into());
                } else if cfg!(target_os = "linux") && kind == "node" {
                    candidates.push("/usr/bin/node".into());
                    candidates.push("/usr/local/bin/node".into());
                }
                if kind == "bun" {
                    if let Ok(home) = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")) {
                        let b = if cfg!(target_os = "windows") {
                            format!("{home}\\.bun\\bin\\bun.exe")
                        } else {
                            format!("{home}/.bun/bin/bun")
                        };
                        candidates.push(b);
                    }
                }
                for cand in candidates {
                    let has_sep = cand.contains('/') || cand.contains('\\');
                    if has_sep && !std::path::Path::new(&cand).is_file() {
                        continue;
                    }
                    let ok = sys_cmd(&cand)
                        .arg("--version")
                        .output()
                        .map(|o| o.status.success())
                        .unwrap_or(false);
                    if ok {
                        return Some((kind, cand));
                    }
                }
            }
            None
        })
        .clone()
}

/// `yt-dlp` added `--js-runtimes` and `--remote-components` in release
/// `2025.11.12` (external JS solver). Passing those flags to older distro
/// packages (e.g. Ubuntu 24.04's `2024.04.09`) causes an immediate CLI syntax
/// error (`no such option: --js-runtimes`).
fn ytdlp_version_supports_ejs(ver: &str) -> bool {
    let mut parts = ver.trim().split('.');
    let Some(y) = parts.next().and_then(|s| s.parse::<u32>().ok()) else { return false; };
    let Some(m) = parts.next().and_then(|s| s.parse::<u32>().ok()) else { return false; };
    let d = parts.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
    (y, m, d) >= (2025, 11, 12)
}

fn ytdlp_supports_js_runtimes(bin: &str) -> bool {
    static CACHE: OnceLock<Mutex<HashMap<String, bool>>> = OnceLock::new();
    let map = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let key = policy_key(bin);
    if let Some(&cached) = map.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return cached;
    }
    let supported = check_bin(bin)
        .map(|v| ytdlp_version_supports_ejs(&v))
        .unwrap_or(false);
    map.lock().unwrap_or_else(|e| e.into_inner()).insert(key, supported);
    supported
}

fn apply_js_runtime_args(bin: &str, cmd: &mut Command, remote_ejs: bool) {
    if !ytdlp_supports_js_runtimes(bin) {
        return;
    }
    if let Some((kind, path)) = detect_js_runtime() {
        let has_sep = path.contains('/') || path.contains('\\');
        if has_sep {
            cmd.arg("--js-runtimes").arg(format!("{kind}:{path}"));
        } else {
            cmd.arg("--js-runtimes").arg(kind);
        }
    }
    if remote_ejs {
        cmd.arg("--remote-components").arg("ejs:github");
    }
}

fn parse_custom_args(raw: &str) -> Result<Vec<String>, String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut quote = None;
    let mut escaped = false;
    for ch in raw.chars() {
        if escaped { current.push(ch); escaped = false; continue; }
        if ch == '\\' && quote != Some('\'') { escaped = true; continue; }
        if matches!(ch, '\'' | '"') {
            if quote == Some(ch) { quote = None; }
            else if quote.is_none() { quote = Some(ch); }
            else { current.push(ch); }
            continue;
        }
        if ch.is_whitespace() && quote.is_none() {
            if !current.is_empty() { args.push(std::mem::take(&mut current)); }
        } else { current.push(ch); }
    }
    if escaped { current.push('\\'); }
    if quote.is_some() { return Err("Custom yt-dlp arguments contain an unclosed quote".into()); }
    if !current.is_empty() { args.push(current); }
    if args.len() > 32 || raw.len() > 1500 { return Err("Custom yt-dlp arguments are too long".into()); }
    const BLOCKED: [&str; 18] = [
        "--exec", "--exec-before-download", "--plugin-dirs", "--load-plugins",
        "--cookies", "--cookies-from-browser", "--output", "-o", "--paths", "-p",
        "--print", "--progress-template", "--newline", "--audio-format", "--audio-quality",
        "--ffmpeg-location", "--config-locations", "--encoding",
    ];
    for arg in &args {
        let option = arg.split('=').next().unwrap_or("").to_ascii_lowercase();
        if BLOCKED.contains(&option.as_str()) {
            return Err(format!("Custom yt-dlp option is managed or unsafe: {option}"));
        }
    }
    Ok(args)
}

/// Record yt-dlp failures in the shared, redacted and rotating diagnostics log.
pub fn dbg_log(msg: &str) {
    let _ = crate::diagnostics::record("error", "youtube", "yt_dlp", msg);
}

/// Routine progress: it must not read as a failure in the diagnostics panel.
fn dbg_info(msg: &str) {
    let _ = crate::diagnostics::record("info", "youtube", "yt_dlp", msg);
}

/// Remember binaries blocked by Windows Smart App Control / WDAC (`os error 4551`)
/// or AppLocker (`os error 1260`) for this session so the app stops re-spawning
/// or re-downloading them in a loop.
static POLICY_BLOCKED: std::sync::OnceLock<Mutex<HashSet<String>>> = std::sync::OnceLock::new();

fn policy_key(path: &str) -> String {
    path.trim().to_ascii_lowercase()
}

fn remember_policy_blocked(path: &str) {
    let set = POLICY_BLOCKED.get_or_init(|| Mutex::new(HashSet::new()));
    set.lock().unwrap_or_else(|e| e.into_inner()).insert(policy_key(path));
}

fn is_remembered_blocked(path: &str) -> bool {
    let Some(set) = POLICY_BLOCKED.get() else { return false };
    set.lock().unwrap_or_else(|e| e.into_inner()).contains(&policy_key(path))
}

fn is_policy_blocked_err(err: &std::io::Error) -> bool {
    matches!(err.raw_os_error(), Some(4551 | 1260))
}

fn is_policy_blocked_msg(msg: &str) -> bool {
    msg.contains("4551")
        || msg.contains("1260")
        || msg.to_ascii_lowercase().contains("application control policy")
}

fn check_bin(path: &str) -> Result<String, String> {
    if is_remembered_blocked(path) {
        return Err("Blocked by Windows Application Control policy (os error 4551) — built-in Rust engine active".into());
    }
    let out = sys_cmd(path)
        .arg(if path.to_ascii_lowercase().contains("ffmpeg") || path.to_ascii_lowercase().contains("ffprobe") { "-version" } else { "--version" })
        .output()
        .map_err(|e| {
            if is_policy_blocked_err(&e) {
                remember_policy_blocked(path);
                format!("Blocked by Windows Application Control policy ({e})")
            } else {
                e.to_string()
            }
        })?;
    if !out.status.success() {
        return Err("binary returned an error".into());
    }
    Ok(String::from_utf8_lossy(&out.stdout).lines().next().unwrap_or("").trim().to_string())
}

enum ToolState {
    Ready(String, String),
    Blocked(String, String),
    Missing,
}

#[derive(Clone, Debug, Serialize)]
pub struct DependencyItem {
    pub id: String,
    pub label: String,
    pub installed: bool,
    pub blocked: bool,
    pub detail: String,
    pub version: String,
    pub path: String,
    #[serde(default)]
    pub bundled: bool,
    pub managed: bool,
    pub can_install: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct DependencyReport {
    pub items: Vec<DependencyItem>,
    pub managed_dir: String,
}

fn managed_bin_dir() -> String {
    let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_default();
    if cfg!(target_os = "windows") { format!("{home}\\AppData\\Local\\MusicPlayer\\bin") }
    else { format!("{home}/.local/bin") }
}

fn current_exe_dir() -> Option<std::path::PathBuf> {
    std::env::current_exe().ok()?.parent().map(|p| p.to_path_buf())
}

/// Directories inspected FIRST for media binaries bundled directly with the app:
/// `<exe_dir>\bin` (NSIS install & staged release layout) then `<exe_dir>`.
fn bundled_bin_dirs_for(exe_dir: Option<&std::path::Path>) -> Vec<std::path::PathBuf> {
    match exe_dir {
        Some(dir) => vec![dir.join("bin"), dir.to_path_buf()],
        None => Vec::new(),
    }
}

fn bundled_bin_dirs() -> Vec<std::path::PathBuf> {
    bundled_bin_dirs_for(current_exe_dir().as_deref())
}

fn norm_cmp_path(p: &str) -> String {
    let s = p.trim().replace('/', "\\");
    let stripped = s.strip_prefix(r"\\?\").unwrap_or(&s);
    if cfg!(target_os = "windows") {
        stripped.trim_end_matches('\\').to_ascii_lowercase()
    } else {
        stripped.trim_end_matches('\\').to_string()
    }
}

fn is_path_in_dirs(path: &str, dirs: &[std::path::PathBuf]) -> bool {
    let Some(parent) = std::path::Path::new(path).parent() else {
        return false;
    };
    let np = norm_cmp_path(&parent.to_string_lossy());
    if np.is_empty() {
        return false;
    }
    dirs.iter().any(|d| norm_cmp_path(&d.to_string_lossy()) == np)
}

fn tool_candidates_for(
    name: &str,
    ytdlp: Option<&str>,
    exe_dir: Option<&std::path::Path>,
    managed_dir: &str,
) -> Vec<String> {
    let file = if cfg!(target_os = "windows") { format!("{name}.exe") } else { name.to_string() };
    let mut candidates = Vec::new();
    // 1. Bundled app-adjacent binaries always take highest priority.
    for dir in bundled_bin_dirs_for(exe_dir) {
        candidates.push(dir.join(&file).to_string_lossy().into_owned());
    }
    // 2. Sibling next to the active yt-dlp binary (e.g. user custom override).
    if let Some(bin) = ytdlp {
        if let Some(parent) = std::path::Path::new(bin).parent() {
            if !parent.as_os_str().is_empty() {
                candidates.push(parent.join(&file).to_string_lossy().into_owned());
            }
        }
    }
    // 3. Managed private folder fallback, then system PATH.
    if !managed_dir.is_empty() {
        candidates.push(std::path::Path::new(managed_dir).join(&file).to_string_lossy().into_owned());
    }
    candidates.push(name.to_string());
    if cfg!(target_os = "windows") {
        candidates.push(file);
    }
    candidates
}

fn probe_candidates(candidates: Vec<String>) -> ToolState {
    let mut seen = HashSet::new();
    let mut blocked: Option<(String, String)> = None;
    for path in candidates {
        if !seen.insert(policy_key(&path)) {
            continue;
        }
        let has_sep = path.contains('/') || path.contains('\\');
        if has_sep && !std::path::Path::new(&path).exists() {
            continue;
        }
        match check_bin(&path) {
            Ok(version) => return ToolState::Ready(path, version),
            Err(e) if is_policy_blocked_msg(&e) => {
                if blocked.is_none() {
                    blocked = Some((path, e));
                }
            }
            Err(_) => {}
        }
    }
    match blocked {
        Some((path, detail)) => ToolState::Blocked(path, detail),
        None => ToolState::Missing,
    }
}

fn detect_tool_state(name: &str, ytdlp: Option<&str>) -> ToolState {
    let exe_dir = current_exe_dir();
    let managed = managed_bin_dir();
    probe_candidates(tool_candidates_for(name, ytdlp, exe_dir.as_deref(), &managed))
}

fn dependency_report(cfg: &YtCfg) -> DependencyReport {
    let configured = cfg.bin.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let yt = match configured {
        Some(path) => match check_bin(&path) {
            Ok(version) => ToolState::Ready(path, version),
            Err(e) if is_policy_blocked_msg(&e) => ToolState::Blocked(path, e),
            Err(_) => detect_bin_state(),
        },
        None => detect_bin_state(),
    };
    let yt_path = match &yt {
        ToolState::Ready(path, _) | ToolState::Blocked(path, _) => Some(path.as_str()),
        ToolState::Missing => None,
    };
    let ffmpeg = detect_tool_state("ffmpeg", yt_path);
    let ffprobe = detect_tool_state("ffprobe", yt_path);
    let managed_dir = managed_bin_dir();
    let bundled_dirs = bundled_bin_dirs();
    let item = |id: &str, label: &str, found: ToolState| {
        let supported = cfg!(target_os = "windows") || cfg!(target_os = "linux") || id == "yt-dlp";
        match found {
            ToolState::Ready(path, version) => {
                // Check bundled BEFORE managed because NSIS installs into `%LOCALAPPDATA%\MusicPlayer\bin`.
                let bundled = is_path_in_dirs(&path, &bundled_dirs);
                let managed = !bundled && !managed_dir.is_empty() && norm_cmp_path(&path).starts_with(&norm_cmp_path(&managed_dir));
                DependencyItem {
                    id: id.into(),
                    label: label.into(),
                    installed: true,
                    blocked: false,
                    detail: if bundled { "Bundled with Music Player".into() } else { String::new() },
                    bundled,
                    managed,
                    version,
                    path,
                    can_install: supported && !bundled,
                }
            }
            ToolState::Blocked(path, detail) => {
                let bundled = is_path_in_dirs(&path, &bundled_dirs);
                let managed = !bundled && !managed_dir.is_empty() && norm_cmp_path(&path).starts_with(&norm_cmp_path(&managed_dir));
                DependencyItem {
                    id: id.into(),
                    label: label.into(),
                    installed: false,
                    blocked: true,
                    detail,
                    bundled,
                    managed,
                    version: String::new(),
                    path,
                    can_install: false,
                }
            }
            ToolState::Missing => DependencyItem {
                id: id.into(),
                label: label.into(),
                installed: false,
                blocked: false,
                detail: String::new(),
                bundled: false,
                managed: false,
                version: String::new(),
                path: String::new(),
                can_install: supported,
            },
        }
    };
    DependencyReport {
        items: vec![
            item("yt-dlp", "yt-dlp", yt),
            item("ffmpeg", "FFmpeg", ffmpeg),
            item("ffprobe", "FFprobe", ffprobe),
        ],
        managed_dir,
    }
}

/// Candidate locations ordered by priority: bundled `<exe_dir>\bin` and `<exe_dir>`
/// FIRST, then managed private folder, then PATH / portable drive fallbacks.
fn scan_bins_with(exe_dir: Option<&std::path::Path>, home: &str) -> Vec<String> {
    let mut c = Vec::new();
    let file = if cfg!(target_os = "windows") { "yt-dlp.exe" } else { "yt-dlp" };
    for dir in bundled_bin_dirs_for(exe_dir) {
        c.push(dir.join(file).to_string_lossy().into_owned());
    }
    if cfg!(target_os = "windows") {
        c.push(format!("{home}\\AppData\\Local\\MusicPlayer\\bin\\yt-dlp.exe"));
        c.push("yt-dlp.exe".to_string()); // PATH lookup
    }
    c.push("yt-dlp".to_string());
    c.push(format!("{home}/.local/bin/yt-dlp"));
    if let Ok(rd) = std::fs::read_dir(format!("{home}/Desktop")) {
        for e in rd.filter_map(Result::ok) {
            c.push(e.path().join("bin/yt-dlp").to_string_lossy().into_owned());
        }
    }
    for media_root in ["/run/media", "/run/host/run/media"] {
        if let Ok(users) = std::fs::read_dir(media_root) {
            for u in users.filter_map(Result::ok) {
                if let Ok(drives) = std::fs::read_dir(u.path()) {
                    for d in drives.filter_map(Result::ok) {
                        if let Ok(tops) = std::fs::read_dir(d.path()) {
                            for t in tops.filter_map(Result::ok) {
                                c.push(t.path().join("bin/yt-dlp").to_string_lossy().into_owned());
                            }
                        }
                    }
                }
            }
        }
    }
    c.push("/home/linuxbrew/.linuxbrew/bin/yt-dlp".into());
    c.push("/run/host/home/linuxbrew/.linuxbrew/bin/yt-dlp".into());
    c
}

fn scan_bins() -> Vec<String> {
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_default();
    let exe_dir = current_exe_dir();
    scan_bins_with(exe_dir.as_deref(), &home)
}

fn detect_bin_state() -> ToolState {
    probe_candidates(scan_bins())
}

fn detect_bin() -> Option<(String, String)> {
    match detect_bin_state() {
        ToolState::Ready(p, v) => Some((p, v)),
        _ => None,
    }
}

fn verify_file_sha256(path: &std::path::Path, expected_hex: &str) -> Result<(), String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let mut f = std::fs::File::open(path).map_err(|e| format!("checksum open failed: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf).map_err(|e| format!("checksum read failed: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let actual = format!("{:x}", hasher.finalize());
    if actual != expected_hex.to_ascii_lowercase() {
        return Err(format!("checksum mismatch (expected {expected_hex}, got {actual})"));
    }
    Ok(())
}

fn fetch_ytdlp_sha256(agent: &ureq::Agent, asset: &str) -> Option<String> {
    let sums = agent
        .get("https://github.com/yt-dlp/yt-dlp/releases/latest/download/SHA2-256SUMS")
        .set("User-Agent", "MusicPlayer")
        .call()
        .ok()?
        .into_string()
        .ok()?;
    sums.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        let name = parts.next()?.trim_start_matches('*');
        if name == asset && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            Some(hash.to_ascii_lowercase())
        } else {
            None
        }
    })
}

/// Download the self-contained yt-dlp standalone into ~/.local/bin/yt-dlp and
/// mark it executable. Runs when no yt-dlp is found on the system (e.g. the
/// external drive that held the binary was unplugged) so the app heals itself.
/// The `*_linux` PyInstaller builds bundle their own Python — no system deps.
fn install_bin() -> Result<String, String> {
    use std::sync::OnceLock;
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    let _guard = LOCK.get_or_init(|| Mutex::new(())).lock().unwrap_or_else(|e| e.into_inner());
    // Another thread may have installed it while we waited on the lock.
    if let Some((p, _)) = detect_bin() {
        return Ok(p);
    }
    // HOME is a Linux/macOS thing; Windows GUI apps get USERPROFILE.
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .map_err(|_| "no home directory".to_string())?;
    let (asset, dir, dest_name) = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => ("yt-dlp.exe", format!("{home}\\AppData\\Local\\MusicPlayer\\bin"), "yt-dlp.exe"),
        ("macos", _) => ("yt-dlp_macos", format!("{home}/.local/bin"), "yt-dlp"),
        ("linux", "x86_64") => ("yt-dlp_linux", format!("{home}/.local/bin"), "yt-dlp"),
        ("linux", "aarch64") => ("yt-dlp_linux_aarch64", format!("{home}/.local/bin"), "yt-dlp"),
        ("linux", "arm") => ("yt-dlp_linux_armv7l", format!("{home}/.local/bin"), "yt-dlp"),
        (os, arch) => return Err(format!("no prebuilt yt-dlp for {os}/{arch}")),
    };
    let url = format!("https://github.com/yt-dlp/yt-dlp/releases/latest/download/{asset}");
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {dir}: {e}"))?;
    let dest = std::path::Path::new(&dir).join(dest_name).to_string_lossy().into_owned();
    if std::path::Path::new(&dest).exists() {
        match check_bin(&dest) {
            Ok(_) => return Ok(dest),
            Err(e) if is_policy_blocked_msg(&e) => {
                return Err(format!("yt-dlp is blocked by Windows Application Control ({e}) — built-in Rust engine remains active"));
            }
            Err(_) => {}
        }
    }
    let tmp = format!("{dest}.part"); // download aside, rename in — never a half file
    dbg_info(&format!("installing yt-dlp from {url}"));
    // Timeouts are mandatory here: ensure_bin → install_bin sits on the path of
    // EVERY search, playlist fetch and download, and this runs while holding the
    // global install lock. A blackholed connection used to hang forever and take
    // every later YouTube command down with it. (The Windows ffmpeg fetch below
    // already did this — install_bin was simply never given the same treatment.)
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(120))
        .build();
    let expected_sha = fetch_ytdlp_sha256(&agent, asset);
    let resp = agent.get(&url).set("User-Agent", "MusicPlayer").call().map_err(|e| format!("download failed: {e}"))?;
    {
        let mut reader = resp.into_reader();
        let mut f = std::fs::File::create(&tmp).map_err(|e| format!("cannot write {tmp}: {e}"))?;
        std::io::copy(&mut reader, &mut f).map_err(|e| format!("download interrupted: {e}"))?;
    }
    if let Some(expected) = expected_sha {
        if let Err(e) = verify_file_sha256(std::path::Path::new(&tmp), &expected) {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("yt-dlp {e}"));
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("cannot make yt-dlp executable: {e}"))?;
    }
    crate::store::rename_retrying(std::path::Path::new(&tmp), std::path::Path::new(&dest))
        .map_err(|e| format!("cannot finalize {dest}: {e}"))?;
    // Prove it actually runs before trusting it. If blocked by Windows Smart App
    // Control (os error 4551), keep the path remembered as blocked to avoid loops.
    check_bin(&dest).map_err(|e| {
        if !is_policy_blocked_msg(&e) {
            let _ = std::fs::remove_file(&dest);
        }
        format!("downloaded yt-dlp did not run: {e}")
    })?;
    dbg_info(&format!("yt-dlp installed at {dest}"));
    Ok(dest)
}

fn find_named(root: &std::path::Path, name: &str) -> Option<std::path::PathBuf> {
    walkdir::WalkDir::new(root)
        .into_iter()
        .filter_map(Result::ok)
        .find(|e| e.file_type().is_file() && e.file_name() == name)
        .map(|e| e.path().to_path_buf())
}

/// Download a static ffmpeg + ffprobe into ~/.local/bin (needed for the mp3
/// conversion and thumbnail embedding). Extracts the .tar.xz with the system
/// `tar` so we don't pull an xz decoder into the build. No-op if ffmpeg is
/// already present there.
fn install_ffmpeg() -> Result<String, String> {
    use std::sync::OnceLock;
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    let _guard = LOCK.get_or_init(|| Mutex::new(())).lock().unwrap_or_else(|e| e.into_inner());
    // Windows: yt-dlp's own static FFmpeg builds. Landing next to yt-dlp.exe
    // matters — yt-dlp auto-detects binaries in its own folder, so downloads
    // convert to mp3 without any PATH or --ffmpeg-location cooperation.
    // Without this, EVERY Windows download died at postprocessing ("ffmpeg
    // not found") and the silent fallback engine littered raw m4a/mp4/webm.
    if cfg!(target_os = "windows") {
        return install_ffmpeg_windows();
    }
    // johnvansickle ships LINUX static builds only — downloading one on
    // macOS produced an unusable binary (and re-downloaded it on every
    // call). Fail with an actionable message instead.
    if !cfg!(target_os = "linux") {
        return Err("automatic ffmpeg install is Linux/Windows-only — install ffmpeg (ffmpeg.org) and make sure it is on PATH".into());
    }
    let home = std::env::var("HOME").map_err(|_| "no HOME directory".to_string())?;
    let dir = format!("{home}/.local/bin");
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {dir}: {e}"))?;
    let ff = format!("{dir}/ffmpeg");
    if check_bin(&ff).is_ok() {
        return Ok(ff);
    }
    let asset = match std::env::consts::ARCH {
        "x86_64" => "ffmpeg-release-amd64-static.tar.xz",
        "aarch64" => "ffmpeg-release-arm64-static.tar.xz",
        other => return Err(format!("no static ffmpeg for this CPU ({other})")),
    };
    let url = format!("https://johnvansickle.com/ffmpeg/releases/{asset}");
    let tmp = std::env::temp_dir().join("mp-ffmpeg.tar.xz");
    let ex = std::env::temp_dir().join("mp-ffmpeg-extract");
    dbg_info(&format!("installing ffmpeg from {url}"));
    let resp = ureq::get(&url)
        .timeout(Duration::from_secs(60))
        .call()
        .map_err(|e| format!("ffmpeg download failed: {e}"))?;
    {
        let mut reader = resp.into_reader();
        let mut f = std::fs::File::create(&tmp).map_err(|e| format!("cannot write {tmp:?}: {e}"))?;
        std::io::copy(&mut reader, &mut f).map_err(|e| format!("ffmpeg download interrupted: {e}"))?;
    }
    let _ = std::fs::remove_dir_all(&ex);
    std::fs::create_dir_all(&ex).map_err(|e| e.to_string())?;
    let ok = sys_cmd("tar")
        .arg("-xJf")
        .arg(&tmp)
        .arg("-C")
        .arg(&ex)
        .status()
        .map_err(|e| format!("cannot run tar to unpack ffmpeg: {e}"))?
        .success();
    if !ok {
        return Err("tar failed to extract ffmpeg".into());
    }
    for name in ["ffmpeg", "ffprobe"] {
        if let Some(found) = find_named(&ex, name) {
            let dest = format!("{dir}/{name}");
            std::fs::copy(&found, &dest).map_err(|e| format!("cannot install {name}: {e}"))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o755));
            }
        }
    }
    let _ = std::fs::remove_file(&tmp);
    let _ = std::fs::remove_dir_all(&ex);
    check_bin(&ff).map_err(|e| format!("installed ffmpeg did not run: {e}"))?;
    dbg_info(&format!("ffmpeg installed at {ff}"));
    Ok(ff)
}

/// Windows twin of the Linux path below: fetch yt-dlp's static FFmpeg build
/// (zip) and drop ffmpeg.exe + ffprobe.exe next to yt-dlp.exe. Windows 10+
/// ships bsdtar as tar.exe, which extracts zip natively — no zip crate.
fn install_ffmpeg_windows() -> Result<String, String> {
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .map_err(|_| "no home directory".to_string())?;
    let dir = format!("{home}\\AppData\\Local\\MusicPlayer\\bin");
    let ff = format!("{dir}\\ffmpeg.exe");
    if std::path::Path::new(&ff).exists() {
        match check_bin(&ff) {
            Ok(_) => return Ok(ff),
            Err(e) if is_policy_blocked_msg(&e) => {
                return Err(format!("ffmpeg is blocked by Windows Application Control ({e}) — skipped re-download; built-in Rust engine remains active"));
            }
            Err(_) => {}
        }
    }
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {dir}: {e}"))?;
    let url = "https://github.com/yt-dlp/FFmpeg-Builds/releases/latest/download/ffmpeg-master-latest-win64-gpl.zip";
    let tmp = std::env::temp_dir().join("mp-ffmpeg.zip");
    let ex = std::env::temp_dir().join("mp-ffmpeg-extract");
    dbg_info(&format!("installing ffmpeg from {url}"));
    // Connect/read timeouts (NOT an overall cap — the zip is ~200 MB): if
    // github.com is blackholed, fail fast instead of hanging every download
    // start behind the install lock.
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(std::time::Duration::from_secs(15))
        .timeout_read(std::time::Duration::from_secs(60))
        .build();
    let expected_sha = agent
        .get("https://api.github.com/repos/yt-dlp/FFmpeg-Builds/releases/latest")
        .set("User-Agent", "MusicPlayer")
        .set("Accept", "application/vnd.github+json")
        .call()
        .ok()
        .and_then(|r| r.into_json::<Value>().ok())
        .and_then(|j| {
            j["assets"].as_array()?.iter().find_map(|a| {
                if a["name"].as_str() == Some("ffmpeg-master-latest-win64-gpl.zip") {
                    a["digest"].as_str()?.strip_prefix("sha256:").map(|s| s.to_ascii_lowercase())
                } else {
                    None
                }
            })
        })
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()));
    let resp = agent.get(url).set("User-Agent", "MusicPlayer").call().map_err(|e| format!("ffmpeg download failed: {e}"))?;
    {
        let mut reader = resp.into_reader();
        let mut f = std::fs::File::create(&tmp).map_err(|e| format!("cannot write {tmp:?}: {e}"))?;
        std::io::copy(&mut reader, &mut f).map_err(|e| format!("ffmpeg download interrupted: {e}"))?;
    }
    if let Some(expected) = expected_sha {
        if let Err(e) = verify_file_sha256(&tmp, &expected) {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("ffmpeg archive {e}"));
        }
    }
    let _ = std::fs::remove_dir_all(&ex);
    std::fs::create_dir_all(&ex).map_err(|e| e.to_string())?;
    let ok = sys_cmd("tar")
        .arg("-xf")
        .arg(&tmp)
        .arg("-C")
        .arg(&ex)
        .status()
        .map_err(|e| format!("cannot run tar to unpack ffmpeg: {e}"))?
        .success();
    if !ok {
        return Err("tar failed to extract ffmpeg".into());
    }
    for name in ["ffmpeg.exe", "ffprobe.exe"] {
        if let Some(found) = find_named(&ex, name) {
            let dest = format!("{dir}\\{name}");
            std::fs::copy(&found, &dest).map_err(|e| format!("cannot install {name}: {e}"))?;
        }
    }
    let _ = std::fs::remove_file(&tmp);
    let _ = std::fs::remove_dir_all(&ex);
    check_bin(&ff).map_err(|e| format!("installed ffmpeg did not run: {e}"))?;
    dbg_info(&format!("ffmpeg installed at {ff}"));
    Ok(ff)
}

/// Locate an already-installed, non-blocked yt-dlp without triggering a silent
/// network download. Used on Windows automatic fallback paths so searches and
/// playback never drop unsigned executables behind the user's back.
fn ensure_bin_existing(cfg: &YtCfg) -> Result<String, String> {
    {
        let guard = cfg.bin.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(b) = guard.as_ref() {
            let has_sep = b.contains('/') || b.contains('\\');
            if !is_remembered_blocked(b) && (!has_sep || std::path::Path::new(b).exists()) {
                return Ok(b.clone());
            }
        }
    }
    match detect_bin_state() {
        ToolState::Ready(p, _) => {
            *cfg.bin.lock().unwrap_or_else(|e| e.into_inner()) = Some(p.clone());
            Ok(p)
        }
        ToolState::Blocked(_, detail) => Err(detail),
        ToolState::Missing => Err("yt-dlp not installed (built-in Rust engine used instead)".into()),
    }
}

fn ensure_bin(cfg: &YtCfg) -> Result<String, String> {
    ensure_bin_existing(cfg)
}

#[derive(Clone, Debug, Serialize)]
pub struct BrowserInfo {
    pub browser: String,
    pub profiles: Vec<String>,
    pub source: String, // "system" | "flatpak"
}

/// Which browsers (and profiles) exist on this machine — shown in the cookies
/// consent dialog so the user knows what they are actually picking.
#[tauri::command]
pub async fn detect_browsers() -> Vec<BrowserInfo> {
    #[cfg(target_os = "windows")]
    {
        let dir = |key: &str| std::env::var(key).map(std::path::PathBuf::from).unwrap_or_default();
        browsers_in(&dir("LOCALAPPDATA"), &dir("APPDATA"))
    }
    #[cfg(target_os = "linux")]
    {
        let home = std::env::var("HOME").map(std::path::PathBuf::from).unwrap_or_default();
        let cfg = std::env::var("XDG_CONFIG_HOME")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| home.join(".config"));
        browsers_in_linux(&home, &cfg)
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        Vec::new()
    }
}

/// What yt-dlp can use: it looks for a folder under `Profiles`, or a full path. The
/// `Name=` shown in Firefox matches neither. A profile without cookies is useless
/// here (Firefox keeps an empty "default" next to the real one).
fn firefox_profiles(firefox: &std::path::Path, ini: &str) -> Vec<String> {
    let profiles = firefox.join("Profiles");
    ini.lines()
        .filter_map(|line| line.trim().strip_prefix("Path="))
        .map(|path| {
            if cfg!(target_os = "windows") {
                firefox.join(path.replace('/', "\\"))
            } else {
                firefox.join(path.replace('\\', "/"))
            }
        })
        .filter(|folder| folder.join("cookies.sqlite").exists())
        .map(|folder| match folder.strip_prefix(&profiles) {
            Ok(name) => name.to_string_lossy().into_owned(),
            Err(_) => folder.to_string_lossy().into_owned(),
        })
        .collect()
}

#[cfg(target_os = "linux")]
fn browsers_in_linux(home: &std::path::Path, cfg: &std::path::Path) -> Vec<BrowserInfo> {
    let mut out = Vec::new();
    for (firefox, source) in [
        (home.join(".mozilla/firefox"), "system"),
        (home.join(".var/app/org.mozilla.firefox/.mozilla/firefox"), "flatpak"),
    ] {
        if let Ok(ini) = std::fs::read_to_string(firefox.join("profiles.ini")) {
            let profiles = firefox_profiles(&firefox, &ini);
            if !profiles.is_empty() {
                out.push(BrowserInfo {
                    browser: "firefox".into(),
                    profiles,
                    source: source.into(),
                });
            }
        }
    }
    for (name, base, source) in [
        ("chrome", cfg.join("google-chrome"), "system"),
        ("chromium", cfg.join("chromium"), "system"),
        ("brave", cfg.join("BraveSoftware/Brave-Browser"), "system"),
        ("edge", cfg.join("microsoft-edge"), "system"),
        ("vivaldi", cfg.join("vivaldi"), "system"),
        ("chrome", home.join(".var/app/com.google.Chrome/config/google-chrome"), "flatpak"),
        ("chromium", home.join(".var/app/org.chromium.Chromium/config/chromium"), "flatpak"),
        ("brave", home.join(".var/app/com.brave.Browser/config/BraveSoftware/Brave-Browser"), "flatpak"),
    ] {
        if !base.join("Default").exists() {
            continue;
        }
        let mut profiles = vec!["Default".to_string()];
        if let Ok(entries) = std::fs::read_dir(&base) {
            profiles.extend(
                entries
                    .filter_map(Result::ok)
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .filter(|n| n.starts_with("Profile ")),
            );
        }
        out.push(BrowserInfo {
            browser: name.into(),
            profiles,
            source: source.into(),
        });
    }
    if cfg.join("opera").exists() {
        out.push(BrowserInfo {
            browser: "opera".into(),
            profiles: vec!["Default".to_string()],
            source: "system".into(),
        });
    }
    out
}

fn browsers_in(local: &std::path::Path, roaming: &std::path::Path) -> Vec<BrowserInfo> {
    let system = |browser: &str, profiles: Vec<String>| BrowserInfo {
        browser: browser.into(),
        profiles,
        source: "system".into(),
    };
    let mut out = Vec::new();

    let firefox = roaming.join(r"Mozilla\Firefox");
    if let Ok(ini) = std::fs::read_to_string(firefox.join("profiles.ini")) {
        let profiles = firefox_profiles(&firefox, &ini);
        if !profiles.is_empty() {
            out.push(system("firefox", profiles));
        }
    }

    // Chromium family: profile directories ("Default", "Profile N").
    for (name, base) in [
        ("chrome", r"Google\Chrome\User Data"),
        ("chromium", r"Chromium\User Data"),
        ("brave", r"BraveSoftware\Brave-Browser\User Data"),
        ("edge", r"Microsoft\Edge\User Data"),
        ("vivaldi", r"Vivaldi\User Data"),
    ] {
        let base = local.join(base);
        if !base.join("Default").exists() {
            continue;
        }
        let mut profiles = vec!["Default".to_string()];
        if let Ok(entries) = std::fs::read_dir(&base) {
            profiles.extend(
                entries
                    .filter_map(Result::ok)
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .filter(|n| n.starts_with("Profile ")),
            );
        }
        out.push(system(name, profiles));
    }

    // Opera keeps its one profile directly in this folder.
    if roaming.join(r"Opera Software\Opera Stable").exists() {
        out.push(system("opera", vec!["Default".to_string()]));
    }
    out
}

/// Set (or auto-detect when `path` is empty) the yt-dlp binary + the cookies
/// browser. Returns "path (version)" so the UI can show what's active.
#[tauri::command]
pub async fn yt_config(cfg: State<'_, YtCfg>, path: String, cookies: String, args: String, auto_install: Option<bool>) -> Result<String, String> {
    let parsed_args = parse_custom_args(&args)?;
    *cfg.cookies.lock().unwrap_or_else(|e| e.into_inner()) = cookies.trim().to_lowercase();
    *cfg.extra_args.lock().unwrap_or_else(|e| e.into_inner()) = parsed_args;
    let p = path.trim();
    *cfg.explicit_bin.lock().unwrap_or_else(|e| e.into_inner()) = !p.is_empty();
    if !p.is_empty() {
        let v = check_bin(p).map_err(|e| format!("“{p}”: {e}"))?;
        *cfg.bin.lock().unwrap_or_else(|e| e.into_inner()) = Some(p.to_string());
        return Ok(format!("{p} ({v})"));
    }
    // No explicit path: use a system yt-dlp if present; only auto-download when
    // the caller explicitly passed auto_install = Some(true).
    let (found, v) = match detect_bin_state() {
        ToolState::Ready(p, v) => (p, v),
        ToolState::Blocked(_, detail) => return Err(detail),
        ToolState::Missing if auto_install.unwrap_or(false) => {
            let p = install_bin()?;
            let v = check_bin(&p).unwrap_or_default();
            (p, v)
        },
        ToolState::Missing => return Err("yt-dlp is optional — built-in Rust engine is active (install in Settings → Dependencies)".into()),
    };
    *cfg.bin.lock().unwrap_or_else(|e| e.into_inner()) = Some(found.clone());
    Ok(format!("{found} ({v})"))
}

/// Force-download the standalone yt-dlp (Settings → “Install yt-dlp”). Returns
/// "path (version)". Reuses a system copy if one is already present.
#[tauri::command]
pub async fn yt_install(cfg: State<'_, YtCfg>) -> Result<String, String> {
    let path = install_bin()?;
    let v = check_bin(&path).unwrap_or_default();
    *cfg.bin.lock().unwrap_or_else(|e| e.into_inner()) = Some(path.clone());
    // Downloads also need ffmpeg for the mp3 conversion — grab it too so the
    // one button gives a fully working setup. A failure here is non-fatal
    // (search/stream still work), so it's only appended to the status.
    let ff = match install_ffmpeg() {
        Ok(_) => " + ffmpeg".to_string(),
        Err(e) => format!(" (ffmpeg not installed: {e})"),
    };
    Ok(format!("{path} ({v}){ff}"))
}

#[tauri::command]
pub async fn dependency_status(cfg: State<'_, YtCfg>) -> Result<DependencyReport, String> {
    Ok(dependency_report(&cfg))
}

#[tauri::command]
pub async fn dependency_install(cfg: State<'_, YtCfg>, dependency: String) -> Result<DependencyReport, String> {
    match dependency.as_str() {
        "yt-dlp" => {
            let path = install_bin()?;
            *cfg.bin.lock().unwrap_or_else(|e| e.into_inner()) = Some(path);
        },
        "ffmpeg" | "ffprobe" => { install_ffmpeg()?; },
        "all" => {
            let path = install_bin()?;
            *cfg.bin.lock().unwrap_or_else(|e| e.into_inner()) = Some(path);
            install_ffmpeg()?;
        },
        _ => return Err(format!("unknown dependency: {dependency}")),
    }
    Ok(dependency_report(&cfg))
}

fn run_ytdlp_raw(bin: &str, args: &[&str], cookies: Option<&str>, remote_ejs: bool) -> Result<String, String> {
    let mut cmd = sys_cmd(bin);
    cmd.args(YTDLP_UTF8);
    apply_js_runtime_args(bin, &mut cmd, remote_ejs);
    cmd.args(args);
    if let Some(c) = cookies {
        cmd.arg("--cookies-from-browser").arg(c);
    }
    let out = cmd
        .output()
        .map_err(|e| format!("cannot run yt-dlp: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let msg = err
            .lines()
            .rev()
            .find(|l| l.contains("ERROR"))
            .or_else(|| err.lines().last())
            .unwrap_or("yt-dlp failed");
        return Err(msg.to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn run_ytdlp(cfg: &YtCfg, args: &[&str]) -> Result<String, String> {
    let bin = ensure_bin(cfg)?;
    let cookies = cfg.cookies.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if cookies.is_empty() {
        return match run_ytdlp_raw(&bin, args, None, false) {
            Ok(o) => Ok(o),
            Err(first) if first.to_ascii_lowercase().contains("format is not available") => {
                run_ytdlp_raw(&bin, args, None, true).map_err(|_| first)
            }
            Err(e) => Err(e),
        };
    }
    // With browser cookies: first try bundled EJS + JS runtime, then auto-fetch EJS
    // components if YouTube rotated n-challenge; only drop cookies if non-rate-limit fails.
    match run_ytdlp_raw(&bin, args, Some(&cookies), false) {
        Ok(o) => Ok(o),
        Err(first) if crate::yt_governor::is_rate_limit_error(&first) => Err(first),
        Err(first) => match run_ytdlp_raw(&bin, args, Some(&cookies), true) {
            Ok(o) => Ok(o),
            Err(second) if crate::yt_governor::is_rate_limit_error(&second) => Err(second),
            Err(_) => run_ytdlp_raw(&bin, args, None, false).map_err(|_| first),
        },
    }
}

fn track_from_json(v: &Value) -> Option<OnlineTrack> {
    let id = v["id"].as_str()?.to_string();
    // Prefer the extractor's own thumbnail URL (hq720.jpg?sqp=…): the bare
    // hand-built /vi/<id>/mqdefault.jpg form is exactly the one that never
    // painted on the user's engines (Android WebView AND desktop WebKitGTK),
    // while the ?sqp= form — what playlist cards use — renders everywhere.
    // Same alignment as v0.22.14 did for the rustypipe path. mqdefault stays
    // as the fallback when the flat entry carries no thumbnails array.
    let mut thumbnail = best_thumb(v);
    if thumbnail.is_empty() {
        thumbnail = format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg");
    }
    Some(OnlineTrack {
        title: v["title"].as_str().unwrap_or("Untitled").to_string(),
        artist: v["uploader"]
            .as_str()
            .or_else(|| v["channel"].as_str())
            .unwrap_or("Unknown Artist")
            .to_string(),
        duration_secs: v["duration"].as_f64().unwrap_or(0.0) as u64,
        views: v["view_count"].as_u64(),
        id,
        thumbnail,
    })
}

fn flat_extract(cfg: &YtCfg, target: &str) -> Result<Vec<Value>, String> {
    // Default player clients: yt-dlp keeps those working; forcing android/web
    // intermittently yields zero formats/entries these days.
    let out = run_ytdlp(cfg, &["--flat-playlist", "-j", "--no-warnings", "--", target])?;
    Ok(out
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .collect())
}

/// Impulse-response recommendations: given what you've been listening to, we
/// put together a sensible YouTube seed and let yt-dlp do a search. The browser
/// cookies (same setting as downloads) mean the results are traffic-signed to
/// your Google account, so suggestions are the same ones YouTube shows you
/// when you're signed in on the web.
///   Frontend sends the distinct artist/title of the last few distinct plays
///   (dedup), and we return a merged, deduped deduplicated track list.
#[tauri::command]
pub async fn yt_recommendations(
    cfg: State<'_, YtCfg>,
    seeds: Vec<String>,
) -> Result<Vec<OnlineTrack>, String> {
    let seeds: Vec<String> = seeds
        .into_iter()
        .map(|s| s.trim().to_lowercase())
        .filter(|s| s.chars().count() >= 2)
        .take(3)
        .collect();
    if seeds.is_empty() {
        return Ok(Vec::new());
    }
    // Fetch up to 3 seeds concurrently via the rate-limit-paced native search cache
    // instead of sequentially (~2-3× faster Home feed load with zero 429 burst).
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut out = Vec::new();
    let native_first = prefer_native_windows(&cfg);
    let mut handles = Vec::with_capacity(seeds.len());
    for s in seeds {
        let cfg_c = cfg.inner().clone();
        handles.push(tauri::async_runtime::spawn(async move {
            if native_first {
                match crate::ytnative::search(&s, 15, 0).await {
                    Ok(tracks) => return tracks,
                    Err(e) if crate::yt_governor::is_rate_limit_error(&e) => return Vec::new(),
                    Err(_) => {}
                }
            }
            let s_blk = s.clone();
            let cfg_blk = cfg_c.clone();
            let dlp = tauri::async_runtime::spawn_blocking(move || {
                crate::yt_governor::wait_blocking(crate::yt_governor::Lane::Search);
                let tab = format!("ytsearch15:{s_blk}");
                flat_extract(&cfg_blk, &tab).map(|entries| {
                    entries.iter().filter_map(track_from_json).collect::<Vec<_>>()
                })
            })
            .await
            .ok()
            .and_then(Result::ok);
            if let Some(tracks) = dlp {
                return tracks;
            }
            if !native_first {
                if let Ok(tracks) = crate::ytnative::search(&s, 15, 0).await {
                    return tracks;
                }
            }
            Vec::new()
        }));
    }
    for h in handles {
        if let Ok(tracks) = h.await {
            for t in tracks {
                if seen.insert(t.id.clone()) {
                    out.push(t);
                }
            }
        }
    }
    Ok(out)
}

/// Unified YouTube search returning `(videos, playlists, top_channel, was_cached, elapsed_ms)`.
/// On the default pure-Rust Windows path, fetches all three from **1 single** Innertube
/// request (`YouTubeItem`) with TTL caching & single-flight dedup (instead of 3 duplicate
/// calls + multi-page unfiltered continuations).
pub async fn yt_search_bundle(
    cfg: &YtCfg,
    query: String,
    video_limit: u32,
    playlist_limit: u32,
    include_videos: bool,
    include_playlists: bool,
) -> Result<(Vec<OnlineTrack>, Vec<PlaylistHit>, Option<Channel>, bool, u32), String> {
    let q = query.trim().to_string();
    if q.is_empty() {
        return Ok((Vec::new(), Vec::new(), None, true, 0));
    }
    let started = Instant::now();
    let vlim = video_limit.clamp(1, 100);
    let plim = playlist_limit.clamp(0, 50);
    if prefer_native_windows(cfg) {
        match crate::ytnative::search_bundle(&q, vlim, plim, include_videos, include_playlists).await {
            Ok((b, cached)) => {
                let elapsed = started.elapsed();
                crate::yt_governor::record_search_timing(elapsed, cached);
                return Ok((
                    b.videos,
                    b.playlists,
                    b.channel,
                    cached,
                    elapsed.as_millis().min(u32::MAX as u128) as u32,
                ));
            }
            Err(e) if crate::ytnative::forced() || crate::yt_governor::is_rate_limit_error(&e) => {
                return Err(e);
            }
            Err(_) => {}
        }
    }
    // Explicit yt-dlp / cookies fallback (always off the async executor).
    let cfg_v = cfg.clone();
    let q_v = q.clone();
    let hv = tauri::async_runtime::spawn(async move {
        if !include_videos {
            return Ok(Vec::new());
        }
        let target = format!("ytsearch{vlim}:{q_v}");
        let range = format!("1:{vlim}");
        let res = tauri::async_runtime::spawn_blocking(move || {
            crate::yt_governor::wait_blocking(crate::yt_governor::Lane::Search);
            let out = run_ytdlp(&cfg_v, &["--flat-playlist", "-j", "--no-warnings", "-I", &range, "--", &target])?;
            Ok::<_, String>(
                out.lines()
                    .filter_map(|l| serde_json::from_str::<Value>(l).ok())
                    .filter_map(|v| track_from_json(&v))
                    .collect(),
            )
        })
        .await
        .map_err(|e| e.to_string())?;
        match res {
            Ok(v) => Ok(v),
            Err(e) if crate::yt_governor::is_rate_limit_error(&e) => {
                crate::yt_governor::record_rate_limit(crate::yt_governor::Lane::Search, None, &e);
                Err(e)
            }
            Err(e) => crate::ytnative::search(&q_v, vlim, 0).await.map_err(|ne| format!("{e} | {ne}")),
        }
    });
    let cfg_p = cfg.clone();
    let q_p = q.clone();
    let hp = tauri::async_runtime::spawn(async move {
        if !include_playlists || plim == 0 {
            return Vec::new();
        }
        let page = format!("https://www.youtube.com/results?search_query={}&sp=EgIQAw%3D%3D", url_encode(&q_p));
        let range = format!("1:{plim}");
        let res = tauri::async_runtime::spawn_blocking(move || {
            crate::yt_governor::wait_blocking(crate::yt_governor::Lane::Search);
            let out = run_ytdlp(&cfg_p, &["--flat-playlist", "-j", "--no-warnings", "-I", &range, "--", &page])?;
            Ok::<_, String>(
                out.lines()
                    .filter_map(|l| serde_json::from_str::<Value>(l).ok())
                    .filter_map(|v| {
                        let url = v["url"].as_str()?.to_string();
                        if !url.contains("list=") { return None; }
                        Some(PlaylistHit {
                            title: v["title"].as_str().unwrap_or("Untitled playlist").to_string(),
                            author: v["uploader"].as_str().or_else(|| v["channel"].as_str()).unwrap_or("").to_string(),
                            thumbnail: best_thumb(&v),
                            count: v["playlist_count"].as_u64().unwrap_or(0),
                            url,
                        })
                    })
                    .collect(),
            )
        })
        .await
        .ok()
        .and_then(Result::ok);
        match res {
            Some(v) => v,
            None => crate::ytnative::search_playlists(&q_p, plim, 0).await.unwrap_or_default(),
        }
    });
    let q_c = q;
    let hc = tauri::async_runtime::spawn(async move {
        crate::ytnative::channel_search(&q_c).await.ok().flatten()
    });
    let vids = hv.await.map_err(|e| e.to_string())??;
    let pls = hp.await.unwrap_or_default();
    let ch = hc.await.unwrap_or(None);
    let elapsed = started.elapsed();
    crate::yt_governor::record_search_timing(elapsed, false);
    Ok((vids, pls, ch, false, elapsed.as_millis().min(u32::MAX as u128) as u32))
}

/// The public YouTube trending feed, flat-extracted like a search. No native
/// YouTube removed the old `/feed/trending` endpoint. Resolve this optional home
/// section through the supported search path, which also retains the native
/// fallback when yt-dlp is unavailable or rejected.
#[tauri::command]
pub async fn yt_trending(
    cfg: State<'_, YtCfg>,
    limit: Option<u32>,
    region: Option<String>,
) -> Result<Vec<OnlineTrack>, String> {
    let n = limit.unwrap_or(12).clamp(1, 50);
    let region = region.unwrap_or_default();
    let region = region.trim();
    let query = if region.is_empty() {
        "trending music".to_string()
    } else {
        format!("trending music {region}")
    };
    yt_search(cfg, query, Some(n), Some(0)).await
}

#[tauri::command]
pub async fn yt_search(
    cfg: State<'_, YtCfg>,
    query: String,
    limit: Option<u32>,
    offset: Option<u32>,
) -> Result<Vec<OnlineTrack>, String> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let n = limit.unwrap_or(20).clamp(1, 100);
    let off = offset.unwrap_or(0).min(900);
    // Pagination: ask the search "playlist" only for the requested slice —
    // yt-dlp walks results lazily, so page 1 stays as cheap as before.
    if prefer_native_windows(&cfg) {
        match crate::ytnative::search(q, n, off).await {
            Ok(v) => return Ok(v),
            Err(e) if crate::ytnative::forced() || crate::yt_governor::is_rate_limit_error(&e) => {
                return Err(e);
            }
            Err(_) => {}
        }
    }
    let cfg_c = cfg.inner().clone();
    let q_owned = q.to_string();
    let attempt = tauri::async_runtime::spawn_blocking(move || -> Result<Vec<OnlineTrack>, String> {
        crate::yt_governor::wait_blocking(crate::yt_governor::Lane::Search);
        let total = off + n;
        let target = format!("ytsearch{total}:{q_owned}");
        let range = format!("{}:{}", off + 1, total);
        let out = run_ytdlp(
            &cfg_c,
            &["--flat-playlist", "-j", "--no-warnings", "-I", &range, "--", &target],
        )?;
        Ok(out
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter_map(|v| track_from_json(&v))
            .collect())
    })
    .await
    .map_err(|e| e.to_string())?;
    match attempt {
        Ok(v) => Ok(v),
        Err(e) if crate::yt_governor::is_rate_limit_error(&e) => {
            crate::yt_governor::record_rate_limit(crate::yt_governor::Lane::Search, None, &e);
            Err(e)
        }
        Err(e) => crate::ytnative::search(q, n, off).await.map_err(|ne| format!("{e} | {ne}")),
    }
}

/// First few track titles of a playlist — cheap preview for search hits.
#[tauri::command]
pub async fn yt_playlist_preview(
    cfg: State<'_, YtCfg>,
    url: String,
    count: Option<u32>,
) -> Result<Vec<String>, String> {
    check_yt_url(url.trim())?;
    let n = count.unwrap_or(3).clamp(1, 6);
    if prefer_native_windows(&cfg) {
        if let Ok(v) = crate::ytnative::playlist_preview(&url, n).await {
            return Ok(v);
        }
        if crate::ytnative::forced() {
            return crate::ytnative::playlist_preview(&url, n).await;
        }
    }
    let attempt = (|| -> Result<Vec<String>, String> {
        let range = format!("1:{n}");
        let out = run_ytdlp(
            &cfg,
            &["--flat-playlist", "-j", "--no-warnings", "-I", &range, "--", url.trim()],
        )?;
        Ok(out
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter_map(|v| v["title"].as_str().map(str::to_string))
            .collect())
    })();
    match attempt {
        Ok(v) => Ok(v),
        Err(e) => crate::ytnative::playlist_preview(&url, n).await.map_err(|ne| format!("{e} | {ne}")),
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct PlaylistHit {
    pub url: String,
    pub title: String,
    pub author: String,
    #[serde(default)]
    pub thumbnail: String,
    #[serde(default)]
    pub count: u64,
}

fn url_encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Metadata used by the lyrics module to discover public caption tracks.
pub(crate) fn caption_metadata(cfg: &YtCfg, id: &str) -> Result<Value, String> {
    check_yt_id(id)?;
    let page = format!("https://www.youtube.com/watch?v={id}");
    let raw = run_ytdlp(cfg, &["--dump-single-json", "--skip-download", "--no-warnings", "--", &page])?;
    serde_json::from_str(&raw).map_err(|error| format!("caption metadata: {error}"))
}

/// Search YouTube for PLAYLISTS by name/author (the results page with the
/// playlist filter applied, flat-extracted).
#[tauri::command]
pub async fn yt_search_playlists(
    cfg: State<'_, YtCfg>,
    query: String,
    limit: Option<u32>,
    offset: Option<u32>,
) -> Result<Vec<PlaylistHit>, String> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let n = limit.unwrap_or(15).clamp(1, 100);
    let off = offset.unwrap_or(0).min(900);
    if prefer_native_windows(&cfg) {
        if let Ok(v) = crate::ytnative::search_playlists(q, n, off).await {
            return Ok(v);
        }
        if crate::ytnative::forced() {
            return crate::ytnative::search_playlists(q, n, off).await;
        }
    }
    let attempt = (|| -> Result<Vec<PlaylistHit>, String> {
        let page = format!(
            "https://www.youtube.com/results?search_query={}&sp=EgIQAw%3D%3D",
            url_encode(q)
        );
        let range = format!("{}:{}", off + 1, off + n);
        let out = run_ytdlp(
            &cfg,
            &["--flat-playlist", "-j", "--no-warnings", "-I", &range, "--", &page],
        )?;
        Ok(out
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter_map(|v| {
                let url = v["url"].as_str()?.to_string();
                if !url.contains("list=") {
                    return None;
                }
                Some(PlaylistHit {
                    title: v["title"].as_str().unwrap_or("Untitled playlist").to_string(),
                    author: v["uploader"]
                        .as_str()
                        .or_else(|| v["channel"].as_str())
                        .unwrap_or("")
                        .to_string(),
                    thumbnail: best_thumb(&v),
                    // NEVER fall back to n_entries: on a flat-extracted page it
                    // is the size of the slice WE requested (every search hit
                    // claimed "12 tracks"), not the playlist's real length.
                    count: v["playlist_count"].as_u64().unwrap_or(0),
                    url,
                })
            })
            .collect())
    })();
    match attempt {
        Ok(v) => Ok(v),
        Err(e) => crate::ytnative::search_playlists(q, n, off).await.map_err(|ne| format!("{e} | {ne}")),
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Channel {
    pub title: String,
    pub url: String,
    pub thumbnail: String,
}

fn best_thumb(v: &Value) -> String {
    let mut t = v["thumbnails"]
        .as_array()
        .and_then(|a| a.last())
        .and_then(|t| t["url"].as_str())
        .unwrap_or("")
        .to_string();
    if let Some(rest) = t.strip_prefix("//") {
        t = format!("https:{rest}");
    }
    t
}

fn is_channel_url(u: &str) -> bool {
    u.contains("/channel/") || u.contains("/@") || u.contains("/user/") || u.contains("/c/")
}

/// Top channel/artist matching `query` (results page with the channel filter).
/// Shown as the header card of a YouTube search.
#[tauri::command]
pub async fn yt_channel(cfg: State<'_, YtCfg>, query: String) -> Result<Option<Channel>, String> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(None);
    }
    if prefer_native_windows(&cfg) {
        if let Ok(v) = crate::ytnative::channel_search(q).await {
            return Ok(v);
        }
        if crate::ytnative::forced() {
            return crate::ytnative::channel_search(q).await;
        }
    }
    let attempt = (|| -> Result<Option<Channel>, String> {
        let page = format!(
            "https://www.youtube.com/results?search_query={}&sp=EgIQAg%3D%3D",
            url_encode(q)
        );
        let out = run_ytdlp(
            &cfg,
            &["--flat-playlist", "-j", "--no-warnings", "-I", "1:3", "--", &page],
        )?;
        Ok(out
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .find_map(|v| {
                let url = v["url"].as_str()?.to_string();
                if !is_channel_url(&url) {
                    return None;
                }
                Some(Channel {
                    title: v["channel"]
                        .as_str()
                        .or_else(|| v["title"].as_str())
                        .or_else(|| v["uploader"].as_str())
                        .unwrap_or("Channel")
                        .to_string(),
                    url,
                    thumbnail: best_thumb(&v),
                })
            }))
    })();
    match attempt {
        Ok(v) => Ok(v),
        Err(e) => crate::ytnative::channel_search(q).await.map_err(|ne| format!("{e} | {ne}")),
    }
}

/// A channel's uploaded videos (its "Videos" tab), paginated.
#[tauri::command]
pub async fn yt_channel_videos(
    cfg: State<'_, YtCfg>,
    url: String,
    limit: Option<u32>,
    offset: Option<u32>,
) -> Result<Vec<OnlineTrack>, String> {
    check_yt_url(url.trim())?;
    let n = limit.unwrap_or(20).clamp(1, 100);
    let off = offset.unwrap_or(0).min(5000);
    if prefer_native_windows(&cfg) {
        if let Ok(v) = crate::ytnative::channel_videos(&url, n, off).await {
            return Ok(v);
        }
        if crate::ytnative::forced() {
            return crate::ytnative::channel_videos(&url, n, off).await;
        }
    }
    let attempt = (|| -> Result<Vec<OnlineTrack>, String> {
        let target = format!("{}/videos", url.trim().trim_end_matches('/'));
        let range = format!("{}:{}", off + 1, off + n);
        let out = run_ytdlp(
            &cfg,
            &["--flat-playlist", "-j", "--no-warnings", "-I", &range, "--", &target],
        )?;
        Ok(out
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter_map(|v| track_from_json(&v))
            .collect())
    })();
    match attempt {
        Ok(v) => Ok(v),
        Err(e) => crate::ytnative::channel_videos(&url, n, off).await.map_err(|ne| format!("{e} | {ne}")),
    }
}

/// A channel's public playlists (its "Playlists" tab), paginated.
#[tauri::command]
pub async fn yt_channel_playlists(
    cfg: State<'_, YtCfg>,
    url: String,
    limit: Option<u32>,
    offset: Option<u32>,
) -> Result<Vec<PlaylistHit>, String> {
    check_yt_url(url.trim())?;
    let n = limit.unwrap_or(15).clamp(1, 100);
    let off = offset.unwrap_or(0).min(2000);
    if prefer_native_windows(&cfg) {
        if let Ok(v) = crate::ytnative::channel_playlists(&url, n, off).await {
            return Ok(v);
        }
        if crate::ytnative::forced() {
            return crate::ytnative::channel_playlists(&url, n, off).await;
        }
    }
    let attempt = (|| -> Result<Vec<PlaylistHit>, String> {
        let target = format!("{}/playlists", url.trim().trim_end_matches('/'));
        let range = format!("{}:{}", off + 1, off + n);
        let out = run_ytdlp(
            &cfg,
            &["--flat-playlist", "-j", "--no-warnings", "-I", &range, "--", &target],
        )?;
        Ok(out
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter_map(|v| {
                let url = v["url"].as_str()?.to_string();
                if !url.contains("list=") {
                    return None;
                }
                Some(PlaylistHit {
                    title: v["title"].as_str().unwrap_or("Untitled playlist").to_string(),
                    author: v["uploader"]
                        .as_str()
                        .or_else(|| v["channel"].as_str())
                        .unwrap_or("")
                        .to_string(),
                    thumbnail: best_thumb(&v),
                    // NEVER fall back to n_entries: on a flat-extracted page it
                    // is the size of the slice WE requested (every search hit
                    // claimed "12 tracks"), not the playlist's real length.
                    count: v["playlist_count"].as_u64().unwrap_or(0),
                    url,
                })
            })
            .collect())
    })();
    match attempt {
        Ok(v) => Ok(v),
        Err(e) => crate::ytnative::channel_playlists(&url, n, off).await.map_err(|ne| format!("{e} | {ne}")),
    }
}

/// Every uploaded video of a channel (capped) — feeds the "Download all" action.
#[tauri::command]
pub async fn yt_channel_all(cfg: State<'_, YtCfg>, url: String) -> Result<Vec<OnlineTrack>, String> {
    check_yt_url(url.trim())?;
    if prefer_native_windows(&cfg) {
        if let Ok(v) = crate::ytnative::channel_all(&url).await {
            return Ok(v);
        }
        if crate::ytnative::forced() {
            return crate::ytnative::channel_all(&url).await;
        }
    }
    let attempt = (|| -> Result<Vec<OnlineTrack>, String> {
        let target = format!("{}/videos", url.trim().trim_end_matches('/'));
        let out = run_ytdlp(
            &cfg,
            &["--flat-playlist", "-j", "--no-warnings", "-I", "1:1000", "--", &target],
        )?;
        Ok(out
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter_map(|v| track_from_json(&v))
            .collect())
    })();
    match attempt {
        Ok(v) => Ok(v),
        Err(e) => crate::ytnative::channel_all(&url).await.map_err(|ne| format!("{e} | {ne}")),
    }
}

/// First `count` tracks of a playlist as full items (detail window preview).
#[tauri::command]
pub async fn yt_playlist_head(
    cfg: State<'_, YtCfg>,
    url: String,
    count: Option<u32>,
) -> Result<PlaylistImport, String> {
    let url = url.trim().to_string();
    if url.is_empty() {
        return Err("empty URL".into());
    }
    check_yt_url(&url)?;
    let n = count.unwrap_or(25).clamp(1, 200);
    if prefer_native_windows(&cfg) {
        if let Ok(v) = crate::ytnative::playlist_head(&url, n).await {
            return Ok(v);
        }
        if crate::ytnative::forced() {
            return crate::ytnative::playlist_head(&url, n).await;
        }
    }
    let attempt = (|| -> Result<PlaylistImport, String> {
        let range = format!("1:{n}");
        let out = run_ytdlp(&cfg, &["--flat-playlist", "-j", "--no-warnings", "-I", &range, "--", &url])?;
        let entries: Vec<Value> = out.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).collect();
        let title = entries.iter().find_map(|v| v["playlist_title"].as_str()).unwrap_or("Playlist").to_string();
        Ok(PlaylistImport { title, tracks: entries.iter().filter_map(track_from_json).collect() })
    })();
    match attempt {
        Ok(v) => Ok(v),
        Err(e) => crate::ytnative::playlist_head(&url, n).await.map_err(|ne| format!("{e} | {ne}")),
    }
}

#[tauri::command]
pub async fn yt_playlist(cfg: State<'_, YtCfg>, url: String) -> Result<PlaylistImport, String> {
    let url = url.trim().to_string();
    if url.is_empty() {
        return Err("empty URL".into());
    }
    check_yt_url(&url)?;
    if prefer_native_windows(&cfg) {
        if let Ok(v) = crate::ytnative::playlist(&url).await {
            return Ok(v);
        }
        if crate::ytnative::forced() {
            return crate::ytnative::playlist(&url).await;
        }
    }
    let attempt = (|| -> Result<PlaylistImport, String> {
        let entries = flat_extract(&cfg, &url)?;
        let title = entries
            .iter()
            .find_map(|v| v["playlist_title"].as_str())
            .unwrap_or("Imported playlist")
            .to_string();
        Ok(PlaylistImport {
            title,
            tracks: entries.iter().filter_map(track_from_json).collect(),
        })
    })();
    match attempt {
        Ok(v) => Ok(v),
        Err(e) => crate::ytnative::playlist(&url).await.map_err(|ne| format!("{e} | {ne}")),
    }
}

const LOCAL_EXTS: &[&str] = &["mp3", "m4a", "opus", "ogg", "flac", "wav"];

/// Find an already-downloaded audio file for a video id anywhere under `dir`
/// (recursive): filename contains "[<id>]", audio extension, and a plausible
/// size — empty/partial leftovers from killed downloads don't count.
fn find_existing(dir: &str, id: &str) -> Option<String> {
    let tag = format!("[{id}]");
    for entry in walkdir::WalkDir::new(dir)
        .max_depth(4)
        .into_iter()
        .filter_map(Result::ok)
    {
        if !entry.file_type().is_file() {
            continue;
        }
        if !entry.file_name().to_string_lossy().contains(&tag) {
            continue;
        }
        let ext = entry
            .path()
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();
        if !LOCAL_EXTS.contains(&ext.as_str()) {
            continue;
        }
        if entry.metadata().map(|m| m.len()).unwrap_or(0) < 16 * 1024 {
            continue;
        }
        return Some(entry.path().to_string_lossy().into_owned());
    }
    None
}

type ExistingIndexMap = HashMap<String, (Instant, HashMap<String, String>)>;

fn existing_index_cache() -> &'static Mutex<ExistingIndexMap> {
    static CACHE: OnceLock<Mutex<ExistingIndexMap>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn extract_bracket_yt_id(fname: &str) -> Option<String> {
    let stem = fname.rsplit_once('.').map(|(s, _)| s).unwrap_or(fname);
    if stem.ends_with(']') && stem.len() >= 13 {
        let cand = &stem[stem.len() - 12..stem.len() - 1];
        if stem.as_bytes()[stem.len() - 13] == b'['
            && cand.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Some(cand.to_string());
        }
    }
    None
}

fn remember_existing_file(dir: &str, id: &str, path: &str) {
    let key = dir.to_ascii_lowercase();
    let mut cache = existing_index_cache().lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, map)) = cache.get_mut(&key) {
        map.insert(id.to_string(), path.to_string());
    }
}

async fn find_existing_cached_async(dir: &str, id: &str) -> Option<String> {
    let key = dir.to_ascii_lowercase();
    {
        let cache = existing_index_cache().lock().unwrap_or_else(|e| e.into_inner());
        if let Some((at, map)) = cache.get(&key) {
            if at.elapsed() < Duration::from_secs(15) {
                if let Some(p) = map.get(id) {
                    if std::path::Path::new(p).is_file() {
                        return Some(p.clone());
                    }
                }
                return None;
            }
        }
    }
    let dir_s = dir.to_string();
    let id_s = id.to_string();
    tauri::async_runtime::spawn_blocking(move || {
        let mut map = HashMap::new();
        for entry in walkdir::WalkDir::new(&dir_s)
            .max_depth(4)
            .into_iter()
            .filter_map(Result::ok)
        {
            if !entry.file_type().is_file() { continue; }
            let ext = entry.path().extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
            if !LOCAL_EXTS.contains(&ext.as_str()) { continue; }
            let fname = entry.file_name().to_string_lossy();
            let Some(eid) = extract_bracket_yt_id(&fname) else { continue };
            if entry.metadata().map(|m| m.len()).unwrap_or(0) < 16 * 1024 { continue; }
            map.entry(eid).or_insert_with(|| entry.path().to_string_lossy().into_owned());
        }
        let found = map.get(&id_s).cloned();
        let mut cache = existing_index_cache().lock().unwrap_or_else(|e| e.into_inner());
        if cache.len() >= 16 {
            cache.retain(|_, (at, _)| at.elapsed() < Duration::from_secs(15));
        }
        cache.insert(key, (Instant::now(), map));
        found
    })
    .await
    .ok()
    .flatten()
}

/// Refusals that even `yt-dlp` running in the user's real country (without cookies)
/// cannot overcome — unlike geo-blocks where `gl=US` on `ANDROID_VR` may differ.
fn is_definitive_non_geo_refusal(e: &str) -> bool {
    let m = e.to_ascii_lowercase();
    [
        "private video",
        "this video is private",
        "has been removed",
        "account associated with this video has been terminated",
        "members-only",
        "members only",
        "join this channel",
        "music premium",
        "copyright claim",
        "copyright grounds",
        "this live event will begin",
        "premieres in",
    ]
    .iter()
    .any(|s| m.contains(s))
}

fn download_dir_candidates(dir: &str) -> Result<(String, String, Option<String>), String> {
    let dir = dir.trim();
    // Android: $HOME is the app-private sandbox — downloads must land on the
    // shared storage so they show up in the user's Music library (and survive
    // an uninstall). Desktop keeps ~/Music/MusicPlayer.
    #[cfg(target_os = "android")]
    let default = "/storage/emulated/0/Music/MusicPlayer".to_string();
    // HOME is a Linux/macOS thing; Windows GUI apps get USERPROFILE. Failing
    // here killed EVERY download on Windows ("environment variable not found")
    // even when the user had picked an explicit download folder.
    #[cfg(not(target_os = "android"))]
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .map_err(|_| "no home directory".to_string())?;
    #[cfg(not(target_os = "android"))]
    let default = format!("{home}/Music/MusicPlayer");
    #[cfg(target_os = "android")]
    let home = std::env::var("HOME").unwrap_or_else(|_| "/storage/emulated/0".into());
    let resolved = if dir.is_empty() {
        default.clone()
    } else if let Some(rest) = dir.strip_prefix("~/") {
        format!("{home}/{rest}")
    } else {
        dir.to_string()
    };
    #[cfg(target_os = "android")]
    let appdir = Some("/storage/emulated/0/Android/data/com.oniolivvs.musicplayer/files/Music".to_string());
    #[cfg(not(target_os = "android"))]
    let appdir = None;
    Ok((resolved, default, appdir))
}

fn resolve_download_dir(dir: &str) -> Result<String, String> {
    let (resolved, default, appdir) = download_dir_candidates(dir)?;
    for (index, candidate) in download_root_candidates(&resolved, &default, appdir).into_iter().enumerate() {
        // A dir is only usable if we can actually WRITE there — on Android the
        // shared Music folder needs All-Files-Access, which the user may not
        // have granted yet, and create_dir_all can even succeed while writes fail.
        if writable(&candidate) {
            if index > 0 {
                dbg_log(&format!("download dir '{resolved}' not writable; using '{candidate}'"));
            }
            return Ok(register_download_root(&candidate));
        }
    }
    Err(format!("cannot write to a download folder (grant All-Files-Access, or pick a writable folder). Tried: {resolved}"))
}

fn download_root_candidates(resolved: &str, default: &str, appdir: Option<String>) -> Vec<String> {
    let mut candidates = vec![resolved.to_string()];
    if resolved != default {
        candidates.push(default.to_string());
    }
    if let Some(appdir) = appdir {
        candidates.push(appdir);
    }
    candidates
}

fn register_download_root(dir: &str) -> String {
    let canonical = crate::library::canon(dir);
    crate::library::register_root(&canonical);
    canonical
}

/// Resolve and provision the writable download root used by `yt_download`,
/// including platform defaults and fallback locations. Startup calls this so a
/// fresh empty setting registers the same root that a future download will use.
#[tauri::command]
pub async fn yt_download_root(dir: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || resolve_download_dir(&dir))
        .await
        .map_err(|e| e.to_string())?
}

// Unlike writable(), this is used by cleanup scans and must never provision a
// missing default folder. It still proves writability with a short probe, so
// cleanup registers the same kind of usable destination as actual downloads.
fn existing_writable_dir(dir: &str) -> Option<String> {
    let metadata = std::fs::metadata(dir).ok()?;
    if !metadata.is_dir() {
        return None;
    }
    let canonical = crate::library::canon(dir);
    if canonical.is_empty() {
        return None;
    }
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos();
    let probe = std::path::Path::new(&canonical)
        .join(format!(".mp_cleanup_write_test-{}-{nonce}", std::process::id()));
    let opened = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
        .ok()?;
    drop(opened);
    std::fs::remove_file(probe).ok()?;
    Some(canonical)
}

fn first_existing_writable_dir(candidates: impl IntoIterator<Item = Option<String>>) -> Option<String> {
    candidates
        .into_iter()
        .find_map(|candidate| candidate.and_then(|path| existing_writable_dir(&path)))
}

fn cleanup_download_root_candidates(
    setting: &str,
    resolved: &str,
    default: &str,
    appdir: Option<String>,
) -> Vec<String> {
    // A custom setting names the only destination future downloads will use.
    // If it does not exist yet, cleanup scans no download folder instead of
    // silently deleting from an older default/fallback destination.
    if !setting.trim().is_empty() {
        return vec![resolved.to_string()];
    }
    download_root_candidates(resolved, default, appdir)
}

fn resolve_existing_download_dir(dir: &str) -> Result<Option<String>, String> {
    let (resolved, default, appdir) = download_dir_candidates(dir)?;
    Ok(first_existing_writable_dir(
        cleanup_download_root_candidates(dir, &resolved, &default, appdir)
            .into_iter()
            .map(Some),
    ))
}

/// Return the already-existing writable download root that cleanup may scan.
/// It intentionally does not create missing folders, but does register the
/// selected fallback so capability-relative deletion permits its real files.
#[tauri::command]
pub async fn yt_cleanup_download_root(dir: String) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        Ok(resolve_existing_download_dir(&dir)?.map(|root| register_download_root(&root)))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// True if we can create `dir` and write a file into it.
fn writable(dir: &str) -> bool {
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = format!("{dir}/.mp_write_test");
    match std::fs::write(&probe, b"") {
        Ok(_) => { let _ = std::fs::remove_file(&probe); true }
        Err(_) => false,
    }
}

/// Download a video's audio as mp3 into `dir` (empty = ~/Music/MusicPlayer),
/// mirroring the desktop script's download step: `-x --audio-format mp3` with
/// the `%(title)s [%(id)s]` naming so files are matchable by video id.
/// Cancelable via `yt_cancel`; emits "dl" events {id, pct} while downloading.
/// Returns the final file path. Skips the download if the file already exists.
#[tauri::command]
pub async fn yt_download(
    app: AppHandle,
    cfg: State<'_, YtCfg>,
    dls: State<'_, DlState>,
    id: String,
    dir: String,
    quality: Option<String>,
) -> Result<String, String> {
    check_yt_id(&id)?;
    let dir_in = dir.clone();
    let dir = tauri::async_runtime::spawn_blocking(move || resolve_download_dir(&dir_in))
        .await
        .map_err(|e| e.to_string())??;
    // Clearing the cancel flag belongs HERE, once per user-initiated download —
    // not inside download_attempt. Per-attempt, a cancel that landed between two
    // player-client retries was wiped by the next attempt on entry, and the
    // track the user had explicitly cancelled still landed on disk.
    dls.canceled.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
    // "" / "best" = no cap; otherwise an audio bitrate cap in kbps ("128".."320").
    let quality = quality.unwrap_or_default();
    let q = if quality.is_empty() { "best".to_string() } else { quality };

    // Already downloaded? Indexed per-directory scan (cached 15 s) off the async executor
    // so batch-downloading a playlist never WalkDirs thousands of files per track.
    if let Some(existing) = find_existing_cached_async(&dir, &id).await {
        return Ok(existing);
    }

    // Cancel-aware cooldown sleep helper (wakes every 250ms so Cancel stays instant).
    async fn wait_cooldown_cancellable(app: &AppHandle, dls: &DlState, id: &str, dur: Duration) -> bool {
        let capped = dur.min(Duration::from_secs(35));
        let deadline = Instant::now() + capped;
        let mut last_sec = u64::MAX;
        loop {
            if dls.canceled.lock().unwrap_or_else(|e| e.into_inner()).contains(id) {
                return false;
            }
            let now = Instant::now();
            if now >= deadline {
                return true;
            }
            let rem_s = (deadline - now).as_secs().max(1);
            if rem_s != last_sec {
                last_sec = rem_s;
                let _ = app.emit(
                    "dl",
                    serde_json::json!({
                        "id": id,
                        "pct": 0,
                        "note": format!("Anti-429 · retrying in {rem_s}s…"),
                    }),
                );
            }
            crate::yt_governor::sleep_async(Duration::from_millis(250)).await;
        }
    }

    let prefer_native = prefer_native_windows(&cfg);
    let has_cookies = !cfg.cookies.lock().unwrap_or_else(|e| e.into_inner()).is_empty();
    let mut last_err = String::from("download failed");

    // Up to 3 transparent anti-429 recovery rounds: instead of failing red on the
    // first temporary YouTube rate-limit or bot-check, politely wait out the
    // governor cooldown, rotate anonymous visitorData, and retry automatically.
    for round in 0..3u8 {
        if dls.canceled.lock().unwrap_or_else(|e| e.into_inner()).contains(&id) {
            return Err("canceled".into());
        }
        if round > 0 {
            let cd = crate::yt_governor::remaining_cooldown(crate::yt_governor::Lane::Player)
                .max(Duration::from_millis(2_500 + crate::yt_governor::jitter_ms(1_500)));
            if !wait_cooldown_cancellable(&app, &dls, &id, cd).await {
                return Err("canceled".into());
            }
            let _ = app.emit("dl", serde_json::json!({ "id": &id, "pct": 0, "note": "" }));
            crate::ytnative::invalidate_visitor_data();
            crate::ytnative::invalidate_player_cache(&id);
        }

        let mut native_err: Option<String> = None;
        if prefer_native {
            match crate::ytnative::download(app.clone(), &dls, &id, &dir, &q).await {
                Ok(saved) => {
                    remember_existing_file(&dir, &id, &saved);
                    return Ok(saved);
                }
                Err(e) if e == "canceled" => return Err(e),
                Err(e) if crate::ytnative::forced() => {
                    if crate::yt_governor::is_rate_limit_error(&e) && round < 2 {
                        last_err = e;
                        continue;
                    }
                    dbg_log(&format!("download {id}: {e}"));
                    return Err(e);
                }
                Err(e) if crate::yt_governor::is_rate_limit_error(&e) => {
                    // Do not pile a multi-client yt-dlp storm onto an active 429;
                    // sleep cleanly through the governor cooldown and retry.
                    last_err = e;
                    if round < 2 {
                        continue;
                    }
                    dbg_log(&format!("download {id}: {last_err}"));
                    return Err(last_err);
                }
                Err(e) if is_definitive_non_geo_refusal(&e) => {
                    dbg_log(&format!("download {id}: {e}"));
                    return Err(e);
                }
                Err(e) => {
                    native_err = Some(e);
                }
            }
        }

        // `yt-dlp` path (primary when user configured browser cookies / custom args,
        // or fallback after a non-rate-limit native failure): runs inside `spawn_blocking`.
        let app_b = app.clone();
        let cfg_b = cfg.inner().clone();
        let dls_b = dls.inner().clone();
        let id_b = id.clone();
        let dir_b = dir.clone();
        let q_b = q.clone();
        let started_dlp = Instant::now();
        let attempt = tauri::async_runtime::spawn_blocking(move || -> Result<String, String> {
            let bin = ensure_bin_existing(&cfg_b)?;
            match detect_tool_state("ffmpeg", Some(&bin)) {
                ToolState::Ready(_, _) => {}
                ToolState::Blocked(_, detail) => return Err(detail),
                ToolState::Missing => return Err("ffmpeg not installed — using built-in Rust downloader".into()),
            }
            let cookies = cfg_b.cookies.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let extra_args = cfg_b.extra_args.lock().unwrap_or_else(|e| e.into_inner()).clone();
            if cookies.is_empty() {
                download_clients(&app_b, &dls_b, &bin, &id_b, &dir_b, None, &q_b, &extra_args)
            } else {
                // Keep authenticated downloads strictly on cookie-compatible clients;
                // never hammer 4 extra anonymous yt-dlp spawns on failure (that caused IP bot-flags).
                download_clients(&app_b, &dls_b, &bin, &id_b, &dir_b, Some(&cookies), &q_b, &extra_args)
            }
        })
        .await
        .map_err(|e| format!("download worker failed: {e}"))?;

        match attempt {
            Ok(saved) => {
                let bytes = std::fs::metadata(&saved).map(|m| m.len()).unwrap_or(0);
                crate::yt_governor::record_download_finished(bytes, started_dlp.elapsed());
                remember_existing_file(&dir, &id, &saved);
                return Ok(saved);
            }
            Err(e) if e == "canceled" => return Err(e),
            Err(e) if crate::yt_governor::is_rate_limit_error(&e) => {
                last_err = e;
                if round < 2 {
                    continue;
                }
                break;
            }
            Err(e) if !prefer_native && !is_definitive_non_geo_refusal(&e) => {
                // Explicit yt-dlp path failed for a non-rate-limit reason (e.g. missing ffmpeg,
                // blocked binary, or locked cookie DB): try native VISIONOS/VR engine once.
                match crate::ytnative::download(app.clone(), &dls, &id, &dir, &q).await {
                    Ok(saved) => {
                        remember_existing_file(&dir, &id, &saved);
                        return Ok(saved);
                    }
                    Err(ne) if ne == "canceled" => return Err(ne),
                    Err(ne) => {
                        // When browser cookies are linked, preserve the real yt-dlp reason
                        // first if anonymous ytnative merely hit a bot-check.
                        last_err = if has_cookies && crate::yt_governor::is_bot_check_error(&ne) {
                            e
                        } else {
                            format!("{e} | {ne}")
                        };
                        if crate::yt_governor::is_rate_limit_error(&last_err) && round < 2 {
                            continue;
                        }
                        break;
                    }
                }
            }
            Err(e) => {
                last_err = match native_err {
                    Some(ne) => format!("{ne} | {e}"),
                    None => e,
                };
                break;
            }
        }
    }

    if last_err != "canceled" {
        dbg_log(&format!("download {id}: {last_err}"));
    }
    Err(last_err)
}

/// Format availability is a per-client roulette (see resolve): when a client
/// yields "Requested format is not available", the next one often works.
/// Definitive refusals (Premium/private/deleted…) stop the cycle immediately.
///
/// Cookie-aware: when browser cookies are configured, NEVER waste requests on
/// `android` or `ios` (yt-dlp skips them with cookies), and enable `--js-runtimes`
/// (+ `--remote-components ejs:github` on fallback) so YouTube's n-challenge succeeds
/// on attempt #1 with minimal API calls.
fn download_clients(
    app: &AppHandle,
    dls: &DlState,
    bin: &str,
    id: &str,
    dir: &str,
    cookies: Option<&str>,
    quality: &str,
    extra_args: &[String],
) -> Result<String, String> {
    const COOKIE_PLAN: [(Option<&str>, bool); 3] = [
        (None, false),
        (Some("youtube:player_client=web,tv"), true),
        (Some("youtube:player_client=web_safari,mweb"), true),
    ];
    const ANON_PLAN: [(Option<&str>, bool); 3] = [
        (None, false),
        (Some("youtube:player_client=web,tv"), true),
        (Some("youtube:player_client=ios,tv_simply"), false),
    ];
    let plan: &[(Option<&str>, bool)] = if cookies.is_some() { &COOKIE_PLAN } else { &ANON_PLAN };
    let mut last = String::from("no download attempt ran");
    for &(client, remote_ejs) in plan {
        // Re-checked every iteration: a cancel that arrives while attempt N is
        // dying must stop attempt N+1 from ever starting.
        if dls.canceled.lock().unwrap_or_else(|e| e.into_inner()).contains(id) {
            return Err("canceled".into());
        }
        crate::yt_governor::wait_blocking(crate::yt_governor::Lane::Player);
        match download_attempt(app, dls, bin, id, dir, cookies, client, remote_ejs, quality, extra_args) {
            Ok(p) => {
                crate::yt_governor::record_success(crate::yt_governor::Lane::Player);
                return Ok(p);
            }
            Err(e) if e == "canceled" => return Err(e),
            Err(e) => {
                if crate::yt_governor::is_rate_limit_error(&e) {
                    crate::yt_governor::record_rate_limit(crate::yt_governor::Lane::Player, None, &e);
                    return Err(e);
                }
                let definitive = is_definitive_refusal(&e);
                last = e;
                if definitive {
                    break; // private/deleted/geo/age/premium — no client changes it
                }
            }
        }
    }
    Err(last)
}

/// Errors that no amount of client-switching will fix — stop trying immediately.
/// Everything else (403 Forbidden, "DRM protected", "format is not available",
/// transient network) is worth retrying with the next player client.
fn is_definitive_refusal(e: &str) -> bool {
    let m = e.to_lowercase();
    [
        "private video",
        "video unavailable",
        "has been removed",
        "account associated with this video has been terminated",
        "members-only",
        "join this channel",
        "sign in to confirm your age",
        "age-restricted",
        "not available in your country",
        "blocked it on copyright",
        "who has blocked it in your country",
        "premium",
        "this live event will begin",
        "premieres in",
    ]
    .iter()
    .any(|s| m.contains(s))
}

#[allow(clippy::too_many_arguments)]
fn download_attempt(
    app: &AppHandle,
    dls: &DlState,
    bin: &str,
    id: &str,
    dir: &str,
    cookies: Option<&str>,
    client: Option<&str>,
    remote_ejs: bool,
    quality: &str,
    extra_args: &[String],
) -> Result<String, String> {
    let mut cmd = sys_cmd(bin);
    cmd.args(YTDLP_UTF8);
    apply_js_runtime_args(bin, &mut cmd, remote_ejs);
    cmd.arg("--no-playlist");
    if let Some(c) = client {
        cmd.arg("--extractor-args").arg(c);
    }
    // Point yt-dlp explicitly at our bundled `<exe_dir>\bin` (or resolved ffmpeg dir)
    // so MP3 conversion never depends on system PATH or extra downloads.
    let mut ff_dir: Option<std::path::PathBuf> = bundled_bin_dirs()
        .into_iter()
        .find(|d| d.join("ffmpeg.exe").exists() || d.join("ffmpeg").exists());
    if ff_dir.is_none() {
        if let Some(parent) = std::path::Path::new(bin).parent() {
            if parent.join("ffmpeg").exists() || parent.join("ffmpeg.exe").exists() {
                ff_dir = Some(parent.to_path_buf());
            }
        }
    }
    if let Some(dir) = ff_dir {
        cmd.arg("--ffmpeg-location").arg(dir);
    }
    if let Some(c) = cookies {
        cmd.arg("--cookies-from-browser").arg(c);
    }
    cmd.args(extra_args);
    let out_tpl = format!("{dir}/%(title)s [%(id)s].%(ext)s");
    let page = format!("https://www.youtube.com/watch?v={id}");
    // Cap the mp3 bitrate when the user picked a quality; "best" leaves it to
    // the source (yt-dlp's --audio-quality accepts a kbps value).
    if quality != "best" && !quality.is_empty() {
        // Clamped: `quality` comes from the frontend as a free string, and an
        // unparseable one only produced an opaque yt-dlp error.
        let kbps = quality.parse::<u32>().unwrap_or(192).clamp(64, 320);
        cmd.arg("--audio-quality").arg(format!("{kbps}K"));
    }
    let frag_cap = crate::yt_governor::chunks_per_download(4_000_000)
        .clamp(1, if cookies.is_some() { 2 } else { 3 });
    let frag_str = frag_cap.to_string();
    cmd.args([
        "-x",
        "--audio-format",
        "mp3",
        // Adaptive fragment parallelism + polite per-request spacing avoids
        // authenticated session bursts while keeping single-track downloads fast.
        "--concurrent-fragments",
        &frag_str,
        "--sleep-requests",
        "0.6",
        "--http-chunk-size",
        "2M",
        "--socket-timeout",
        "15",
        "--retries",
        "3",
        "--fragment-retries",
        "4",
        "--retry-sleep",
        "http:2",
        // Keep the artwork + title/artist inside the mp3 itself.
        "--embed-thumbnail",
        "--embed-metadata",
        "-o",
        &out_tpl,
        "--no-playlist",
        "--no-warnings",
        "--no-simulate",
        "--newline",
        // --print implies --quiet, which silently swallowed ALL progress
        // output; --progress forces it back on. And in the template,
        // "download:" is yt-dlp's TYPE prefix (consumed, never printed) —
        // the parser below needs a LITERAL marker, hence dlp|.
        "--progress",
        "--progress-template",
        "download:dlp|%(progress._percent_str)s",
        "--print",
        "after_move:filepath",
        &page,
    ]);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

    let child = Arc::new(Mutex::new(
        cmd.spawn().map_err(|e| format!("cannot run yt-dlp: {e}"))?,
    ));
    // NB: the cancel flag is cleared by yt_download before the client loop, not
    // here — see the comment there.
    dls.procs.lock().unwrap_or_else(|e| e.into_inner()).insert(id.to_string(), child.clone());

    // Drain stderr on a side thread (so neither pipe can deadlock) — it holds
    // the actual failure reason when yt-dlp exits non-zero.
    let stderr = child.lock().unwrap_or_else(|e| e.into_inner()).stderr.take();
    let err_reader = stderr.map(|mut s| {
        std::thread::spawn(move || {
            use std::io::Read;
            let mut buf = Vec::new();
            let _ = s.read_to_end(&mut buf);
            String::from_utf8_lossy(&buf).into_owned()
        })
    });

    let stdout = child.lock().unwrap_or_else(|e| e.into_inner()).stdout.take().ok_or("no stdout")?;
    let mut filepath: Option<String> = None;
    let mut last_pct = -1i32;
    // Raw lines: `lines()` ends at the first one that is not UTF-8, which closed the
    // pipe on yt-dlp and lost the path it had just printed.
    for line in std::io::BufReader::new(stdout).split(b'\n').map_while(Result::ok) {
        let line = String::from_utf8_lossy(&line);
        let l = line.trim();
        if let Some(p) = l.strip_prefix("dlp|") {
            let pct = p.trim().trim_end_matches('%').parse::<f32>().unwrap_or(0.0) as i32;
            if pct != last_pct {
                last_pct = pct;
                let _ = app.emit("dl", serde_json::json!({ "id": id, "pct": pct }));
            }
        } else if !l.is_empty() {
            filepath = Some(l.to_string());
        }
    }
    let status = child.lock().unwrap_or_else(|e| e.into_inner()).wait().map_err(|e| e.to_string());
    dls.procs.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
    let was_canceled = dls.canceled.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
    let err_text = err_reader
        .and_then(|t| t.join().ok())
        .unwrap_or_default();

    let status = status?;
    if !status.success() {
        if was_canceled {
            return Err("canceled".into());
        }
        let msg = err_text
            .lines()
            .rev()
            .find(|l| l.contains("ERROR"))
            .or_else(|| err_text.lines().rev().find(|l| !l.trim().is_empty()))
            .unwrap_or("yt-dlp failed")
            .to_string();
        return Err(msg);
    }
    // The file on disk is the proof: a path that does not resolve (or was not
    // reported) must not turn a finished download into a failure and a re-download.
    filepath
        .filter(|path| std::path::Path::new(path).is_file())
        .or_else(|| find_existing(dir, id))
        .ok_or_else(|| "yt-dlp did not report the output file".into())
}

/// Kill a running download started by `yt_download`.
#[tauri::command]
pub fn yt_cancel(dls: State<DlState>, id: String) {
    dls.canceled.lock().unwrap_or_else(|e| e.into_inner()).insert(id.clone());
    // Clone the handle out and RELEASE `procs` before touching the child. Held
    // together, this deadlocked the whole download subsystem: download_attempt
    // holds the child lock across wait(), so if yt-dlp stopped writing without
    // exiting, yt_cancel blocked on that child while still holding `procs` — and
    // every other in-flight download blocked on `procs`. yt_cancel is a sync
    // command, so it pinned an IPC thread too.
    let child = dls.procs.lock().unwrap_or_else(|e| e.into_inner()).get(&id).cloned();
    if let Some(child) = child {
        if let Ok(mut c) = child.lock() {
            let _ = c.kill();
        }
    }
}

fn resolve_once(cfg: &YtCfg, page: &str, client: Option<&str>) -> Result<String, String> {
    let mut args = vec!["-g", "-f", FORMAT, "--no-playlist", "--no-warnings"];
    if let Some(c) = client {
        args.push("--extractor-args");
        args.push(c);
    }
    args.push(page);
    let out = run_ytdlp(cfg, &args)?;
    out.lines()
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| "no stream URL returned".into())
}

/// Direct audio stream URL for a video id, served from cache when fresh.
/// YouTube's format availability is a per-request roulette (SABR rollout:
/// audio-only formats often vanish for one client and are back seconds later),
/// so try several player clients — each attempt is a fresh dice roll, and the
/// format chain ends with itag-18-style full mp4 which the engine can decode.
/// Fresh cached stream URL, if any (shared by both backends).
pub fn cached_url(state: &YtState, id: &str) -> Option<String> {
    let cache = state.cache.lock().unwrap_or_else(|e| e.into_inner());
    cache.get(id).and_then(|(at, url)| (at.elapsed() < RESOLVE_TTL).then(|| url.clone()))
}

/// True when YouTube explicitly reports the video cannot be played on its own
/// (deleted, private, copyright, region-locked, members-only, Music Premium, age-gated).
/// Retrying other anonymous player clients wastes seconds and spams diagnostics.
pub fn is_permanent_unavailable(msg: &str) -> bool {
    let m = msg.to_ascii_lowercase();
    const PATTERNS: [&str; 17] = [
        "this video is not available",
        "video unavailable",
        "private video",
        "this video is private",
        "this video has been removed",
        "members-only",
        "members only",
        "join this channel to get access",
        "music premium",
        "not available in your country",
        "uploader has not made this video available",
        "copyright claim",
        "copyright grounds",
        "account associated with this video has been terminated",
        "this live event will begin",
        "premieres in",
        "sign in to confirm your age",
    ];
    PATTERNS.iter().any(|p| m.contains(p))
}

/// Concise, user-friendly explanation of a YouTube stream resolution failure.
pub fn friendly_yt_error(msg: &str) -> String {
    let m = msg.to_ascii_lowercase();
    if m.contains("music premium") {
        return "YouTube Music Premium only — use Alt to pick a public version".into();
    }
    if m.contains("members-only") || m.contains("members only") || m.contains("join this channel") {
        return "Channel members-only video — use Alt to pick another source".into();
    }
    if m.contains("private video") || m.contains("this video is private") {
        return "Private YouTube video — use Alt to pick another source".into();
    }
    if m.contains("sign in to confirm your age") || m.contains("age-restricted") {
        return "Age-restricted video — set browser cookies in Settings → YouTube".into();
    }
    if m.contains("not available in your country") || m.contains("uploader has not made this video available") {
        return "Region-blocked video — use Alt to pick another source".into();
    }
    if is_permanent_unavailable(&m) {
        return "Video unavailable on YouTube (deleted or removed) — use Alt to replace".into();
    }
    if m.contains("requested format is not available") || m.contains("n challenge solving failed") {
        return "YouTube challenge/format failed — install Node.js/Deno or update yt-dlp in Settings".into();
    }
    if m.contains("sign in to confirm") || m.contains("bot") || m.contains("429") || m.contains("too many requests") {
        return "YouTube temporarily rate-limited this request — retry shortly or configure cookies".into();
    }
    if m.contains("dns") || m.contains("timed out") || m.contains("connection refused") || m.contains("failed to lookup") || m.contains("network") {
        return "Network unreachable or timed out while contacting YouTube".into();
    }
    if m.contains("4551") || m.contains("1260") || m.contains("policy_blocked") {
        return "Windows security policy blocked yt-dlp — check Settings → YouTube".into();
    }
    msg.chars().take(160).collect()
}

fn prune_timed_map(map: &mut HashMap<String, (Instant, String)>, ttl: Duration) {
    if map.len() < MAX_RESOLVE_CACHE {
        return;
    }
    map.retain(|_, (at, _)| at.elapsed() < ttl);
    if map.len() >= MAX_RESOLVE_CACHE {
        if let Some(oldest) = map.iter().min_by_key(|(_, (at, _))| *at).map(|(k, _)| k.clone()) {
            map.remove(&oldest);
        }
    }
}

/// Store a stream URL in the shared cache (native backend path).
pub fn cache_url(state: &YtState, id: &str, url: String) {
    state.failed.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
    let mut cache = state.cache.lock().unwrap_or_else(|e| e.into_inner());
    prune_timed_map(&mut cache, RESOLVE_TTL);
    cache.insert(id.to_string(), (Instant::now(), url));
}

/// Fresh cached permanent-unavailability reason for a video id, if any.
pub fn cached_unavailable(state: &YtState, id: &str) -> Option<String> {
    let failed = state.failed.lock().unwrap_or_else(|e| e.into_inner());
    failed.get(id).and_then(|(at, reason)| (at.elapsed() < UNAVAILABLE_TTL).then(|| reason.clone()))
}

/// Remember a video id as temporarily unplayable to avoid tight retry loops.
pub fn cache_unavailable(state: &YtState, id: &str, reason: String) {
    let mut failed = state.failed.lock().unwrap_or_else(|e| e.into_inner());
    prune_timed_map(&mut failed, UNAVAILABLE_TTL);
    failed.insert(id.to_string(), (Instant::now(), reason));
}

/// Drop a URL after the media endpoint rejected it. Stream URLs are signed and
/// can expire earlier than their nominal TTL; retaining one makes every retry
/// fail with the same 403 until the cache ages out.
pub fn invalidate_url(state: &YtState, id: &str) {
    state.cache.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
    crate::ytnative::invalidate_player_cache(id);
}

pub fn resolve(state: &YtState, cfg: &YtCfg, id: &str) -> Result<String, String> {
    check_yt_id(id)?;
    if let Some((at, url)) = state.cache.lock().unwrap_or_else(|e| e.into_inner()).get(id) {
        if at.elapsed() < RESOLVE_TTL {
            return Ok(url.clone());
        }
    }
    if let Some(reason) = cached_unavailable(state, id) {
        return Err(reason);
    }
    let page = format!("https://www.youtube.com/watch?v={id}");
    let has_cookies = !cfg.cookies.lock().unwrap_or_else(|e| e.into_inner()).is_empty();
    const COOKIE_CLIENTS: [Option<&str>; 3] = [
        None,
        Some("youtube:player_client=web,tv"),
        Some("youtube:player_client=web_safari,mweb"),
    ];
    const ANON_CLIENTS: [Option<&str>; 3] = [
        None,
        Some("youtube:player_client=web,tv"),
        Some("youtube:player_client=ios,tv_simply"),
    ];
    let clients: &[Option<&str>] = if has_cookies { &COOKIE_CLIENTS } else { &ANON_CLIENTS };
    let mut url = None;
    let mut last_err = String::from("no resolve attempt ran");
    for &client in clients {
        crate::yt_governor::wait_blocking(crate::yt_governor::Lane::Player);
        match resolve_once(cfg, &page, client) {
            Ok(u) => {
                crate::yt_governor::record_success(crate::yt_governor::Lane::Player);
                url = Some(u);
                break;
            }
            Err(e) => {
                if crate::yt_governor::is_rate_limit_error(&e) {
                    crate::yt_governor::record_rate_limit(crate::yt_governor::Lane::Player, None, &e);
                    last_err = e;
                    break;
                }
                let perm = is_permanent_unavailable(&e);
                last_err = e;
                if perm {
                    // Do not burn extra yt-dlp cold starts on a deleted/private/unavailable video.
                    break;
                }
            }
        }
    }
    let url = match url {
        Some(u) => u,
        None => {
            if is_permanent_unavailable(&last_err) {
                cache_unavailable(state, id, last_err.clone());
                let _ = crate::diagnostics::record(
                    "warn",
                    "youtube",
                    "yt_dlp",
                    &format!("unavailable {id} (cached 30m): {last_err}"),
                );
            } else {
                dbg_log(&format!("resolve {id}: {last_err}"));
            }
            return Err(last_err);
        }
    };
    cache_url(state, id, url.clone());
    Ok(url)
}

/// Process execution must not block Tauri's async command workers.
pub async fn resolve_async(state: &YtState, cfg: &YtCfg, id: &str) -> Result<String, String> {
    let (state, cfg, id) = (state.clone(), cfg.clone(), id.to_string());
    tauri::async_runtime::spawn_blocking(move || resolve(&state, &cfg, &id))
        .await.map_err(|e| format!("stream resolver worker failed: {e}"))?
}

#[cfg(test)]
mod browser_tests {
    #[cfg(target_os = "windows")]
    #[test]
    fn finds_browsers_where_windows_keeps_them() {
        let base = std::env::temp_dir().join(format!("mp-browsers-{}", std::process::id()));
        let (local, roaming) = (base.join("local"), base.join("roaming"));
        for dir in [r"Microsoft\Edge\User Data\Default", r"Microsoft\Edge\User Data\Profile 2"] {
            std::fs::create_dir_all(local.join(dir)).unwrap();
        }
        std::fs::create_dir_all(roaming.join(r"Mozilla\Firefox\Profiles\abc.default-release")).unwrap();
        std::fs::write(roaming.join(r"Mozilla\Firefox\Profiles\abc.default-release\cookies.sqlite"), "").unwrap();
        std::fs::write(
            roaming.join(r"Mozilla\Firefox\profiles.ini"),
            "[Profile1]\nName=default\nIsRelative=1\nPath=Profiles/empty.default\n\n[Profile0]\nName=default-release\nIsRelative=1\nPath=Profiles/abc.default-release\n",
        ).unwrap();
        std::fs::create_dir_all(roaming.join(r"Opera Software\Opera Stable")).unwrap();
        let found = super::browsers_in(&local, &roaming);
        std::fs::remove_dir_all(&base).unwrap();
        let summary: Vec<(String, Vec<String>)> = found.into_iter().map(|b| (b.browser, b.profiles)).collect();
        assert_eq!(summary, vec![
            ("firefox".to_string(), vec!["abc.default-release".to_string()]),
            ("edge".to_string(), vec!["Default".to_string(), "Profile 2".to_string()]),
            ("opera".to_string(), vec!["Default".to_string()]),
        ]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn finds_browsers_where_linux_keeps_them() {
        let base = std::env::temp_dir().join(format!("mp-browsers-linux-{}", std::process::id()));
        let (home, cfg) = (base.join("home"), base.join("config"));
        std::fs::create_dir_all(cfg.join("chromium/Default")).unwrap();
        std::fs::create_dir_all(cfg.join("chromium/Profile 1")).unwrap();
        std::fs::create_dir_all(home.join(".mozilla/firefox/Profiles/xyz.default-release")).unwrap();
        std::fs::write(home.join(".mozilla/firefox/Profiles/xyz.default-release/cookies.sqlite"), "").unwrap();
        std::fs::write(
            home.join(".mozilla/firefox/profiles.ini"),
            "[Profile0]\nName=default-release\nIsRelative=1\nPath=Profiles/xyz.default-release\n",
        ).unwrap();
        let found = super::browsers_in_linux(&home, &cfg);
        std::fs::remove_dir_all(&base).unwrap();
        let summary: Vec<(String, Vec<String>)> = found.into_iter().map(|b| (b.browser, b.profiles)).collect();
        assert_eq!(summary, vec![
            ("firefox".to_string(), vec!["xyz.default-release".to_string()]),
            ("chromium".to_string(), vec!["Default".to_string(), "Profile 1".to_string()]),
        ]);
    }
}

#[cfg(test)]
mod url_guard_tests {
    use super::{
        bundled_bin_dirs_for, cached_url, cache_url, check_yt_id, check_yt_url,
        cleanup_download_root_candidates, existing_writable_dir, first_existing_writable_dir,
        invalidate_url, is_path_in_dirs, norm_cmp_path, parse_custom_args, scan_bins_with,
        tool_candidates_for, yt_cleanup_download_root, yt_download_root,
    };
    use std::{
        path::PathBuf,
        sync::atomic::{AtomicUsize, Ordering},
    };

    static CLEANUP_TEST_ROOT_SEQUENCE: AtomicUsize = AtomicUsize::new(0);

    #[test]
    fn custom_download_args_support_quotes_but_reject_app_owned_or_executable_options() {
        assert_eq!(
            parse_custom_args("--sleep-interval 1 --limit-rate '5 M'").unwrap(),
            vec!["--sleep-interval", "1", "--limit-rate", "5 M"],
        );
        for raw in ["--exec calc.exe", "--output elsewhere", "--cookies secret.txt", "--audio-format wav"] {
            assert!(parse_custom_args(raw).is_err(), "must reject {raw}");
        }
    }

    #[test]
    fn invalidating_a_failed_stream_forces_the_next_play_to_resolve_again() {
        let state = super::YtState::default();
        cache_url(&state, "dQw4w9WgXcQ", "https://googlevideo.example/old".into());
        assert!(cached_url(&state, "dQw4w9WgXcQ").is_some());
        invalidate_url(&state, "dQw4w9WgXcQ");
        assert!(cached_url(&state, "dQw4w9WgXcQ").is_none());
    }

    fn cleanup_test_root(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "music-player-cleanup-root-{name}-{}-{}",
            std::process::id(),
            CLEANUP_TEST_ROOT_SEQUENCE.fetch_add(1, Ordering::Relaxed),
        ))
    }

    fn remove_managed_test_root(root: &str) {
        crate::library::MANAGED_ROOTS
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .retain(|managed| managed != root);
    }

    #[test]
    fn accepts_real_youtube_links() {
        for u in [
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://youtu.be/dQw4w9WgXcQ",
            "https://music.youtube.com/playlist?list=PL123",
            "https://m.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://youtube.com/@channel/videos",
        ] {
            assert!(check_yt_url(u).is_ok(), "should accept {u}");
        }
    }

    #[test]
    fn rejects_option_injection() {
        // These are the shapes that turn a positional URL into a yt-dlp OPTION.
        for u in [
            r"--config-locations=C:\Users\x\Downloads\evil.txt",
            "--exec=calc.exe",
            "--load-info-json=/tmp/x.json",
            "-o/tmp/anywhere",
            "--paths=/tmp",
        ] {
            assert!(check_yt_url(u).is_err(), "must reject {u}");
        }
    }

    #[test]
    fn rejects_other_hosts_and_schemes() {
        for u in [
            "http://www.youtube.com/watch?v=x",       // not https
            "https://evil.com/watch?v=x",
            "https://www.youtube.com.evil.com/x",     // suffix trick
            "https://notyoutube.com/",
            "file:///etc/passwd",
            "",
        ] {
            assert!(check_yt_url(u).is_err(), "must reject {u}");
        }
    }

    #[test]
    fn rejects_control_characters_and_overlong() {
        assert!(check_yt_url("https://www.youtube.com/\nwatch").is_err());
        let long = format!("https://www.youtube.com/{}", "a".repeat(3000));
        assert!(check_yt_url(&long).is_err());
    }

    #[test]
    fn video_ids_are_exactly_eleven_safe_chars() {
        assert!(check_yt_id("dQw4w9WgXcQ").is_ok());
        assert!(check_yt_id("a_b-c1234_9").is_ok());
        for bad in ["", "short", "dQw4w9WgXcQextra", "dQw4w9WgXc/", "../../etc/pw", "-oevil"] {
            assert!(check_yt_id(bad).is_err(), "must reject {bad}");
        }
    }

    #[test]
    fn download_root_uses_the_download_resolver_for_a_writable_directory() {
        let path = cleanup_test_root("provisioned");
        let raw = path.to_string_lossy().into_owned();
        let resolved = tauri::async_runtime::block_on(yt_download_root(raw.clone())).unwrap();
        assert_eq!(resolved, crate::library::canon(&raw));
        assert!(crate::library::MANAGED_ROOTS
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .contains(&resolved));
        remove_managed_test_root(&resolved);
        std::fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn cleanup_writable_probe_does_not_create_a_missing_directory() {
        let path = cleanup_test_root("missing");
        let raw = path.to_string_lossy().into_owned();
        assert!(!path.exists());
        assert_eq!(existing_writable_dir(&raw), None);
        assert!(!path.exists());
    }

    #[test]
    fn cleanup_download_root_returns_the_existing_download_root() {
        let path = cleanup_test_root("existing");
        std::fs::create_dir_all(&path).unwrap();
        let raw = path.to_string_lossy().into_owned();
        let download_root = tauri::async_runtime::block_on(yt_download_root(raw.clone())).unwrap();
        remove_managed_test_root(&download_root);
        assert_eq!(
            tauri::async_runtime::block_on(yt_cleanup_download_root(raw)).unwrap(),
            Some(download_root.clone())
        );
        assert!(crate::library::MANAGED_ROOTS
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .contains(&download_root));
        remove_managed_test_root(&download_root);
        std::fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn cleanup_root_precedence_prefers_existing_configured_root() {
        let base = cleanup_test_root("configured-precedence");
        let configured = base.join("configured");
        let default = base.join("default");
        let app = base.join("app");
        std::fs::create_dir_all(&configured).unwrap();
        std::fs::create_dir_all(&default).unwrap();
        std::fs::create_dir_all(&app).unwrap();
        assert_eq!(
            first_existing_writable_dir([
                Some(configured.to_string_lossy().into_owned()),
                Some(default.to_string_lossy().into_owned()),
                Some(app.to_string_lossy().into_owned()),
            ]),
            Some(crate::library::canon(&configured.to_string_lossy()))
        );
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn custom_cleanup_root_never_falls_back_to_an_old_default() {
        assert_eq!(
            cleanup_download_root_candidates(
                "D:/New Music",
                "D:/New Music",
                "D:/Old Default",
                Some("D:/App Fallback".to_string()),
            ),
            vec!["D:/New Music".to_string()],
        );
    }

    #[test]
    fn empty_cleanup_setting_keeps_platform_fallbacks() {
        assert_eq!(
            cleanup_download_root_candidates(
                "",
                "D:/Default",
                "D:/Default",
                Some("D:/App Fallback".to_string()),
            ),
            vec!["D:/Default".to_string(), "D:/App Fallback".to_string()],
        );
    }

    #[test]
    fn cleanup_root_precedence_prefers_existing_default_root() {
        let base = cleanup_test_root("default-precedence");
        let configured = base.join("missing-configured");
        let default = base.join("default");
        let app = base.join("app");
        std::fs::create_dir_all(&default).unwrap();
        std::fs::create_dir_all(&app).unwrap();
        assert_eq!(
            first_existing_writable_dir([
                Some(configured.to_string_lossy().into_owned()),
                Some(default.to_string_lossy().into_owned()),
                Some(app.to_string_lossy().into_owned()),
            ]),
            Some(crate::library::canon(&default.to_string_lossy()))
        );
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn cleanup_root_precedence_uses_existing_app_fallback() {
        let base = cleanup_test_root("app-precedence");
        let configured = base.join("missing-configured");
        let default = base.join("missing-default");
        let app = base.join("app");
        std::fs::create_dir_all(&app).unwrap();
        assert_eq!(
            first_existing_writable_dir([
                Some(configured.to_string_lossy().into_owned()),
                Some(default.to_string_lossy().into_owned()),
                Some(app.to_string_lossy().into_owned()),
            ]),
            Some(crate::library::canon(&app.to_string_lossy()))
        );
        std::fs::remove_dir_all(base).unwrap();
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn bundled_bin_candidates_precede_managed_and_path() {
        let exe_dir = std::path::Path::new(r"C:\Apps\MusicPlayer");
        let managed = r"C:\Users\demo\AppData\Local\MusicPlayer\bin";
        let ff = tool_candidates_for("ffmpeg", Some(r"D:\custom\yt-dlp.exe"), Some(exe_dir), managed);
        assert_eq!(norm_cmp_path(&ff[0]), norm_cmp_path(r"C:\Apps\MusicPlayer\bin\ffmpeg.exe"));
        assert_eq!(norm_cmp_path(&ff[1]), norm_cmp_path(r"C:\Apps\MusicPlayer\ffmpeg.exe"));
        assert_eq!(norm_cmp_path(&ff[2]), norm_cmp_path(r"D:\custom\ffmpeg.exe"));
        assert_eq!(norm_cmp_path(&ff[3]), norm_cmp_path(r"C:\Users\demo\AppData\Local\MusicPlayer\bin\ffmpeg.exe"));
        assert_eq!(ff[4], "ffmpeg");

        let yt = scan_bins_with(Some(exe_dir), r"C:\Users\demo");
        assert_eq!(norm_cmp_path(&yt[0]), norm_cmp_path(r"C:\Apps\MusicPlayer\bin\yt-dlp.exe"));
        assert_eq!(norm_cmp_path(&yt[1]), norm_cmp_path(r"C:\Apps\MusicPlayer\yt-dlp.exe"));
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn bundled_bin_candidates_precede_managed_and_path() {
        let exe_dir = std::path::Path::new("/opt/music-player");
        let managed = "/home/demo/.local/bin";
        let ff = tool_candidates_for("ffmpeg", Some("/custom/yt-dlp"), Some(exe_dir), managed);
        assert_eq!(norm_cmp_path(&ff[0]), norm_cmp_path("/opt/music-player/bin/ffmpeg"));
        assert_eq!(norm_cmp_path(&ff[1]), norm_cmp_path("/opt/music-player/ffmpeg"));
        assert_eq!(norm_cmp_path(&ff[2]), norm_cmp_path("/custom/ffmpeg"));
        assert_eq!(norm_cmp_path(&ff[3]), norm_cmp_path("/home/demo/.local/bin/ffmpeg"));
        assert_eq!(ff[4], "ffmpeg");

        let yt = scan_bins_with(Some(exe_dir), "/home/demo");
        assert_eq!(norm_cmp_path(&yt[0]), norm_cmp_path("/opt/music-player/bin/yt-dlp"));
        assert_eq!(norm_cmp_path(&yt[1]), norm_cmp_path("/opt/music-player/yt-dlp"));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn bundled_dir_detection_is_case_insensitive_and_beats_managed_overlap() {
        let install_dir = std::path::Path::new(r"C:\Users\Demo\AppData\Local\MusicPlayer");
        let dirs = bundled_bin_dirs_for(Some(install_dir));
        assert!(is_path_in_dirs(
            r"c:\users\demo\appdata\local\musicplayer\bin\ffmpeg.exe",
            &dirs
        ));
        assert!(is_path_in_dirs(
            r"\\?\C:\Users\Demo\AppData\Local\MusicPlayer\ffprobe.exe",
            &dirs
        ));
        assert!(!is_path_in_dirs(r"C:\Windows\System32\ffmpeg.exe", &dirs));
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn bundled_dir_detection_matches_posix_bundled_paths() {
        let install_dir = std::path::Path::new("/opt/music-player");
        let dirs = bundled_bin_dirs_for(Some(install_dir));
        assert!(is_path_in_dirs("/opt/music-player/bin/ffmpeg", &dirs));
        assert!(is_path_in_dirs("/opt/music-player/ffprobe", &dirs));
        assert!(!is_path_in_dirs("/usr/bin/ffmpeg", &dirs));
    }

    #[test]
    fn unavailable_classifier_and_negative_cache_prevent_retry_spam() {
        assert!(super::is_permanent_unavailable("ERROR: [youtube] SJmp_4--KaE: This video is not available"));
        assert!(super::is_permanent_unavailable("unplayable: Private video"));
        assert!(super::is_permanent_unavailable("Only available to Music Premium members"));
        assert!(!super::is_permanent_unavailable("HTTP 429 Too Many Requests"));
        assert!(!super::is_permanent_unavailable("connection timed out"));

        let st = super::YtState::default();
        assert!(super::cached_unavailable(&st, "SJmp_4--KaE").is_none());
        super::cache_unavailable(&st, "SJmp_4--KaE", "This video is not available".into());
        assert_eq!(
            super::cached_unavailable(&st, "SJmp_4--KaE").as_deref(),
            Some("This video is not available")
        );
        // Caching a valid stream URL clears any prior negative entry.
        super::cache_url(&st, "SJmp_4--KaE", "https://example.invalid/audio.m4a".into());
        assert!(super::cached_unavailable(&st, "SJmp_4--KaE").is_none());
        assert!(super::friendly_yt_error("This video is not available").contains("Alt"));
        assert!(super::friendly_yt_error("ERROR: Requested format is not available").contains("Node.js"));
    }

    #[test]
    fn bracket_id_index_and_non_geo_refusal_classification() {
        assert_eq!(
            super::extract_bracket_yt_id("Knew day [dQw4w9WgXcQ].m4a").as_deref(),
            Some("dQw4w9WgXcQ")
        );
        assert_eq!(super::extract_bracket_yt_id("Song [short].mp3"), None);
        assert_eq!(super::extract_bracket_yt_id("NoBrackets.flac"), None);

        assert!(super::is_definitive_non_geo_refusal("Private video"));
        assert!(super::is_definitive_non_geo_refusal("Only for Music Premium members"));
        assert!(super::is_definitive_non_geo_refusal("Video has been removed"));
        // Geo-blocks stay eligible for yt-dlp fallback (ANDROID_VR uses gl=US).
        assert!(!super::is_definitive_non_geo_refusal("Not available in your country"));
        assert!(!super::is_definitive_non_geo_refusal("HTTP 429 Too Many Requests"));
    }

    #[test]
    fn ytdlp_ejs_version_gate_protects_legacy_binaries() {
        assert!(!super::ytdlp_version_supports_ejs(""));
        assert!(!super::ytdlp_version_supports_ejs("2024.04.09"));
        assert!(!super::ytdlp_version_supports_ejs("2025.11.11"));
        assert!(super::ytdlp_version_supports_ejs("2025.11.12"));
        assert!(super::ytdlp_version_supports_ejs("2026.11.23"));
        assert!(super::ytdlp_version_supports_ejs("2026.03.17.232815"));
    }
}
