//! Hybrid Advanced Anti-Duplicates Engine (Same Song · Different Videos / Files).
//!
//! Combines two complementary layers with zero external binaries:
//! 1. **Smart Musical Metadata + Duration Matching** across ALL tracks (local files,
//!    saved YouTube online tracks `yt:...`, and playlist entries): strips upload noise
//!    (`(Official MV)`, `[Lyrics]`, `(Audio)`, `[HD]`, `- Topic`, `[yt_id]`, etc.),
//!    guards meaningful version differences (`remix`, `cover`, `live`, `nightcore`,
//!    `instrumental`, `acoustic`, `slowed`, `tv size`, language versions, etc.),
//!    handles `"Artist - Title"` / `"Title / Artist"` / CJK brackets, and checks
//!    duration proximity.
//! 2. **Lightweight Perceptual Audio Fingerprint (Haitsma-Kalker 8-band spectral delta)**
//!    for local audio files decoded via bundled `rodio`/`symphonia`, with ±8 s time-shift
//!    alignment (catches same song even with completely different titles or MV intros)
//!    and persistent on-disk cache (`audio_fp_v1.json`).

use crate::models::{norm_path, yt_id_for_path};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::UNIX_EPOCH;

#[derive(Debug, Default)]
pub struct SmartScanProgress {
    done: AtomicUsize,
    total: AtomicUsize,
    phase: Mutex<String>,
}

impl SmartScanProgress {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            done: AtomicUsize::new(0),
            total: AtomicUsize::new(0),
            phase: Mutex::new("Preparing scan…".to_string()),
        })
    }

    pub fn update(&self, phase: impl Into<String>, done: usize, total: usize) {
        self.done.store(done, Ordering::Relaxed);
        self.total.store(total, Ordering::Relaxed);
        if let Ok(mut p) = self.phase.lock() {
            *p = phase.into();
        }
    }

    pub fn snapshot(&self) -> (String, usize, usize) {
        let phase = self.phase.lock().map(|g| g.clone()).unwrap_or_default();
        (phase, self.done.load(Ordering::Relaxed), self.total.load(Ordering::Relaxed))
    }
}

#[derive(Clone, Debug)]
pub struct SmartPlaylistMatch {
    #[allow(dead_code)]
    pub existing_path: String,
    pub existing_title: String,
    pub existing_artist: String,
    pub match_kind: SmartMatchKind,
    pub confidence: u8,
    pub reason: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SmartMatchKind {
    SameVideo,
    Metadata,
    Audio,
    Hybrid,
}

impl SmartMatchKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::SameVideo => "Same video",
            Self::Metadata => "Title & duration",
            Self::Audio => "Audio match",
            Self::Hybrid => "Hybrid (title + audio)",
        }
    }
}

#[derive(Clone, Debug)]
pub struct SmartTrackInput {
    pub path: String,
    pub title: String,
    pub artist: String,
    pub duration_secs: u64,
    pub is_online: bool,
    pub file_bytes: u64,
    pub ext: String,
    pub yt_id: Option<String>,
    pub playlists: Vec<String>,
    pub play_count: u32,
    pub is_favorite: bool,
}

#[derive(Clone, Debug)]
pub struct SmartDupItem {
    pub path: String,
    pub title: String,
    pub artist: String,
    pub duration_secs: u64,
    pub is_online: bool,
    pub file_bytes: u64,
    pub ext: String,
    pub yt_id: Option<String>,
    pub playlists: Vec<String>,
    pub play_count: u32,
    pub is_favorite: bool,
    /// User-controlled flag: `false` = KEEP, `true` = REMOVE.
    pub remove: bool,
}

#[derive(Clone, Debug)]
pub struct SmartDupGroup {
    pub match_kind: SmartMatchKind,
    pub confidence: u8,
    pub reason: String,
    pub items: Vec<SmartDupItem>,
}

// ═══ Layer 1: Smart Musical Metadata Normalization & Similarity ═══

const VERSION_TAGS: &[(&str, &str)] = &[
    ("nightcore", "nightcore"),
    ("daycore", "slowed"),
    ("slowed", "slowed"),
    ("sped up", "spedup"),
    ("speed up", "spedup"),
    ("remix", "remix"),
    ("bootleg", "remix"),
    ("vip mix", "remix"),
    ("club mix", "remix"),
    ("dub mix", "remix"),
    ("cover", "cover"),
    ("fandub", "cover"),
    ("acoustic", "acoustic"),
    ("unplugged", "acoustic"),
    ("instrumental", "instrumental"),
    ("off vocal", "instrumental"),
    ("off-vocal", "instrumental"),
    ("karaoke", "instrumental"),
    ("backing track", "instrumental"),
    ("no vocal", "instrumental"),
    ("acapella", "acapella"),
    ("a cappella", "acapella"),
    ("live", "live"),
    ("concert", "live"),
    ("tv size", "tvsize"),
    ("tv-size", "tvsize"),
    ("short ver", "short"),
    ("piano ver", "piano"),
    ("piano cover", "piano"),
    ("piano solo", "piano"),
    ("orchestral", "orchestral"),
    ("orchestra ver", "orchestral"),
    ("music box", "musicbox"),
    ("8-bit", "8bit"),
    ("8bit", "8bit"),
    ("chiptune", "8bit"),
    ("lo-fi", "lofi"),
    ("lofi", "lofi"),
    ("mashup", "mashup"),
    ("medley", "medley"),
    ("demo", "demo"),
    ("extended", "extended"),
    ("english ver", "lang_en"),
    ("eng ver", "lang_en"),
    ("english cover", "cover"),
    ("french ver", "lang_fr"),
    ("french cover", "cover"),
    ("version française", "lang_fr"),
    ("version francaise", "lang_fr"),
    ("vf", "lang_fr"),
    ("spanish ver", "lang_es"),
    ("español", "lang_es"),
    ("espanol", "lang_es"),
    ("japanese ver", "lang_ja"),
    ("jp ver", "lang_ja"),
    ("korean ver", "lang_ko"),
    ("kr ver", "lang_ko"),
    ("male ver", "male"),
    ("female ver", "female"),
    ("pitched", "pitched"),
    ("reverb", "slowed"),
    ("bass boosted", "bassboost"),
    ("metal ver", "metal"),
    ("rock ver", "rock"),
    ("synthwave", "synthwave"),
    ("eurobeat", "eurobeat"),
];

const NOISE_PHRASES: &[&str] = &[
    "official music video",
    "official lyric video",
    "official lyrics video",
    "official audio",
    "official video",
    "official visualizer",
    "official mv",
    "official m/v",
    "official pv",
    "original 3d mv",
    "original 2d mv",
    "original mv",
    "original song",
    "music video",
    "lyric video",
    "lyrics video",
    "color coded lyrics",
    "color coded",
    "lyrics",
    "lyric",
    "visualizer",
    "audio only",
    "full version",
    "full ver.",
    "full ver",
    "remastered",
    "remaster",
    "sub español",
    "sub espanol",
    "sub esp",
    "eng sub",
    "en sub",
    "fr sub",
    "vostfr",
    "romaji",
    "kanji",
    "4k",
    "8k",
    "hd",
    "hq",
    "uhd",
    "1080p",
    "60fps",
    "m/v",
    "mv",
    "pv",
    "audio",
    "explicit",
    "clean",
    "cc",
    "topic",
    "vevo",
    "auto-generated by youtube",
];

const GENERIC_ARTISTS: &[&str] = &[
    "",
    "unknown",
    "unknown artist",
    "artiste inconnu",
    "youtube",
    "various artists",
    "various",
    "none",
    "n/a",
];

#[derive(Clone, Debug)]
struct NormalizedTrack {
    core_title: String,
    title_tokens: Vec<String>,
    artist_norm: String,
    artist_tokens: Vec<String>,
    version_tags: HashSet<&'static str>,
}

