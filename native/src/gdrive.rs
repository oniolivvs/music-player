//! Direct Google Drive cloud synchronization via OAuth 2.0 (PKCE loopback) + Drive v3 API:
//! - Minimal scope `https://www.googleapis.com/auth/drive.file`: Music Player can ONLY
//!   see and touch the folder it creates (`MusicPlayer-Sync` by default) and its
//!   `music-player-sync.json` file — never any other personal Google Drive files.
//! - Works identically on Windows, Linux, and Android without installing the Google Drive
//!   desktop app, with automatic `refresh_token` renewal and 401 forced-refresh retry.
//! - Tokens and optional OAuth client secret are stored strictly in the OS credential vault
//!   (Windows Credential Manager / Linux Secret Service with `0600` fallback), never in
//!   `settings.json`, exports, or logs.

use crate::sync::{delete_os_secret, read_os_secret, write_os_secret, SYNC_FILENAME};
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;

pub const DEFAULT_GDRIVE_FOLDER: &str = "MusicPlayer-Sync";
pub const GDRIVE_CONSOLE_URL: &str = "https://console.cloud.google.com/apis/credentials";
pub const GDRIVE_ENABLE_API_URL: &str = "https://console.cloud.google.com/apis/library/drive.googleapis.com";
const DRIVE_API_BASE: &str = "https://www.googleapis.com";
const OAUTH_AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const OAUTH_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const DRIVE_SCOPE: &str = "https://www.googleapis.com/auth/drive.file";
const FOLDER_MIME: &str = "application/vnd.google-apps.folder";

const GDRIVE_TOKENS_KEY: &str = "gdrive-tokens";
const GDRIVE_SECRET_KEY: &str = "gdrive-client-secret";
const OAUTH_LIFETIME: Duration = Duration::from_secs(300);

/// Optional build-time Google OAuth credentials (injected via CI secrets when configured).
pub fn builtin_client_id() -> &'static str {
    option_env!("MUSIC_PLAYER_GOOGLE_CLIENT_ID").unwrap_or("").trim()
}

pub fn builtin_client_secret() -> &'static str {
    option_env!("MUSIC_PLAYER_GOOGLE_CLIENT_SECRET").unwrap_or("").trim()
}

pub fn effective_client_id(configured: &str) -> String {
    let trimmed = configured.trim();
    if !trimmed.is_empty() {
        trimmed.to_string()
    } else {
        builtin_client_id().to_string()
    }
}

pub fn effective_client_secret() -> Option<String> {
    load_client_secret().or_else(|| {
        let s = builtin_client_secret();
        if s.is_empty() { None } else { Some(s.to_string()) }
    })
}

/// Sanitize a user-chosen Google Drive folder name.
pub fn sanitize_folder_name(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| match c {
            '/' | '\\' => '-',
            other => other,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        DEFAULT_GDRIVE_FOLDER.to_string()
    } else {
        trimmed.chars().take(100).collect()
    }
}

/// Escape single quotes and backslashes for Google Drive v3 `q=` query strings.
pub fn escape_drive_query(value: &str) -> String {
    value.replace('\\', "\\\\").replace('\'', "\\'")
}

fn now_epoch_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

// ═══ Secure Local Token Storage (OS Credential Vault) ═══

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GoogleDriveTokens {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: String,
    #[serde(default)]
    pub expires_at: i64,
    #[serde(default)]
    pub email: String,
}

pub fn save_tokens(tokens: &GoogleDriveTokens) -> Result<(), String> {
    let raw = serde_json::to_string(tokens).map_err(|e| e.to_string())?;
    write_os_secret(GDRIVE_TOKENS_KEY, &raw)
}

pub fn load_tokens() -> Option<GoogleDriveTokens> {
    let raw = read_os_secret(GDRIVE_TOKENS_KEY)?;
    serde_json::from_str::<GoogleDriveTokens>(&raw)
        .ok()
        .filter(|t| !t.access_token.trim().is_empty() || !t.refresh_token.trim().is_empty())
}

pub fn clear_tokens() -> Result<(), String> {
    delete_os_secret(GDRIVE_TOKENS_KEY)
}

pub fn connected_email() -> Option<String> {
    load_tokens().map(|t| t.email)
}

pub fn save_client_secret(secret: &str) -> Result<(), String> {
    let trimmed = secret.trim();
    if trimmed.is_empty() {
        return clear_client_secret();
    }
    write_os_secret(GDRIVE_SECRET_KEY, trimmed)
}