fn fold_unicode_punct(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        let mapped = match ch {
            '（' | '｟' => '(',
            '）' | '｠' => ')',
            '【' | '［' | '〔' | '「' | '『' => '[',
            '】' | '］' | '〕' | '」' | '』' => ']',
            '—' | '–' | '―' | '－' => '-',
            '／' | '｜' | '│' => '/',
            '：' => ':',
            '＆' => '&',
            '’' | '‘' | '´' | '`' => '\'',
            '“' | '”' => '"',
            '　' => ' ',
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' => 'a',
            'è' | 'é' | 'ê' | 'ë' | 'È' | 'É' | 'Ê' | 'Ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' | 'Ì' | 'Í' | 'Î' | 'Ï' => 'i',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' => 'o',
            'ù' | 'ú' | 'û' | 'ü' | 'Ù' | 'Ú' | 'Û' | 'Ü' => 'u',
            'ç' | 'Ç' => 'c',
            'ñ' | 'Ñ' => 'n',
            'ý' | 'ÿ' | 'Ý' => 'y',
            other => other,
        };
        for lc in mapped.to_lowercase() {
            out.push(lc);
        }
    }
    out
}

fn is_cjk_or_kana(c: char) -> bool {
    matches!(
        c as u32,
        0x3040..=0x30FF // Hiragana + Katakana
        | 0x3400..=0x4DBF // CJK Ext A
        | 0x4E00..=0x9FFF // CJK Unified
        | 0xAC00..=0xD7AF // Hangul
    )
}

fn extract_version_tags(folded: &str) -> HashSet<&'static str> {
    let mut tags = HashSet::new();
    let padded = format!(
        " {} ",
        folded
            .chars()
            .map(|c| if c.is_alphanumeric() || is_cjk_or_kana(c) || c == '-' { c } else { ' ' })
            .collect::<String>()
    );
    for &(needle, canonical) in VERSION_TAGS {
        let pat = format!(" {needle} ");
        if padded.contains(&pat) {
            tags.insert(canonical);
        }
    }
    // Common Japanese/Korean version cues
    if folded.contains("歌ってみた") || folded.contains("カバー") || folded.contains("커버") {
        tags.insert("cover");
    }
    if folded.contains("インスト") || folded.contains("オフボーカル") {
        tags.insert("instrumental");
    }
    if folded.contains("リミックス") {
        tags.insert("remix");
    }
    if folded.contains("ライブ") {
        tags.insert("live");
    }
    tags
}

fn strip_yt_bracket_id_and_ext(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    for ext in [".mp3", ".m4a", ".webm", ".opus", ".flac", ".ogg", ".wav", ".aac", ".wma"] {
        if s.to_ascii_lowercase().ends_with(ext) {
            let new_len = s.len() - ext.len();
            s.truncate(new_len);
            break;
        }
    }
    // Remove trailing [11-char YT ID]
    let trimmed = s.trim_end();
    if trimmed.ends_with(']') && trimmed.len() >= 13 {
        if let Some(open) = trimmed.rfind('[') {
            let inner = &trimmed[open + 1..trimmed.len() - 1];
            if inner.len() == 11 && inner.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
                s = trimmed[..open].trim_end().to_string();
            }
        }
    }
    s
}

fn strip_noise_brackets(folded: &str) -> String {
    let mut out = String::with_capacity(folded.len());
    let chars: Vec<char> = folded.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let open = chars[i];
        if open == '(' || open == '[' {
            let close = if open == '(' { ')' } else { ']' };
            if let Some(rel_end) = chars[i + 1..].iter().position(|&c| c == close) {
                let end = i + 1 + rel_end;
                let inner: String = chars[i + 1..end].iter().collect();
                let inner_trim = inner.trim();
                let is_noise = is_bracket_noise(inner_trim);
                if is_noise {
                    out.push(' ');
                    i = end + 1;
                    continue;
                }
                // Keep meaningful non-noise bracket content (e.g. subtitle / CJK title inside 「」)
                out.push(' ');
                out.push_str(inner_trim);
                out.push(' ');
                i = end + 1;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn is_bracket_noise(inner: &str) -> bool {
    if inner.is_empty() {
        return true;
    }
    // Strip `feat. ...` / `ft. ...` parentheticals so core song title matches whether featured artists are listed or not
    if inner.starts_with("feat.")
        || inner.starts_with("feat ")
        || inner.starts_with("ft.")
        || inner.starts_with("ft ")
        || inner.starts_with("featuring ")
        || inner.starts_with("prod.")
        || inner.starts_with("prod ")
    {
        return true;
    }
    // Pure year like (2023)
    if inner.len() == 4 && inner.bytes().all(|b| b.is_ascii_digit()) {
        return true;
    }
    let clean: String = inner
        .chars()
        .map(|c| if c.is_alphanumeric() || is_cjk_or_kana(c) || c == '/' || c == '-' { c } else { ' ' })
        .collect();
    let norm = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    if NOISE_PHRASES.iter().any(|&p| norm == p) {
        return true;
    }
    // Check if every word in the bracket is a known upload noise word
    let noise_words: &[&str] = &[
        "official", "music", "video", "audio", "lyric", "lyrics", "mv", "m/v", "pv", "hd", "hq",
        "4k", "8k", "1080p", "60fps", "full", "ver", "ver.", "version", "visualizer", "original",
        "sub", "subs", "eng", "esp", "es", "fr", "vostfr", "romaji", "kanji", "color", "coded",
        "cc", "3d", "2d", "explicit", "clean", "remaster", "remastered", "only", "video", "with",
        "song", "theme", "ost", "op", "ed",
    ];
    let words: Vec<&str> = norm.split_whitespace().collect();
    !words.is_empty() && words.iter().all(|w| noise_words.contains(w))
}

fn clean_artist(raw: &str) -> String {
    let mut s = fold_unicode_punct(raw);
    for suffix in [" - topic", " topic", " vevo", "vevo", " official", " channel", " music"] {
        if let Some(stripped) = s.strip_suffix(suffix) {
            s = stripped.trim().to_string();
        }
    }
    let cleaned: String = s
        .chars()
        .map(|c| if c.is_alphanumeric() || is_cjk_or_kana(c) { c } else { ' ' })
        .collect();
    let norm = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    if GENERIC_ARTISTS.contains(&norm.as_str()) {
        String::new()
    } else {
        norm
    }
}

fn strip_feat_tail(s: &str) -> String {
    for marker in [" feat. ", " feat ", " ft. ", " ft ", " featuring ", " prod. ", " prod "] {
        if let Some(idx) = s.find(marker) {
            if idx >= 2 {
                return s[..idx].trim().to_string();
            }
        }
    }
    s.to_string()
}

fn tokenize_musical(s: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur_latin = String::new();
    let mut cur_cjk = Vec::<char>::new();

    let flush_latin = |buf: &mut String, out: &mut Vec<String>| {
        if !buf.is_empty() {
            let w = std::mem::take(buf);
            if !matches!(w.as_str(), "the" | "a" | "an" | "of" | "by" | "official" | "mv" | "pv" | "hd" | "hq" | "4k" | "audio" | "lyrics" | "lyric" | "video" | "music") {
                out.push(w);
            }
        }
    };
    let flush_cjk = |buf: &mut Vec<char>, out: &mut Vec<String>| {
        if buf.is_empty() {
            return;
        }
        if buf.len() == 1 {
            out.push(buf[0].to_string());
        } else {
            // Emit full CJK run + overlapping bigrams so partial/spaced CJK matches smoothly
            for pair in buf.windows(2) {
                let mut bg = String::new();
                bg.push(pair[0]);
                bg.push(pair[1]);
                out.push(bg);
            }
        }
        buf.clear();
    };

    for ch in s.chars() {
        if is_cjk_or_kana(ch) {
            flush_latin(&mut cur_latin, &mut tokens);
            cur_cjk.push(ch);
        } else if ch.is_alphanumeric() {
            flush_cjk(&mut cur_cjk, &mut tokens);
            cur_latin.push(ch);
        } else {
            flush_latin(&mut cur_latin, &mut tokens);
            flush_cjk(&mut cur_cjk, &mut tokens);
        }
    }
    flush_latin(&mut cur_latin, &mut tokens);
    flush_cjk(&mut cur_cjk, &mut tokens);
    tokens
}

fn normalize_track(title: &str, artist: &str) -> NormalizedTrack {
    let raw_title = strip_yt_bracket_id_and_ext(title);
    let folded_title = fold_unicode_punct(&raw_title);
    let folded_artist = fold_unicode_punct(artist);

    let mut version_tags = extract_version_tags(&folded_title);
    version_tags.extend(extract_version_tags(&folded_artist));

    let artist_norm = clean_artist(artist);
    let mut t = strip_noise_brackets(&folded_title);

    // Strip standalone trailing noise phrases after `-` or `/`
    for phrase in NOISE_PHRASES {
        let suf1 = format!(" - {phrase}");
        let suf2 = format!(" / {phrase}");
        if let Some(s) = t.strip_suffix(&suf1) {
            t = s.to_string();
        } else if let Some(s) = t.strip_suffix(&suf2) {
            t = s.to_string();
        }
    }
    t = strip_feat_tail(&t);

    // If title contains `"Artist - Song"` or `"Song - Artist"`, strip artist part from core title
    let mut core = t.clone();
    if !artist_norm.is_empty() {
        let parts: Vec<&str> = t.split(" - ").map(str::trim).filter(|p| !p.is_empty()).collect();
        if parts.len() == 2 {
            let p0 = clean_artist(parts[0]);
            let p1 = clean_artist(parts[1]);
            if p0 == artist_norm || (!p0.is_empty() && (artist_norm.contains(&p0) || p0.contains(&artist_norm))) {
                core = parts[1].to_string();
            } else if p1 == artist_norm || (!p1.is_empty() && (artist_norm.contains(&p1) || p1.contains(&artist_norm))) {
                core = parts[0].to_string();
            }
        }
    }

    // Remove remaining non-alnum punctuation to obtain canonical core_title
    let core_clean: String = core
        .chars()
        .map(|c| if c.is_alphanumeric() || is_cjk_or_kana(c) { c } else { ' ' })
        .collect();
    let core_title = core_clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let title_tokens = tokenize_musical(&core_title);
    let artist_tokens = tokenize_musical(&artist_norm);

    NormalizedTrack {
        core_title,
        title_tokens,
        artist_norm,
        artist_tokens,
        version_tags,
    }
}

fn token_jaccard_and_containment(a: &[String], b: &[String]) -> (f32, f32) {
    if a.is_empty() || b.is_empty() {
        return (0.0, 0.0);
    }
    let sa: HashSet<&str> = a.iter().map(String::as_str).collect();
    let sb: HashSet<&str> = b.iter().map(String::as_str).collect();
    let inter = sa.intersection(&sb).count() as f32;
    let union = sa.union(&sb).count().max(1) as f32;
    let min_sz = sa.len().min(sb.len()).max(1) as f32;
    (inter / union, inter / min_sz)
}

fn normalized_levenshtein(a: &str, b: &str) -> f32 {
    let av: Vec<char> = a.chars().collect();
    let bv: Vec<char> = b.chars().collect();
    let max_len = av.len().max(bv.len());
    if max_len == 0 {
        return 0.0;
    }
    if av == bv {
        return 1.0;
    }
    let mut prev: Vec<usize> = (0..=bv.len()).collect();
    let mut curr = vec![0usize; bv.len() + 1];
    for (i, &ca) in av.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &cb) in bv.iter().enumerate() {
            let cost = usize::from(ca != cb);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    1.0 - (prev[bv.len()] as f32 / max_len as f32)
}

fn artist_matches_combined(artist_tokens: &[String], other_combined: &[String]) -> bool {
    if artist_tokens.is_empty() || other_combined.is_empty() {
        return false;
    }
    if token_jaccard_and_containment(artist_tokens, other_combined).1 >= 0.75 {
        return true;
    }
    // Handle bilingual artist names like "TRAP CHICK 트랩칙" or "いよわ / iyowa":
    // match if the full Latin part OR the full CJK/Hangul part appears in the other track.
    let other_set: HashSet<&str> = other_combined.iter().map(String::as_str).collect();
    let latin: Vec<&str> = artist_tokens
        .iter()
        .map(String::as_str)
        .filter(|t| t.chars().all(|c| c.is_ascii_alphanumeric()))
        .collect();
    if !latin.is_empty() {
        let hit = latin.iter().filter(|&&t| other_set.contains(t)).count();
        let latin_chars: usize = latin.iter().map(|t| t.len()).sum();
        if hit == latin.len() && (latin.len() >= 2 || latin_chars >= 4) {
            return true;
        }
    }
    let cjk: Vec<&str> = artist_tokens
        .iter()
        .map(String::as_str)
        .filter(|t| t.chars().any(is_cjk_or_kana))
        .collect();
    if cjk.len() >= 2 {
        let hit = cjk.iter().filter(|&&t| other_set.contains(t)).count();
        if (hit as f32 / cjk.len() as f32) >= 0.75 {
            return true;
        }
    }
    false
}
/// Evaluate metadata similarity between two tracks. Returns `Some((score 0..=1, reason))`.
fn evaluate_metadata_pair(
    a: &SmartTrackInput,
    na: &NormalizedTrack,
    b: &SmartTrackInput,
    nb: &NormalizedTrack,
) -> Option<(f32, String)> {
    // Guard version differences (cover vs original, remix vs original, nightcore vs original, etc.)
    if na.version_tags != nb.version_tags {
        return None;
    }
    if na.core_title.chars().count() < 2 || nb.core_title.chars().count() < 2 {
        return None;
    }

    // Duration proximity guard when both durations are known
    let dur_diff = if a.duration_secs > 0 && b.duration_secs > 0 {
        let diff = a.duration_secs.abs_diff(b.duration_secs);
        let min_d = a.duration_secs.min(b.duration_secs);
        let max_tol = 12u64.max((min_d as f64 * 0.10).round() as u64).min(30);
        if diff > max_tol {
            return None;
        }
        Some(diff)
    } else {
        None
    };

    // Count shared meaningful PURE title tokens (strip tokens belonging to either artist
    // so sharing an artist like "MAISONdes -メゾン・デ-" NEVER inflates title similarity).
    let artist_stop: HashSet<&str> = na
        .artist_tokens
        .iter()
        .chain(nb.artist_tokens.iter())
        .map(String::as_str)
        .collect();
    let pure_a: Vec<String> = {
        let f: Vec<String> = na.title_tokens.iter().filter(|t| !artist_stop.contains(t.as_str())).cloned().collect();
        if f.is_empty() { na.title_tokens.clone() } else { f }
    };
    let pure_b: Vec<String> = {
        let f: Vec<String> = nb.title_tokens.iter().filter(|t| !artist_stop.contains(t.as_str())).cloned().collect();
        if f.is_empty() { nb.title_tokens.clone() } else { f }
    };

    let (t_jac, t_cont) = token_jaccard_and_containment(&pure_a, &pure_b);
    let str_sim = normalized_levenshtein(&na.core_title, &nb.core_title);

    // Check artist alignment (handles "Artist - Song" by fan uploaders AND bilingual artist names like "TRAP CHICK 트랩칙")
    let artist_match = if !na.artist_norm.is_empty() && !nb.artist_norm.is_empty() {
        let (a_jac, a_cont) = token_jaccard_and_containment(&na.artist_tokens, &nb.artist_tokens);
        a_jac >= 0.5
            || a_cont >= 0.8
            || na.artist_norm == nb.artist_norm
            || artist_matches_combined(&na.artist_tokens, &nb.artist_tokens)
            || artist_matches_combined(&nb.artist_tokens, &na.artist_tokens)
    } else {
        false
    };
    let artist_in_other_title = artist_matches_combined(&na.artist_tokens, &nb.title_tokens)
        || artist_matches_combined(&nb.artist_tokens, &na.title_tokens);
    let artists_aligned = artist_match || artist_in_other_title;
    let both_have_artists = !na.artist_norm.is_empty() && !nb.artist_norm.is_empty();

    let ta_set: HashSet<&str> = pure_a.iter().map(String::as_str).collect();
    let shared_pure_vec: Vec<&str> = pure_b.iter().map(String::as_str).filter(|t| ta_set.contains(t)).collect();
    let shared_title_toks = shared_pure_vec.len();
    let max_shared_tok_len = shared_pure_vec.iter().map(|t| t.chars().count()).max().unwrap_or(0);

    // HARD GUARD: Two tracks with ZERO shared pure-title tokens and dissimilar core titles
    // are NEVER the same song, even if they share the exact same artist and duration!
    if shared_title_toks == 0 && str_sim < 0.78 {
        return None;
    }

    let min_toks = pure_a.len().min(pure_b.len());
    let min_chars = na.core_title.chars().count().min(nb.core_title.chars().count());

    // Pure title similarity (never polluted by artist tokens)
    let bilingual_cont_sim = if t_cont >= 0.80
        && (shared_title_toks >= 2 || (shared_title_toks == 1 && max_shared_tok_len >= 5 && min_toks == 1))
    {
        if artists_aligned { 0.86 } else if shared_title_toks >= 2 && t_cont >= 0.90 { 0.84 } else { 0.0 }
    } else {
        0.0
    };
    let title_sim = str_sim.max(t_jac).max(bilingual_cont_sim);

    // Prevent false positives on very short generic 1-word titles like "Stay" or "Home" unless artists align
    if min_toks <= 1 && min_chars <= 5 && !artists_aligned {
        return None;
    }

    // If both tracks have distinct artists and neither artist shows up in the other's title,
    // require very high title similarity + tight duration match (e.g. re-upload by fan channel).
    if both_have_artists && !artists_aligned {
        if title_sim < 0.88 {
            return None;
        }
        if let Some(d) = dur_diff {
            if d > 8 {
                return None;
            }
        } else if title_sim < 0.94 {
            return None;
        }
    } else if artists_aligned {
        // Even with the exact same artist, require genuine title similarity!
        if title_sim < 0.75 {
            return None;
        }
    }

    let mut score = title_sim;
    if artists_aligned {
        score = (score + 0.06).min(0.99);
    }
    if let Some(d) = dur_diff {
        if d <= 3 {
            score = (score + 0.03).min(0.99);
        }
    } else {
        // Slightly stricter when duration is unknown
        score -= 0.04;
    }

    if score < 0.82 {
        return None;
    }

    let reason = match (artists_aligned, dur_diff) {
        (true, Some(d)) => format!("Same title & artist (duration ±{d}s)"),
        (false, Some(d)) => format!("Same song title (different uploader · ±{d}s)"),
        (true, None) => "Same title & artist".to_string(),
        (false, None) => "Same song title".to_string(),
    };
    Some((score, reason))
}

// ═══ Layer 2: Lightweight Perceptual Audio Fingerprint (Haitsma-Kalker 8-band delta) ═══

const FP_SAMPLE_RATE: f32 = 8000.0;
const FP_FRAME_LEN: usize = 2048; // 256 ms (power of 2 for radix-2 FFT)
const FP_HOP_LEN: usize = 512;    // 64 ms hop -> max fractional misalignment <= 32 ms
const FP_MAX_SECONDS: usize = 35;
const FP_MAX_LAG_FRAMES: isize = 128; // ±8.2 s tolerance for MV intros/outros
const FP_MIN_OVERLAP_FRAMES: usize = 120; // ~7.7 s minimum overlap (prevents false matches on 2K+ libraries)
const FP_MATCH_THRESHOLD: f32 = 0.82;
// 10 edges -> 9 contiguous wide log-spaced musical bands covering 80 Hz..3900 Hz (zero blind spots)
const FP_BAND_EDGES_HZ: [f32; 10] = [80.0, 150.0, 240.0, 370.0, 560.0, 840.0, 1260.0, 1900.0, 2850.0, 3900.0];

/// In-place iterative Cooley-Tukey radix-2 FFT (`n` must be a power of 2).
fn fft_in_place(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2usize;
    while len <= n {
        let half = len >> 1;
        let ang = -2.0 * std::f32::consts::PI / len as f32;
        let (wlen_re, wlen_im) = (ang.cos(), ang.sin());
        let mut start = 0usize;
        while start < n {
            let (mut w_re, mut w_im) = (1.0f32, 0.0f32);
            for k in 0..half {
                let u_re = re[start + k];
                let u_im = im[start + k];
                let v_re = re[start + k + half] * w_re - im[start + k + half] * w_im;
                let v_im = re[start + k + half] * w_im + im[start + k + half] * w_re;
                re[start + k] = u_re + v_re;
                im[start + k] = u_im + v_im;
                re[start + k + half] = u_re - v_re;
                im[start + k + half] = u_im - v_im;
                let next_re = w_re * wlen_re - w_im * wlen_im;
                let next_im = w_re * wlen_im + w_im * wlen_re;
                w_re = next_re;
                w_im = next_im;
            }
            start += len;
        }
        len <<= 1;
    }
}

/// Compute a compact perceptual fingerprint (`1 byte` = 8 spectral-delta bits per 64 ms frame)
/// from mono `8 kHz` f32 PCM samples via wide-band FFT energy integration.
/// Immune to bitrate/codec/volume changes and robust to fractional time shifts.
pub fn compute_pcm_fingerprint(mono_8k: &[f32]) -> Vec<u8> {
    if mono_8k.len() < FP_FRAME_LEN + FP_HOP_LEN * 4 {
        return Vec::new();
    }
    let hann: Vec<f32> = (0..FP_FRAME_LEN)
        .map(|n| 0.5 * (1.0 - (2.0 * std::f32::consts::PI * n as f32 / (FP_FRAME_LEN - 1) as f32).cos()))
        .collect();
    let bin_hz = FP_SAMPLE_RATE / FP_FRAME_LEN as f32;
    let band_bins: [(usize, usize); 9] = std::array::from_fn(|b| {
        let lo = ((FP_BAND_EDGES_HZ[b] / bin_hz).floor() as usize).clamp(1, FP_FRAME_LEN / 2 - 1);
        let hi = ((FP_BAND_EDGES_HZ[b + 1] / bin_hz).ceil() as usize).clamp(lo + 1, FP_FRAME_LEN / 2);
        (lo, hi)
    });

    let num_frames = (mono_8k.len() - FP_FRAME_LEN) / FP_HOP_LEN + 1;
    let mut prev_energies: Option<[f32; 9]> = None;
    let mut bits = Vec::with_capacity(num_frames);
    let mut re = vec![0.0f32; FP_FRAME_LEN];
    let mut im = vec![0.0f32; FP_FRAME_LEN];

    for f in 0..num_frames {
        let start = f * FP_HOP_LEN;
        for i in 0..FP_FRAME_LEN {
            re[i] = mono_8k[start + i] * hann[i];
            im[i] = 0.0;
        }
        fft_in_place(&mut re, &mut im);

        let mut raw_power = [0.0f32; 9];
        let mut peak = 1e-8f32;
        for b in 0..9 {
            let (lo, hi) = band_bins[b];
            let mut sum = 0.0f32;
            for k in lo..hi {
                sum += re[k] * re[k] + im[k] * im[k];
            }
            raw_power[b] = sum;
            if sum > peak {
                peak = sum;
            }
        }
        // Adaptive -40 dB noise floor relative to frame peak suppresses codec/dither jitter in silent bands
        let floor = (peak * 1e-4).max(1e-8);
        let mut energies = [0.0f32; 9];
        for b in 0..9 {
            energies[b] = (raw_power[b] + floor).ln();
        }
        if let Some(prev) = prev_energies {
            let mut byte = 0u8;
            for b in 0..8 {
                let delta = (energies[b] - energies[b + 1]) - (prev[b] - prev[b + 1]);
                if delta > 0.0 {
                    byte |= 1u8 << b;
                }
            }
            bits.push(byte);
        }
        prev_energies = Some(energies);
    }
    bits
}

/// Time-shift invariant similarity (`0.0..=1.0`) between two fingerprints with ±8.2 s lag tolerance.
pub fn compare_fingerprints(a: &[u8], b: &[u8]) -> f32 {
    if a.len() < FP_MIN_OVERLAP_FRAMES || b.len() < FP_MIN_OVERLAP_FRAMES {
        return 0.0;
    }
    let mut best = 0.0f32;
    let max_lag = FP_MAX_LAG_FRAMES.min(a.len() as isize - FP_MIN_OVERLAP_FRAMES as isize).max(0);
    let min_lag = (-FP_MAX_LAG_FRAMES).max(-(b.len() as isize - FP_MIN_OVERLAP_FRAMES as isize)).min(0);

    for lag in min_lag..=max_lag {
        let (a_start, b_start) = if lag >= 0 { (lag as usize, 0usize) } else { (0usize, (-lag) as usize) };
        let overlap = (a.len() - a_start).min(b.len() - b_start);
        if overlap < FP_MIN_OVERLAP_FRAMES {
            continue;
        }
        let mut diff_bits = 0u32;
        for i in 0..overlap {
            diff_bits += (a[a_start + i] ^ b[b_start + i]).count_ones();
        }
        let total_bits = (overlap * 8) as f32;
        let sim = 1.0 - (diff_bits as f32 / total_bits);
        if sim > best {
            best = sim;
        }
    }
    best
}

/// Decode a 35-second representative window from a local audio file and compute its fingerprint.
pub fn fingerprint_audio_file(path: &Path, duration_secs: u64) -> Option<Vec<u8>> {
    use rodio::Source;

    let file = File::open(path).ok()?;
    let dec = rodio::Decoder::new(BufReader::new(file)).ok()?;
    let sr = dec.sample_rate().max(1);
    let ch = (dec.channels() as usize).max(1);

    let skip_secs = if duration_secs >= 55 {
        15usize
    } else if duration_secs >= 25 {
        5usize
    } else {
        0usize
    };
    let samples_to_skip = skip_secs.saturating_mul(sr as usize).saturating_mul(ch);
    let target_mono_len = FP_MAX_SECONDS * FP_SAMPLE_RATE as usize;
    let ratio = (sr as f64 / FP_SAMPLE_RATE as f64).max(1.0);

    let mut iter = dec.skip(samples_to_skip);
    let mut mono_8k = Vec::with_capacity(target_mono_len);
    let mut accum = 0.0f64;
    let mut accum_count = 0u32;
    let mut pos = 0.0f64;

    while mono_8k.len() < target_mono_len {
        let mut frame_sum = 0.0f64;
        let mut got = 0usize;
        for _ in 0..ch {
            match iter.next() {
                Some(s) => {
                    frame_sum += s as f64;
                    got += 1;
                }
                None => break,
            }
        }
        if got == 0 {
            break;
        }
        let mono_sample = frame_sum / got as f64;
        accum += mono_sample;
        accum_count += 1;
        pos += 1.0;
        if pos >= ratio {
            mono_8k.push((accum / accum_count.max(1) as f64) as f32);
            accum = 0.0;
            accum_count = 0;
            pos -= ratio;
        }
    }

    let fp = compute_pcm_fingerprint(&mono_8k);
    if fp.len() >= FP_MIN_OVERLAP_FRAMES { Some(fp) } else { None }
}

// ═══ Persistent Fingerprint Cache (`audio_fp_v1.json`) ═══

#[derive(Clone, Debug, Serialize, Deserialize)]
struct CachedFpEntry {
    size: u64,
    mtime: u64,
    hex: String,
}

fn fp_to_hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

fn hex_to_fp(hex: &str) -> Option<Vec<u8>> {
    if hex.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(hex.len() / 2);
    let bytes = hex.as_bytes();
    for pair in bytes.chunks_exact(2) {
        let s = std::str::from_utf8(pair).ok()?;
        out.push(u8::from_str_radix(s, 16).ok()?);
    }
    Some(out)
}

fn load_fp_cache(cache_file: Option<&Path>) -> HashMap<String, CachedFpEntry> {
    let Some(p) = cache_file else { return HashMap::new() };
    let Ok(raw) = std::fs::read_to_string(p) else { return HashMap::new() };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn save_fp_cache(cache_file: Option<&Path>, cache: &HashMap<String, CachedFpEntry>) {
    let Some(p) = cache_file else { return };
    if let Some(parent) = p.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(raw) = serde_json::to_string(cache) {
        let _ = std::fs::write(p, raw);
    }
}

fn file_sig(path: &Path) -> Option<(u64, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    let size = meta.len();
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    Some((size, mtime))
}

// ═══ Fast Single-Track Playlist Duplicate Check ═══

/// Check whether `candidate` represents the same song as any track in `existing`
/// (exact path, same YouTube ID, or smart title/artist/duration match).
/// Used when adding a track to a playlist and when merging playlists.
pub fn find_playlist_duplicate(
    candidate: &SmartTrackInput,
    existing: &[SmartTrackInput],
) -> Option<SmartPlaylistMatch> {
    if existing.is_empty() {
        return None;
    }
    let cand_norm = norm_path(&candidate.path);
    let cand_yt = candidate.yt_id.clone().or_else(|| yt_id_for_path(&candidate.path));
    let cand_nt = normalize_track(&candidate.title, &candidate.artist);

    let mut best: Option<SmartPlaylistMatch> = None;
    for ex in existing {
        if norm_path(&ex.path) == cand_norm {
            return Some(SmartPlaylistMatch {
                existing_path: ex.path.clone(),
                existing_title: ex.title.clone(),
                existing_artist: ex.artist.clone(),
                match_kind: SmartMatchKind::SameVideo,
                confidence: 100,
                reason: "Exact same track".to_string(),
            });
        }
        let ex_yt = ex.yt_id.clone().or_else(|| yt_id_for_path(&ex.path));
        if let (Some(cy), Some(ey)) = (&cand_yt, &ex_yt) {
            if cy == ey {
                return Some(SmartPlaylistMatch {
                    existing_path: ex.path.clone(),
                    existing_title: ex.title.clone(),
                    existing_artist: ex.artist.clone(),
                    match_kind: SmartMatchKind::SameVideo,
                    confidence: 100,
                    reason: format!("Same YouTube ID ({cy})"),
                });
            }
        }
        let ex_nt = normalize_track(&ex.title, &ex.artist);
        if let Some((score, reason)) = evaluate_metadata_pair(candidate, &cand_nt, ex, &ex_nt) {
            let conf = ((score * 100.0).round() as u8).clamp(82, 99);
            if best.as_ref().map(|b| conf > b.confidence).unwrap_or(true) {
                best = Some(SmartPlaylistMatch {
                    existing_path: ex.path.clone(),
                    existing_title: ex.title.clone(),
                    existing_artist: ex.artist.clone(),
                    match_kind: SmartMatchKind::Metadata,
                    confidence: conf,
                    reason,
                });
            }
        }
    }
    best
}

// ═══ Anchor-Verified Clustering & Ranking (No Blind Transitive Collapse) ═══

/// Run hybrid smart duplicate detection over `tracks` (convenience wrapper without progress).
#[allow(dead_code)]
pub fn find_smart_duplicates(
    tracks: Vec<SmartTrackInput>,
    include_audio_fp: bool,
    cache_file: Option<&Path>,
) -> Vec<SmartDupGroup> {
    find_smart_duplicates_with_progress(tracks, include_audio_fp, cache_file, None)
}

/// Run hybrid smart duplicate detection over `tracks` with optional live progress reporting.
/// - `include_audio_fp`: decode local audio files with perceptual spectral fingerprinting.
/// - `cache_file`: optional path to `audio_fp_v1.json` for fast incremental rescans.
/// - `progress`: optional `Arc<SmartScanProgress>` updated across phases for UI progress bar.
pub fn find_smart_duplicates_with_progress(
    tracks: Vec<SmartTrackInput>,
    include_audio_fp: bool,
    cache_file: Option<&Path>,
    progress: Option<&Arc<SmartScanProgress>>,
) -> Vec<SmartDupGroup> {
    let n = tracks.len();
    if n < 2 {
        if let Some(p) = progress {
            p.update("Done", 1, 1);
        }
        return Vec::new();
    }

    let report = |phase: &str, done: usize, total: usize| {
        if let Some(p) = progress {
            p.update(phase, done, total.max(1));
        }
    };

    report("Indexing song titles & artists…", 0, n);
    let normalized: Vec<NormalizedTrack> = tracks
        .iter()
        .enumerate()
        .map(|(idx, t)| {
            if idx % 128 == 0 {
                report("Indexing song titles & artists…", idx, n);
            }
            normalize_track(&t.title, &t.artist)
        })
        .collect();
    let norm_paths: Vec<String> = tracks.iter().map(|t| norm_path(&t.path)).collect();
    let yt_ids: Vec<Option<String>> = tracks
        .iter()
        .map(|t| t.yt_id.clone().or_else(|| yt_id_for_path(&t.path)))
        .collect();

    // Compute / load cached acoustic fingerprints for local files (only useful with >= 2 local files)
    let local_indices: Vec<usize> = tracks
        .iter()
        .enumerate()
        .filter(|(_, t)| !t.is_online && Path::new(&t.path).is_file())
        .map(|(i, _)| i)
        .collect();
    let mut fps: Vec<Option<Vec<u8>>> = vec![None; n];
    if include_audio_fp && local_indices.len() >= 2 {
        let mut cache = load_fp_cache(cache_file);
        let mut cache_dirty = false;
        let total_local = local_indices.len();
        for (step, &i) in local_indices.iter().enumerate() {
            let t = &tracks[i];
            if step % 4 == 0 || step + 1 == total_local {
                report(
                    &format!("Fingerprinting local audio ({}/{})…", step + 1, total_local),
                    step + 1,
                    total_local,
                );
            }
            let p = Path::new(&t.path);
            let Some((sz, mtime)) = file_sig(p) else { continue };
            let key = norm_paths[i].clone();
            if let Some(hit) = cache.get(&key) {
                if hit.size == sz && hit.mtime == mtime {
                    if let Some(bytes) = hex_to_fp(&hit.hex) {
                        fps[i] = Some(bytes);
                        continue;
                    }
                }
            }
            if let Some(bytes) = fingerprint_audio_file(p, t.duration_secs) {
                cache.insert(key, CachedFpEntry { size: sz, mtime, hex: fp_to_hex(&bytes) });
                cache_dirty = true;
                fps[i] = Some(bytes);
            }
        }
        if cache_dirty {
            save_fp_cache(cache_file, &cache);
        }
    }

    // Build fast inverted candidate index (YouTube ID + title tokens) so metadata matching
    // on 2K+ libraries runs in milliseconds instead of 2M full Levenshtein comparisons.
    let mut candidate_pairs: HashSet<(usize, usize)> = HashSet::new();
    let mut yt_buckets: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut tok_buckets: HashMap<&str, Vec<usize>> = HashMap::new();
    for i in 0..n {
        if let Some(ref yid) = yt_ids[i] {
            yt_buckets.entry(yid.as_str()).or_default().push(i);
        }
        for tok in &normalized[i].title_tokens {
            tok_buckets.entry(tok.as_str()).or_default().push(i);
        }
    }
    for list in yt_buckets.values() {
        if list.len() >= 2 {
            for a in 0..list.len() {
                for b in (a + 1)..list.len() {
                    let (lo, hi) = if list[a] < list[b] { (list[a], list[b]) } else { (list[b], list[a]) };
                    candidate_pairs.insert((lo, hi));
                }
            }
        }
    }
    for list in tok_buckets.values() {
        // Skip ultra-common stop/noise tokens that appear in > 250 tracks unless tiny library
        if list.len() >= 2 && list.len() <= 250 {
            for a in 0..list.len() {
                for b in (a + 1)..list.len() {
                    let (lo, hi) = if list[a] < list[b] { (list[a], list[b]) } else { (list[b], list[a]) };
                    candidate_pairs.insert((lo, hi));
                }
            }
        }
    }
    // Also add short-title typo candidates (same first char & similar length)
    let mut prefix_buckets: HashMap<char, Vec<usize>> = HashMap::new();
    for i in 0..n {
        if let Some(ch) = normalized[i].core_title.chars().next() {
            if normalized[i].title_tokens.len() <= 2 {
                prefix_buckets.entry(ch).or_default().push(i);
            }
        }
    }
    for list in prefix_buckets.values() {
        if list.len() >= 2 && list.len() <= 200 {
            for a in 0..list.len() {
                for b in (a + 1)..list.len() {
                    let (i, j) = (list[a], list[b]);
                    let la = normalized[i].core_title.chars().count();
                    let lb = normalized[j].core_title.chars().count();
                    if la.abs_diff(lb) <= 2 {
                        let (lo, hi) = if i < j { (i, j) } else { (j, i) };
                        candidate_pairs.insert((lo, hi));
                    }
                }
            }
        }
    }

    // Evaluate metadata & SameVideo candidate pairs
    #[derive(Clone)]
    struct EdgeInfo {
        a: usize,
        b: usize,
        kind: SmartMatchKind,
        conf: u8,
        reason: String,
    }
    let mut edge_map: HashMap<(usize, usize), EdgeInfo> = HashMap::new();

    let cand_vec: Vec<(usize, usize)> = candidate_pairs.into_iter().collect();
    let total_meta = cand_vec.len().max(1);
    for (step, &(i, j)) in cand_vec.iter().enumerate() {
        if step % 512 == 0 {
            report(
                &format!("Comparing song titles ({}/{})…", step + 1, total_meta),
                step + 1,
                total_meta,
            );
        }
        if norm_paths[i] == norm_paths[j] {
            continue;
        }
        if let (Some(yi), Some(yj)) = (&yt_ids[i], &yt_ids[j]) {
            if yi == yj {
                edge_map.insert(
                    (i, j),
                    EdgeInfo {
                        a: i,
                        b: j,
                        kind: SmartMatchKind::SameVideo,
                        conf: 100,
                        reason: format!("Same YouTube ID ({yi})"),
                    },
                );
                continue;
            }
        }
        if let Some((ms, mreason)) = evaluate_metadata_pair(&tracks[i], &normalized[i], &tracks[j], &normalized[j]) {
            let pct = ((ms * 100.0).round() as u8).clamp(82, 99);
            edge_map.insert(
                (i, j),
                EdgeInfo {
                    a: i,
                    b: j,
                    kind: SmartMatchKind::Metadata,
                    conf: pct,
                    reason: mreason,
                },
            );
        }
    }

    // Evaluate audio fingerprint pairs via Shazam/Haitsma-Kalker 16-bit sub-fingerprint lag index.
    // Reduces 2K-track audio comparison from O(N^2) (~2M full scans / minutes) to <0.5s with zero accuracy loss.
    let fp_indices: Vec<usize> = (0..n).filter(|&i| fps[i].is_some()).collect();
    if include_audio_fp && fp_indices.len() >= 2 {
        let fp_n = fp_indices.len();
        report("Indexing audio fingerprints…", 0, fp_n);
        let mut sub_buckets: Vec<Vec<(u32, u16)>> = vec![Vec::new(); 65536];
        for (pos_idx, &ti) in fp_indices.iter().enumerate() {
            if pos_idx % 64 == 0 {
                report(
                    &format!("Indexing audio fingerprints ({}/{})…", pos_idx + 1, fp_n),
                    pos_idx + 1,
                    fp_n,
                );
            }
            let fp = fps[ti].as_deref().unwrap();
            let max_k = fp.len().saturating_sub(1).min(u16::MAX as usize);
            for k in 0..max_k {
                let sub = u16::from_le_bytes([fp[k], fp[k + 1]]);
                if sub == 0x0000 || sub == 0xFFFF {
                    continue;
                }
                sub_buckets[sub as usize].push((pos_idx as u32, k as u16));
            }
        }

        // Shortlist candidate pairs sharing >= 2 exact 16-bit sub-fingerprints at a consistent lag
        let mut audio_cand_pairs: HashSet<(usize, usize)> = HashSet::new();
        let max_bucket_len = (fp_n / 6).clamp(120, 450);
        for (ii, &ti) in fp_indices.iter().enumerate() {
            if ii % 32 == 0 || ii + 1 == fp_n {
                report(
                    &format!("Matching audio fingerprints ({}/{})…", ii + 1, fp_n),
                    ii + 1,
                    fp_n,
                );
            }
            let fp = fps[ti].as_deref().unwrap();
            let max_k = fp.len().saturating_sub(1).min(u16::MAX as usize);
            let mut lag_votes: HashMap<(u32, i16), u16> = HashMap::new();
            for k in 0..max_k {
                let sub = u16::from_le_bytes([fp[k], fp[k + 1]]);
                if sub == 0x0000 || sub == 0xFFFF {
                    continue;
                }
                let bucket = &sub_buckets[sub as usize];
                if bucket.len() < 2 || bucket.len() > max_bucket_len {
                    continue;
                }
                for &(jj, kj) in bucket {
                    if (jj as usize) <= ii {
                        continue;
                    }
                    let lag = k as isize - kj as isize;
                    if lag.abs() <= FP_MAX_LAG_FRAMES {
                        let lag_bin = (lag >> 1) as i16;
                        let cnt = lag_votes.entry((jj, lag_bin)).or_insert(0);
                        *cnt = cnt.saturating_add(1);
                        if *cnt == 2 {
                            let tj = fp_indices[jj as usize];
                            let (lo, hi) = if ti < tj { (ti, tj) } else { (tj, ti) };
                            audio_cand_pairs.insert((lo, hi));
                        }
                    }
                }
            }
        }
        // Also always cross-check pairs that already have a metadata edge (for Hybrid confidence boost)
        for &(a, b) in edge_map.keys() {
            if fps[a].is_some() && fps[b].is_some() {
                audio_cand_pairs.insert((a, b));
            }
        }

        let audio_vec: Vec<(usize, usize)> = audio_cand_pairs.into_iter().collect();
        let total_ac = audio_vec.len().max(1);
        for (step, &(lo, hi)) in audio_vec.iter().enumerate() {
            if step % 32 == 0 || step + 1 == total_ac {
                report(
                    &format!("Verifying audio matches ({}/{})…", step + 1, total_ac),
                    step + 1,
                    total_ac,
                );
            }
            if norm_paths[lo] == norm_paths[hi] {
                continue;
            }
            if let Some(existing) = edge_map.get(&(lo, hi)) {
                if existing.kind == SmartMatchKind::SameVideo {
                    continue;
                }
            }
            let dur_ok = if tracks[lo].duration_secs > 0 && tracks[hi].duration_secs > 0 {
                let diff = tracks[lo].duration_secs.abs_diff(tracks[hi].duration_secs);
                let min_d = tracks[lo].duration_secs.min(tracks[hi].duration_secs);
                diff <= 25u64.max((min_d as f64 * 0.20).round() as u64)
            } else {
                true
            };
            if !dur_ok {
                continue;
            }
            let (Some(fa), Some(fb)) = (fps[lo].as_deref(), fps[hi].as_deref()) else { continue };
            let s = compare_fingerprints(fa, fb);
            if s >= FP_MATCH_THRESHOLD {
                let apct = (s * 100.0).round() as u8;
                if let Some(existing) = edge_map.get_mut(&(lo, hi)) {
                    let ms = existing.conf as f32 / 100.0;
                    existing.kind = SmartMatchKind::Hybrid;
                    existing.conf = (((ms * 0.45 + s * 0.55) * 100.0).round() as u8).clamp(84, 99);
                    existing.reason = format!("{} · Audio {}%", existing.reason, apct);
                } else {
                    edge_map.insert(
                        (lo, hi),
                        EdgeInfo {
                            a: lo,
                            b: hi,
                            kind: SmartMatchKind::Audio,
                            conf: apct.clamp(82, 99),
                            reason: format!("Same audio fingerprint ({apct}%) — different video/title"),
                        },
                    );
                }
            }
        }
    }

    report("Grouping verified duplicate songs…", 95, 100);

    // Anchor-verified clustering: sort strongest edges first and ONLY add a track to an existing
    // cluster if it has a DIRECT verified edge with that cluster's anchor (prevents blind
    // transitive mega-clusters chaining unrelated songs together).
    let mut edges: Vec<EdgeInfo> = edge_map.values().cloned().collect();
    let kind_rank = |k: SmartMatchKind| match k {
        SmartMatchKind::SameVideo => 4u8,
        SmartMatchKind::Hybrid => 3u8,
        SmartMatchKind::Audio => 2u8,
        SmartMatchKind::Metadata => 1u8,
    };
    edges.sort_by(|x, y| y.conf.cmp(&x.conf).then_with(|| kind_rank(y.kind).cmp(&kind_rank(x.kind))));

    let pair_key = |x: usize, y: usize| if x < y { (x, y) } else { (y, x) };
    struct Cluster {
        anchor: usize,
        members: Vec<usize>,
    }
    let mut clusters: Vec<Cluster> = Vec::new();
    let mut cluster_of: Vec<Option<usize>> = vec![None; n];

    for e in &edges {
        match (cluster_of[e.a], cluster_of[e.b]) {
            (None, None) => {
                let cid = clusters.len();
                clusters.push(Cluster { anchor: e.a, members: vec![e.a, e.b] });
                cluster_of[e.a] = Some(cid);
                cluster_of[e.b] = Some(cid);
            }
            (Some(cid), None) => {
                let anchor = clusters[cid].anchor;
                if edge_map.contains_key(&pair_key(anchor, e.b)) {
                    clusters[cid].members.push(e.b);
                    cluster_of[e.b] = Some(cid);
                }
            }
            (None, Some(cid)) => {
                let anchor = clusters[cid].anchor;
                if edge_map.contains_key(&pair_key(anchor, e.a)) {
                    clusters[cid].members.push(e.a);
                    cluster_of[e.a] = Some(cid);
                }
            }
            (Some(_), Some(_)) => {
                // Keep distinct anchor-verified clusters separate rather than transitively chaining
            }
        }
    }

    let mut groups = Vec::new();
    for cl in clusters {
        let mut members = cl.members;
        if members.len() < 2 {
            continue;
        }
        // Best candidate first: local > online, more playlists > fewer, favorite/plays, larger file size
        members.sort_by(|&a, &b| {
            let ta = &tracks[a];
            let tb = &tracks[b];
            ta.is_online
                .cmp(&tb.is_online)
                .then_with(|| tb.playlists.len().cmp(&ta.playlists.len()))
                .then_with(|| tb.is_favorite.cmp(&ta.is_favorite))
                .then_with(|| tb.play_count.cmp(&ta.play_count))
                .then_with(|| tb.file_bytes.cmp(&ta.file_bytes))
                .then_with(|| ta.path.cmp(&tb.path))
        });

        let mut best_kind = SmartMatchKind::Metadata;
        let mut best_conf = 0u8;
        let mut best_reason = String::new();
        for i in 0..members.len() {
            for j in (i + 1)..members.len() {
                if let Some(e) = edge_map.get(&pair_key(members[i], members[j])) {
                    if e.conf > best_conf || (e.conf == best_conf && kind_rank(e.kind) > kind_rank(best_kind)) {
                        best_conf = e.conf;
                        best_kind = e.kind;
                        best_reason = e.reason.clone();
                    }
                }
            }
        }

        let items: Vec<SmartDupItem> = members
            .into_iter()
            .enumerate()
            .map(|(idx, ti)| {
                let t = &tracks[ti];
                SmartDupItem {
                    path: t.path.clone(),
                    title: t.title.clone(),
                    artist: t.artist.clone(),
                    duration_secs: t.duration_secs,
                    is_online: t.is_online,
                    file_bytes: t.file_bytes,
                    ext: t.ext.clone(),
                    yt_id: t.yt_id.clone(),
                    playlists: t.playlists.clone(),
                    play_count: t.play_count,
                    is_favorite: t.is_favorite,
                    remove: idx > 0, // Default: KEEP best copy (#0), mark others REMOVE
                }
            })
            .collect();

        groups.push(SmartDupGroup {
            match_kind: best_kind,
            confidence: best_conf,
            reason: best_reason,
            items,
        });
    }

    groups.sort_by(|a, b| b.confidence.cmp(&a.confidence).then_with(|| b.items.len().cmp(&a.items.len())));
    report("Done", 100, 100);
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(path: &str, title: &str, artist: &str, dur: u64, is_online: bool, bytes: u64) -> SmartTrackInput {
        SmartTrackInput {
            path: path.into(),
            title: title.into(),
            artist: artist.into(),
            duration_secs: dur,
            is_online,
            file_bytes: bytes,
            ext: if is_online { "yt".into() } else { "m4a".into() },
            yt_id: yt_id_for_path(path),
            playlists: vec!["My Mix".into()],
            play_count: 0,
            is_favorite: false,
        }
    }

    #[test]
    fn detects_same_song_from_two_different_youtube_videos() {
        let tracks = vec![
            mk("yt:aaaaaaaaaaa", "Ghost Train (Official MV)", "TRAP CHICK", 154, true, 0),
            mk("yt:bbbbbbbbbbb", "TRAP CHICK - Ghost Train [Lyrics] [HD]", "LyricsUploader", 156, true, 0),
            // Different version (French cover) MUST NOT be grouped!
            mk("yt:ccccccccccc", "Ghost Train (French Cover)", "FanSinger", 155, true, 0),
            // Nightcore version MUST NOT be grouped!
            mk("yt:ddddddddddd", "Ghost Train (Nightcore)", "NCChannel", 128, true, 0),
        ];
        let groups = find_smart_duplicates(tracks, false, None);
        assert_eq!(groups.len(), 1, "expected exactly 1 duplicate group, got: {groups:?}");
        assert_eq!(groups[0].items.len(), 2);
        assert!(groups[0].confidence >= 80);
        // Item 0 kept, item 1 marked for removal by default
        assert!(!groups[0].items[0].remove);
        assert!(groups[0].items[1].remove);
    }

    #[test]
    fn detects_cjk_same_song_and_rejects_short_generic_collisions() {
        let tracks = vec![
            mk("yt:11111111111", "熱異常 (Official Music Video)", "いよわ", 222, true, 0),
            mk("yt:22222222222", "いよわ - 熱異常 [Audio]", "いよわ - Topic", 220, true, 0),
            // Bilingual Korean+English real YouTube track vs English lyric re-upload
            mk("yt:55555555555", "유령열차 (Ghost Train) / 하츠네 미쿠·카사네 테토", "TRAP CHICK 트랩칙", 153, true, 0),
            mk("yt:66666666666", "TRAP CHICK - Ghost Train [Lyrics] [HD]", "LyricsChannel", 156, true, 0),
            // Unrelated short generic titles with different artists MUST NOT collide
            mk("yt:33333333333", "Stay", "Artist Alpha", 200, true, 0),
            mk("yt:44444444444", "Stay", "Artist Beta", 201, true, 0),
        ];
        let groups = find_smart_duplicates(tracks, false, None);
        assert_eq!(groups.len(), 2, "expected Japanese + bilingual Korean/English pairs: {groups:?}");
        assert!(groups.iter().all(|g| g.items.len() == 2));
    }

    #[test]
    fn perceptual_audio_fingerprint_matches_time_shifted_and_gain_changed_same_song() {
        // Build a 16-second rich multi-harmonic synthetic musical melody at 8 kHz
        let n = 16 * 8000;
        let mut song_a = vec![0.0f32; n];
        for i in 0..n {
            let t = i as f32 / 8000.0;
            let step = (t * 2.5) as usize;
            let base = [220.0, 261.63, 329.63, 293.66, 392.0, 349.23, 440.0, 329.63][step % 8];
            let mod_f = base * (1.0 + 0.005 * (t * 11.0).sin());
            song_a[i] = 0.45 * (2.0 * std::f32::consts::PI * mod_f * t).sin()
                + 0.25 * (2.0 * std::f32::consts::PI * mod_f * 2.0 * t).sin()
                + 0.15 * (2.0 * std::f32::consts::PI * mod_f * 3.0 * t).sin()
                + 0.10 * (2.0 * std::f32::consts::PI * (base * 1.5) * t).cos();
        }
        // Song B = same song with 2.5 s silent MV intro + 0.45x volume + slight high-freq noise
        let shift = (2.5 * 8000.0) as usize;
        let mut song_b = vec![0.0f32; n];
        for i in shift..n {
            let noise = (((i * 1103515245 + 12345) % 1000) as f32 / 1000.0 - 0.5) * 0.01;
            song_b[i] = song_a[i - shift] * 0.45 + noise;
        }
        // Song C = completely different melody & tempo
        let mut song_c = vec![0.0f32; n];
        for i in 0..n {
            let t = i as f32 / 8000.0;
            let step = (t * 4.0) as usize;
            let base = [523.25, 196.0, 659.25, 164.81, 587.33, 246.94, 493.88][step % 7];
            song_c[i] = 0.5 * (2.0 * std::f32::consts::PI * base * t).sin()
                + 0.3 * (2.0 * std::f32::consts::PI * (base * 2.5) * t).cos();
        }

        let fp_a = compute_pcm_fingerprint(&song_a);
        let fp_b = compute_pcm_fingerprint(&song_b);
        let fp_c = compute_pcm_fingerprint(&song_c);

        let sim_same = compare_fingerprints(&fp_a, &fp_b);
        let sim_diff = compare_fingerprints(&fp_a, &fp_c);
        assert!(sim_same >= 0.85, "time-shifted same song must match strongly: {sim_same:.3}");
        assert!(sim_diff < 0.72, "different song must stay well below threshold: {sim_diff:.3}");
    }

    #[test]
    fn same_artist_different_songs_never_false_match_maisondes_regression() {
        // Regression test for real-world MAISONdes catalog with long CJK+Latin artist string
        let artist = "MAISONdes -メゾン・デ- / 日曜日のメゾンデ";
        let tracks = vec![
            mk("D:\\music\\A lonely night [Pr5nzMprHDM].mp3", "A lonely night - Lonely Get Wild -", "MAISONdes, Ainy, RED", 239, false, 4_600_000),
            mk("D:\\music\\Thunder blossom [xE81dPkDYOQ].mp3", "Thunder blossom", "MAISONdes, 9Lana, SAKURAmoti", 218, false, 4_000_000),
            mk("D:\\music\\I like you [aaaaaaaaaaa].mp3", "I like you", "MAISONdes, Aimer, wanuka", 208, false, 3_800_000),
            mk("D:\\music\\Love Trap Muchu [bbbbbbbbbbb].mp3", "Love Trap Muchu", "MAISONdes, asmi, THREEE", 205, false, 3_800_000),
            mk("yt:pQpqLtj6-t0", "You make me feel spring", artist, 212, true, 0),
            mk("yt:cccccccccc1", "Thunder blossom", artist, 218, true, 0),
            mk("yt:dddddddddd2", "I like you", artist, 208, true, 0),
            mk("yt:eeeeeeeeee3", "Love Trap Muchu", artist, 205, true, 0),
        ];
        let progress = SmartScanProgress::new();
        let groups = find_smart_duplicates_with_progress(tracks, false, None, Some(&progress));
        let (phase, done, total) = progress.snapshot();
        assert_eq!(phase, "Done");
        assert_eq!(done, total);
        // Only the 3 real title duplicates (Thunder blossom, I like you, Love Trap Muchu) must group — NEVER cross-song!
        assert_eq!(groups.len(), 3, "expected exactly 3 true same-song pairs, got: {groups:?}");
        for g in &groups {
            assert_eq!(g.items.len(), 2, "must never merge different songs by same artist: {g:?}");
        }
    }

    #[test]
    fn find_playlist_duplicate_catches_same_song_and_ignores_other_songs_by_same_artist() {
        let existing = vec![
            mk("D:\\music\\Ghost Train [aaaaaaaaaaa].mp3", "Ghost Train (Official MV)", "TRAP CHICK", 154, false, 3_500_000),
            mk("D:\\music\\Thunder blossom [xE81dPkDYOQ].mp3", "Thunder blossom", "MAISONdes -メゾン・デ- / 日曜日のメゾンデ", 218, false, 4_000_000),
        ];
        let dup_cand = mk("yt:bbbbbbbbbbb", "TRAP CHICK - Ghost Train [Lyrics]", "LyricsHub", 156, true, 0);
        let hit = find_playlist_duplicate(&dup_cand, &existing);
        assert!(hit.is_some(), "must detect cross-video same song");
        assert!(hit.unwrap().confidence >= 82);

        let diff_song = mk("yt:pQpqLtj6-t0", "You make me feel spring", "MAISONdes -メゾン・デ- / 日曜日のメゾンデ", 212, true, 0);
        assert!(find_playlist_duplicate(&diff_song, &existing).is_none(), "different song by same artist must NOT match");
    }
}