pub fn load_client_secret() -> Option<String> {
    read_os_secret(GDRIVE_SECRET_KEY)
}

pub fn clear_client_secret() -> Result<(), String> {
    delete_os_secret(GDRIVE_SECRET_KEY)
}

// ═══ PKCE (S256) & URL helpers ═══

pub fn generate_pkce_pair() -> (String, String) {
    let verifier = format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
    let digest = Sha256::digest(verifier.as_bytes());
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest);
    (verifier, challenge)
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 16);
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
        } else if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(v) = u8::from_str_radix(hex_str, 16) {
                    out.push(v);
                    i += 3;
                    continue;
                }
            }
            out.push(bytes[i]);
            i += 1;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn build_auth_url(client_id: &str, redirect_uri: &str, state: &str, code_challenge: &str) -> String {
    format!(
        "{OAUTH_AUTH_URL}?client_id={}&redirect_uri={}&response_type=code&scope={}&access_type=offline&prompt=consent&state={}&code_challenge={}&code_challenge_method=S256",
        percent_encode(client_id),
        percent_encode(redirect_uri),
        percent_encode(DRIVE_SCOPE),
        percent_encode(state),
        percent_encode(code_challenge),
    )
}

/// Extract `(code, state, error)` from the first HTTP request line `GET /callback?... HTTP/1.1`.
pub fn parse_oauth_callback(request_line: &str) -> Option<(Option<String>, Option<String>, Option<String>)> {
    let target = request_line.split_whitespace().nth(1)?;
    let (path, query) = target.split_once('?')?;
    if !path.starts_with("/callback") {
        return None;
    }
    let mut code = None;
    let mut state = None;
    let mut error = None;
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        match k {
            "code" => code = Some(percent_decode(v)),
            "state" => state = Some(percent_decode(v)),
            "error" => error = Some(percent_decode(v)),
            _ => {}
        }
    }
    Some((code, state, error))
}

// ═══ OAuth 2.0 Loopback Session ═══

struct AuthSession {
    state_nonce: String,
    started: Instant,
    result: Option<Result<GoogleDriveTokens, String>>,
}

#[derive(Default)]
pub struct GoogleAuthState {
    session: Arc<Mutex<Option<AuthSession>>>,
}

pub fn auth_state() -> &'static GoogleAuthState {
    static STATE: OnceLock<GoogleAuthState> = OnceLock::new();
    STATE.get_or_init(GoogleAuthState::default)
}

pub enum GoogleAuthPoll {
    Idle,
    Waiting,
    Ready(GoogleDriveTokens),
    Failed(String),
}

pub async fn begin_auth(configured_client_id: String, configured_secret: Option<String>) -> Result<(), String> {
    let client_id = effective_client_id(&configured_client_id);
    if client_id.is_empty() {
        return Err("Enter a Google OAuth Client ID (Desktop app type) before connecting.".into());
    }
    if let Some(secret) = configured_secret.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let _ = save_client_secret(secret);
    }
    let client_secret = configured_secret
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(effective_client_secret);

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("Cannot open local OAuth loopback port: {e}"))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let redirect_uri = format!("http://127.0.0.1:{port}/callback");
    let state_nonce = uuid::Uuid::new_v4().simple().to_string();
    let (verifier, challenge) = generate_pkce_pair();

    {
        let mut guard = auth_state().session.lock().map_err(|_| "Google OAuth session unavailable")?;
        *guard = Some(AuthSession {
            state_nonce: state_nonce.clone(),
            started: Instant::now(),
            result: None,
        });
    }

    let shared = Arc::clone(&auth_state().session);
    let auth_url = build_auth_url(&client_id, &redirect_uri, &state_nonce, &challenge);
    tokio::spawn(run_oauth_listener(
        listener,
        shared,
        state_nonce,
        client_id,
        client_secret,
        verifier,
        redirect_uri,
    ));

    if let Err(error) = open::that_detached(&auth_url) {
        if let Ok(mut guard) = auth_state().session.lock() {
            *guard = None;
        }
        return Err(format!("Cannot open system browser: {error}"));
    }
    Ok(())
}

pub fn poll_auth() -> GoogleAuthPoll {
    let Ok(mut guard) = auth_state().session.lock() else {
        return GoogleAuthPoll::Idle;
    };
    let Some(session) = guard.as_mut() else {
        return GoogleAuthPoll::Idle;
    };
    if let Some(res) = session.result.take() {
        *guard = None;
        return match res {
            Ok(tokens) => GoogleAuthPoll::Ready(tokens),
            Err(err) => GoogleAuthPoll::Failed(err),
        };
    }
    if session.started.elapsed() >= OAUTH_LIFETIME {
        *guard = None;
        return GoogleAuthPoll::Failed("Google Drive sign-in timed out. Please try again.".into());
    }
    GoogleAuthPoll::Waiting
}

pub fn cancel_auth() {
    if let Ok(mut guard) = auth_state().session.lock() {
        *guard = None;
    }
}

async fn run_oauth_listener(
    listener: TcpListener,
    shared: Arc<Mutex<Option<AuthSession>>>,
    expected_state: String,
    client_id: String,
    client_secret: Option<String>,
    code_verifier: String,
    redirect_uri: String,
) {
    let deadline = Instant::now() + OAUTH_LIFETIME;
    while Instant::now() < deadline {
        let active = shared
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|s| s.state_nonce == expected_state && s.result.is_none()))
            .unwrap_or(false);
        if !active {
            break;
        }
        if let Ok(Ok((mut stream, addr))) = timeout(Duration::from_secs(1), listener.accept()).await {
            if !addr.ip().is_loopback() {
                continue;
            }
            let mut buf = [0u8; 8192];
            let Ok(Ok(n)) = timeout(Duration::from_secs(5), stream.read(&mut buf)).await else {
                continue;
            };
            if n == 0 {
                continue;
            }
            let req = String::from_utf8_lossy(&buf[..n]);
            let first = req.lines().next().unwrap_or("");
            let Some((code, state, error)) = parse_oauth_callback(first) else {
                let _ = write_html(&mut stream, "404 Not Found", "<h1>404</h1>").await;
                continue;
            };
            let outcome = if let Some(err) = error {
                Err(format!("Google authorization declined: {err}"))
            } else if state.as_deref() != Some(expected_state.as_str()) {
                Err("Invalid OAuth state (CSRF protection).".into())
            } else if let Some(code) = code.filter(|c| !c.is_empty()) {
                exchange_code_for_tokens(&client_id, client_secret.as_deref(), &code, &code_verifier, &redirect_uri).await
            } else {
                Err("Missing Google authorization code.".into())
            };

            let html = match &outcome {
                Ok(tokens) => {
                    let who = if tokens.email.is_empty() {
                        String::new()
                    } else {
                        let safe_email = tokens.email.replace('<', "&lt;").replace('>', "&gt;");
                        format!(" ({safe_email})")
                    };
                    format!(
                        "<!doctype html><html lang='en'><meta charset='utf-8'><title>Google Drive connected</title><style>body{{font:16px system-ui;background:#0b0b0f;color:#f3f4f7;max-width:34rem;margin:12vh auto;padding:2rem}}h1{{color:#34d399}}</style><h1>Google Drive connected{who}</h1><p>You can close this tab and return to Music Player.</p></html>"
                    )
                }
                Err(msg) => format!(
                    "<!doctype html><html lang='en'><meta charset='utf-8'><title>Sign-in failed</title><style>body{{font:16px system-ui;background:#0b0b0f;color:#f3f4f7;max-width:34rem;margin:12vh auto;padding:2rem}}h1{{color:#f87171}}</style><h1>Sign-in failed</h1><p>{}</p></html>",
                    msg.replace('<', "&lt;").replace('>', "&gt;")
                ),
            };
            let _ = write_html(&mut stream, "200 OK", &html).await;
            if let Ok(mut guard) = shared.lock() {
                if let Some(session) = guard.as_mut().filter(|s| s.state_nonce == expected_state) {
                    session.result = Some(outcome);
                }
            }
            break;
        }
    }
}

async fn write_html(stream: &mut TcpStream, status: &str, body: &str) -> Result<(), String> {
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(resp.as_bytes()).await.map_err(|e| e.to_string())
}

#[derive(Deserialize)]
struct OAuthTokenResponse {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    expires_in: Option<i64>,
    #[serde(default)]
    scope: Option<String>,
}

/// Inspect Google Drive v3 error JSON to produce an actionable user message.
pub fn format_drive_api_error(status: u16, raw_body: &str, fallback: &str) -> String {
    let mut reason = String::new();
    let mut message = String::new();
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(raw_body) {
        if let Some(err) = val.get("error") {
            if let Some(msg) = err.get("message").and_then(|v| v.as_str()) {
                message = msg.trim().to_string();
            }
            if let Some(r) = err
                .get("errors")
                .and_then(|v| v.as_array())
                .and_then(|arr| arr.first())
                .and_then(|item| item.get("reason"))
                .and_then(|v| v.as_str())
            {
                reason = r.trim().to_string();
            }
            if reason.is_empty() {
                if let Some(r) = err
                    .get("details")
                    .and_then(|v| v.as_array())
                    .and_then(|arr| arr.iter().find_map(|d| d.get("reason").and_then(|v| v.as_str())))
                {
                    reason = r.trim().to_string();
                }
            }
        }
    }
    let lower_reason = reason.to_ascii_lowercase();
    let lower_msg = message.to_ascii_lowercase();
    if lower_reason.contains("accessnotconfigured")
        || lower_reason.contains("service_disabled")
        || lower_msg.contains("has not been used in project")
        || lower_msg.contains("is disabled")
    {
        return "Google Drive API is disabled on your Google Cloud project — click 'Enable Drive API' and try again.".into();
    }
    if lower_reason.contains("insufficientpermissions")
        || lower_reason.contains("insufficient")
        || lower_msg.contains("insufficient authentication scopes")
        || lower_msg.contains("insufficient permission")
    {
        return "Google Drive permission was not granted during sign-in — disconnect, reconnect, and approve Google Drive access.".into();
    }
    if status == 401 {
        return "Google Drive session expired or revoked — click Reconnect.".into();
    }
    if !message.is_empty() {
        let short: String = message.chars().take(180).collect();
        return format!("{fallback} (HTTP {status}): {short}");
    }
    format!("{fallback} (HTTP {status})")
}

async fn exchange_code_for_tokens(
    client_id: &str,
    client_secret: Option<&str>,
    code: &str,
    code_verifier: &str,
    redirect_uri: &str,
) -> Result<GoogleDriveTokens, String> {
    let client = reqwest::Client::builder()
        .user_agent(format!("MusicPlayer/{}", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| format!("Network unavailable: {e}"))?;

    let mut form = vec![
        ("grant_type", "authorization_code"),
        ("code", code),
        ("client_id", client_id),
        ("redirect_uri", redirect_uri),
        ("code_verifier", code_verifier),
    ];
    if let Some(secret) = client_secret.filter(|s| !s.is_empty()) {
        form.push(("client_secret", secret));
    }

    let resp = client
        .post(OAUTH_TOKEN_URL)
        .form(&form)
        .send()
        .await
        .map_err(|e| format!("Google OAuth token exchange failed: {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(format!(
            "Google OAuth rejected (HTTP {}): {}",
            status.as_u16(),
            body.chars().take(180).collect::<String>()
        ));
    }
    let parsed: OAuthTokenResponse = resp.json().await.map_err(|e| format!("Invalid OAuth response: {e}"))?;
    if let Some(granted) = parsed.scope.as_deref() {
        if !granted.contains("drive.file") && !granted.contains("/auth/drive") {
            return Err("Google Drive permission was not checked — retry and allow Google Drive access.".into());
        }
    }
    let expires_at = parsed.expires_in.map(|sec| now_epoch_secs() + sec).unwrap_or(0);
    let email = fetch_drive_user_email(&client, &parsed.access_token).await?;
    let tokens = GoogleDriveTokens {
        access_token: parsed.access_token,
        refresh_token: parsed.refresh_token.unwrap_or_default(),
        expires_at,
        email,
    };
    save_tokens(&tokens)?;
    Ok(tokens)
}

async fn fetch_drive_user_email(client: &reqwest::Client, access_token: &str) -> Result<String, String> {
    #[derive(Deserialize)]
    struct DriveAboutUser {
        #[serde(rename = "emailAddress", default)]
        email_address: String,
    }
    #[derive(Deserialize)]
    struct DriveAbout {
        #[serde(default)]
        user: Option<DriveAboutUser>,
    }
    let url = format!("{DRIVE_API_BASE}/drive/v3/about?fields=user(emailAddress)");
    let Ok(resp) = client.get(&url).bearer_auth(access_token).send().await else {
        return Ok(String::new());
    };
    let status = resp.status();
    if status == reqwest::StatusCode::FORBIDDEN {
        let body = resp.text().await.unwrap_or_default();
        return Err(format_drive_api_error(403, &body, "Google Drive access denied"));
    }
    if !status.is_success() {
        return Ok(String::new());
    }
    Ok(resp
        .json::<DriveAbout>()
        .await
        .ok()
        .and_then(|a| a.user)
        .map(|u| u.email_address)
        .unwrap_or_default())
}

/// Detect whether a Google Drive error indicates an expired or revoked OAuth session.
pub fn is_session_expired_error(msg: &str) -> bool {
    let low = msg.to_ascii_lowercase();
    low.contains("invalid_grant")
        || low.contains("revoked")
        || low.contains("expired")
        || low.contains("reconnect")
        || low.contains("http 401")
}

/// Classify `oauth2.googleapis.com/token` refresh error payloads.
pub fn parse_oauth_refresh_error(status: u16, raw_body: &str) -> String {
    let mut oauth_err = String::new();
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(raw_body) {
        if let Some(e) = val.get("error").and_then(|v| v.as_str()) {
            oauth_err = e.trim().to_ascii_lowercase();
        }
    }
    if oauth_err == "invalid_client" {
        return "Invalid Google OAuth credentials — verify your Client ID/Secret and reconnect.".into();
    }
    if oauth_err == "invalid_grant" || status == 401 || status == 400 {
        return "Google Drive session expired or revoked — click Reconnect to renew access.".into();
    }
    if !oauth_err.is_empty() {
        return format!("Google token refresh failed (HTTP {status}: {oauth_err})");
    }
    format!("Google token refresh failed (HTTP {status})")
}

pub async fn ensure_valid_access_token_with_force(
    client: &reqwest::Client,
    configured_client_id: &str,
    force_refresh: bool,
) -> Result<GoogleDriveTokens, String> {
    let mut tokens = load_tokens().ok_or_else(|| "Google Drive is not connected — click 'Connect Google Drive'.".to_string())?;
    let now = now_epoch_secs();
    let expired = tokens.expires_at > 0 && now >= tokens.expires_at - 120;
    if !force_refresh && !expired && !tokens.access_token.trim().is_empty() {
        return Ok(tokens);
    }
    if tokens.refresh_token.trim().is_empty() {
        return Err("Google Drive session expired — click Reconnect to renew access.".into());
    }
    let client_id = effective_client_id(configured_client_id);
    if client_id.is_empty() {
        return Err("Missing Google OAuth Client ID to refresh the session.".into());
    }
    let client_secret = effective_client_secret();
    let mut form: Vec<(&str, &str)> = vec![
        ("grant_type", "refresh_token"),
        ("refresh_token", tokens.refresh_token.as_str()),
        ("client_id", client_id.as_str()),
    ];
    if let Some(ref secret) = client_secret {
        form.push(("client_secret", secret.as_str()));
    }
    let resp = client
        .post(OAUTH_TOKEN_URL)
        .form(&form)
        .send()
        .await
        .map_err(|e| format!("Google token refresh failed: {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(parse_oauth_refresh_error(status.as_u16(), &body));
    }
    let refreshed: OAuthTokenResponse = resp.json().await.map_err(|e| format!("Invalid Google refresh response: {e}"))?;
    tokens.access_token = refreshed.access_token;
    if let Some(rt) = refreshed.refresh_token.filter(|s| !s.is_empty()) {
        tokens.refresh_token = rt;
    }
    tokens.expires_at = refreshed.expires_in.map(|sec| now_epoch_secs() + sec).unwrap_or(0);
    if tokens.email.is_empty() {
        if let Ok(email) = fetch_drive_user_email(client, &tokens.access_token).await {
            tokens.email = email;
        }
    }
    let _ = save_tokens(&tokens);
    Ok(tokens)
}

// ═══ Google Drive v3 API (folder + direct JSON sync file) ═══

#[derive(Deserialize)]
struct DriveFileMeta {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    trashed: bool,
    #[serde(rename = "mimeType", default)]
    mime_type: String,
}

#[derive(Deserialize)]
struct DriveFileList {
    #[serde(default)]
    files: Vec<DriveFileMeta>,
}

pub(crate) fn build_multipart_upload(boundary: &str, folder_id: &str, file_name: &str, json_body: &str) -> Vec<u8> {
    let meta = serde_json::json!({
        "name": file_name,
        "parents": [folder_id],
        "mimeType": "application/json",
    });
    let mut out = Vec::with_capacity(json_body.len() + 512);
    out.extend_from_slice(format!("--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n").as_bytes());
    out.extend_from_slice(meta.to_string().as_bytes());
    out.extend_from_slice(format!("\r\n--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n").as_bytes());
    out.extend_from_slice(json_body.as_bytes());
    out.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    out
}

pub async fn ensure_folder_with_base(
    client: &reqwest::Client,
    api_base: &str,
    access_token: &str,
    folder_name: &str,
    cached_folder_id: &str,
) -> Result<String, String> {
    let clean_name = sanitize_folder_name(folder_name);

    let cached = cached_folder_id.trim();
    if !cached.is_empty() {
        let check_url = format!("{api_base}/drive/v3/files/{cached}?fields=id,name,trashed,mimeType");
        if let Ok(resp) = client.get(&check_url).bearer_auth(access_token).send().await {
            if resp.status().is_success() {
                if let Ok(meta) = resp.json::<DriveFileMeta>().await {
                    if !meta.trashed && meta.mime_type == FOLDER_MIME && meta.name == clean_name {
                        return Ok(meta.id);
                    }
                }
            }
        }
    }

    let q = format!(
        "name='{}' and mimeType='{FOLDER_MIME}' and trashed=false",
        escape_drive_query(&clean_name)
    );
    let list_url = format!(
        "{api_base}/drive/v3/files?q={}&fields=files(id,name,trashed,mimeType)&spaces=drive&pageSize=10",
        percent_encode(&q)
    );
    let list_resp = client
        .get(&list_url)
        .bearer_auth(access_token)
        .send()
        .await
        .map_err(|e| format!("Google Drive unreachable: {e}"))?;
    let status = list_resp.status();
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return Err("Google Drive session expired or revoked — click Reconnect.".into());
    }
    if !status.is_success() {
        let body = list_resp.text().await.unwrap_or_default();
        return Err(format_drive_api_error(status.as_u16(), &body, "Google Drive folder lookup failed"));
    }
    let listed: DriveFileList = list_resp.json().await.map_err(|e| format!("Invalid Google Drive list: {e}"))?;
    if let Some(found) = listed.files.into_iter().find(|f| !f.trashed && f.name == clean_name) {
        return Ok(found.id);
    }

    let create_url = format!("{api_base}/drive/v3/files?fields=id,name,trashed,mimeType");
    let create_body = serde_json::json!({
        "name": clean_name,
        "mimeType": FOLDER_MIME,
    });
    let create_resp = client
        .post(&create_url)
        .bearer_auth(access_token)
        .json(&create_body)
        .send()
        .await
        .map_err(|e| format!("Cannot create Google Drive folder: {e}"))?;
    let create_status = create_resp.status();
    if !create_status.is_success() {
        let body = create_resp.text().await.unwrap_or_default();
        return Err(format_drive_api_error(create_status.as_u16(), &body, "Google Drive folder creation failed"));
    }
    let created: DriveFileMeta = create_resp.json().await.map_err(|e| format!("Invalid folder creation response: {e}"))?;
    Ok(created.id)
}

pub async fn find_sync_file_with_base(
    client: &reqwest::Client,
    api_base: &str,
    access_token: &str,
    folder_id: &str,
) -> Result<Option<String>, String> {
    let q = format!(
        "'{}' in parents and name='{}' and trashed=false",
        escape_drive_query(folder_id),
        escape_drive_query(SYNC_FILENAME),
    );
    let url = format!(
        "{api_base}/drive/v3/files?q={}&fields=files(id,name)&spaces=drive&orderBy=modifiedTime%20desc&pageSize=5",
        percent_encode(&q)
    );
    let resp = client
        .get(&url)
        .bearer_auth(access_token)
        .send()
        .await
        .map_err(|e| format!("Google Drive unreachable: {e}"))?;
    if !resp.status().is_success() {
        let code = resp.status().as_u16();
        let body = resp.text().await.unwrap_or_default();
        return Err(format_drive_api_error(code, &body, "Google Drive file search failed"));
    }
    let list: DriveFileList = resp.json().await.map_err(|e| format!("Invalid Drive file list: {e}"))?;
    Ok(list.files.into_iter().next().map(|f| f.id))
}

pub async fn download_file_with_base(
    client: &reqwest::Client,
    api_base: &str,
    access_token: &str,
    file_id: &str,
) -> Result<String, String> {
    let url = format!("{api_base}/drive/v3/files/{file_id}?alt=media");
    let resp = client
        .get(&url)
        .bearer_auth(access_token)
        .send()
        .await
        .map_err(|e| format!("Google Drive download failed: {e}"))?;
    if !resp.status().is_success() {
        let code = resp.status().as_u16();
        let body = resp.text().await.unwrap_or_default();
        return Err(format_drive_api_error(code, &body, "Google Drive download rejected"));
    }
    resp.text().await.map_err(|e| format!("Google Drive read failed: {e}"))
}

pub async fn upload_sync_file_with_base(
    client: &reqwest::Client,
    api_base: &str,
    access_token: &str,
    folder_id: &str,
    existing_file_id: Option<&str>,
    json_body: &str,
) -> Result<String, String> {
    if let Some(fid) = existing_file_id {
        let url = format!("{api_base}/upload/drive/v3/files/{fid}?uploadType=media&fields=id");
        let resp = client
            .patch(&url)
            .bearer_auth(access_token)
            .header("Content-Type", "application/json; charset=utf-8")
            .body(json_body.as_bytes().to_vec())
            .send()
            .await
            .map_err(|e| format!("Google Drive upload failed: {e}"))?;
        if !resp.status().is_success() {
            let code = resp.status().as_u16();
            let body = resp.text().await.unwrap_or_default();
            return Err(format_drive_api_error(code, &body, "Google Drive update rejected"));
        }
        return Ok(fid.to_string());
    }
    let boundary = format!("musicplayer_sync_{}", uuid::Uuid::new_v4().simple());
    let payload = build_multipart_upload(&boundary, folder_id, SYNC_FILENAME, json_body);
    let url = format!("{api_base}/upload/drive/v3/files?uploadType=multipart&fields=id");
    let resp = client
        .post(&url)
        .bearer_auth(access_token)
        .header("Content-Type", format!("multipart/related; boundary={boundary}"))
        .body(payload)
        .send()
        .await
        .map_err(|e| format!("Google Drive upload failed: {e}"))?;
    if !resp.status().is_success() {
        let code = resp.status().as_u16();
        let body = resp.text().await.unwrap_or_default();
        return Err(format_drive_api_error(code, &body, "Google Drive file creation rejected"));
    }
    let meta: DriveFileMeta = resp.json().await.map_err(|e| format!("Invalid Drive upload response: {e}"))?;
    Ok(meta.id)
}

pub async fn ensure_folder(client: &reqwest::Client, access_token: &str, folder_name: &str, cached_folder_id: &str) -> Result<String, String> {
    ensure_folder_with_base(client, DRIVE_API_BASE, access_token, folder_name, cached_folder_id).await
}

pub async fn find_sync_file(client: &reqwest::Client, access_token: &str, folder_id: &str) -> Result<Option<String>, String> {
    find_sync_file_with_base(client, DRIVE_API_BASE, access_token, folder_id).await
}

pub async fn download_file(client: &reqwest::Client, access_token: &str, file_id: &str) -> Result<String, String> {
    download_file_with_base(client, DRIVE_API_BASE, access_token, file_id).await
}

pub async fn upload_sync_file(
    client: &reqwest::Client,
    access_token: &str,
    folder_id: &str,
    existing_file_id: Option<&str>,
    json_body: &str,
) -> Result<String, String> {
    upload_sync_file_with_base(client, DRIVE_API_BASE, access_token, folder_id, existing_file_id, json_body).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_name_sanitization_and_query_escaping_work() {
        assert_eq!(sanitize_folder_name(""), DEFAULT_GDRIVE_FOLDER);
        assert_eq!(sanitize_folder_name("   "), DEFAULT_GDRIVE_FOLDER);
        assert_eq!(sanitize_folder_name("  My Music Cloud  "), "My Music Cloud");
        assert_eq!(sanitize_folder_name("Music/Backup\\2026"), "Music-Backup-2026");
        assert_eq!(escape_drive_query("O'Neill \\ Mix"), "O\\'Neill \\\\ Mix");
    }

    #[test]
    fn pkce_auth_url_and_callback_parser_use_drive_file_scope_only() {
        let (verifier, challenge) = generate_pkce_pair();
        assert!(verifier.len() >= 43 && verifier.len() <= 128);
        assert!(!challenge.contains('+') && !challenge.contains('/') && !challenge.contains('='));

        let url = build_auth_url("12345.apps.googleusercontent.com", "http://127.0.0.1:54321/callback", "st-1", &challenge);
        assert!(url.contains("drive.file"));
        assert!(!url.contains("userinfo.email"));
        assert!(!url.contains("auth%2Fdrive&"));
        assert!(url.contains("code_challenge_method=S256"));
        assert!(url.contains("access_type=offline"));

        let parsed = parse_oauth_callback("GET /callback?code=4%2F0AfJohX&state=st-1 HTTP/1.1").unwrap();
        assert_eq!(parsed.0.as_deref(), Some("4/0AfJohX"));
        assert_eq!(parsed.1.as_deref(), Some("st-1"));
        assert_eq!(parsed.2, None);

        let disabled_body = r#"{"error":{"code":403,"message":"Google Drive API has not been used in project 12345 before or it is disabled.","errors":[{"reason":"accessNotConfigured"}]}}"#;
        let msg_disabled = format_drive_api_error(403, disabled_body, "Lookup failed");
        assert!(msg_disabled.to_ascii_lowercase().contains("disabled"), "got: {msg_disabled}");

        let scope_body = r#"{"error":{"code":403,"message":"Request had insufficient authentication scopes.","errors":[{"reason":"insufficientPermissions"}]}}"#;
        let msg_scope = format_drive_api_error(403, scope_body, "Lookup failed");
        assert!(msg_scope.to_ascii_lowercase().contains("permission"), "got: {msg_scope}");
    }

    #[tokio::test]
    async fn drive_v3_creates_custom_user_named_folder_and_uploads_json_directly() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let captured = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
        let cap_srv = Arc::clone(&captured);

        let srv = tokio::spawn(async move {
            for step in 0..5 {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut buf = vec![0u8; 32_768];
                let n = stream.read(&mut buf).await.unwrap();
                let req = String::from_utf8_lossy(&buf[..n]).into_owned();
                let first = req.lines().next().unwrap_or("").to_string();
                cap_srv.lock().unwrap().push((first, req));

                let body = match step {
                    0 => r#"{"files":[]}"#,
                    1 => r#"{"id":"fld_77","name":"MyMusicCloud","trashed":false,"mimeType":"application/vnd.google-apps.folder"}"#,
                    2 => r#"{"files":[]}"#,
                    3 => r#"{"id":"file_88","name":"music-player-sync.json"}"#,
                    _ => r#"{"id":"file_88"}"#,
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(resp.as_bytes()).await.unwrap();
            }
        });

        let client = reqwest::Client::new();
        let base = format!("http://{addr}");
        let folder_id = ensure_folder_with_base(&client, &base, "ya29.test", "MyMusicCloud", "").await.unwrap();
        assert_eq!(folder_id, "fld_77");

        let existing = find_sync_file_with_base(&client, &base, "ya29.test", &folder_id).await.unwrap();
        assert!(existing.is_none());

        let created_id = upload_sync_file_with_base(&client, &base, "ya29.test", &folder_id, None, r#"{"version":1}"#).await.unwrap();
        assert_eq!(created_id, "file_88");

        let updated_id = upload_sync_file_with_base(&client, &base, "ya29.test", &folder_id, Some(&created_id), r#"{"version":1,"updated":true}"#).await.unwrap();
        assert_eq!(updated_id, "file_88");

        srv.await.unwrap();
        let calls = captured.lock().unwrap();
        assert!(calls[1].1.contains("\"MyMusicCloud\""));
        assert!(calls[3].1.contains("\"parents\":[\"fld_77\"]"));
        assert!(calls[4].0.starts_with("PATCH /upload/drive/v3/files/file_88"));
    }

    #[test]
    fn oauth_refresh_error_parser_classifies_invalid_grant_and_invalid_client() {
        let grant_msg = parse_oauth_refresh_error(400, r#"{"error":"invalid_grant","error_description":"Token has been expired or revoked."}"#);
        assert!(is_session_expired_error(&grant_msg), "got: {grant_msg}");

        let client_msg = parse_oauth_refresh_error(401, r#"{"error":"invalid_client"}"#);
        assert!(client_msg.contains("OAuth"), "got: {client_msg}");

        let srv_msg = parse_oauth_refresh_error(503, "Service Unavailable");
        assert!(srv_msg.contains("503"), "got: {srv_msg}");
        assert!(!is_session_expired_error(&srv_msg), "got: {srv_msg}");
    }
}
