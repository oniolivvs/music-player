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
use std::time::UNIX_EPOCH;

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
    combined_tokens: Vec<String>,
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

    let mut combined_tokens = tokenize_musical(&t);
    for at in &artist_tokens {
        if !combined_tokens.contains(at) {
            combined_tokens.push(at.clone());
        }
    }

    NormalizedTrack {
        core_title,
        title_tokens,
        artist_norm,
        artist_tokens,
        combined_tokens,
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

    let (t_jac, t_cont) = token_jaccard_and_containment(&na.title_tokens, &nb.title_tokens);
    let str_sim = normalized_levenshtein(&na.core_title, &nb.core_title);
    let (c_jac, c_cont) = token_jaccard_and_containment(&na.combined_tokens, &nb.combined_tokens);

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
    let artist_in_other_combined = artist_matches_combined(&na.artist_tokens, &nb.combined_tokens)
        || artist_matches_combined(&nb.artist_tokens, &na.combined_tokens);
    let artists_aligned = artist_match || artist_in_other_combined;
    let both_have_artists = !na.artist_norm.is_empty() && !nb.artist_norm.is_empty();

    // Count shared meaningful title tokens (supports bilingual titles like "유령열차 (Ghost Train)" vs "Ghost Train")
    let ta_set: HashSet<&str> = na.title_tokens.iter().map(String::as_str).collect();
    let shared_title_toks = nb.title_tokens.iter().filter(|t| ta_set.contains(t.as_str())).count();

    // Base title similarity
    let title_sim = str_sim
        .max(t_jac)
        .max(if t_cont >= 0.85 && na.title_tokens.len().min(nb.title_tokens.len()) >= 2 { 0.86 } else { 0.0 })
        .max(if c_jac >= 0.75 { c_jac } else { 0.0 });

    // Prevent false positives on very short generic 1-word titles like "Stay" or "Home" unless artists align
    let min_toks = na.title_tokens.len().min(nb.title_tokens.len());
    let min_chars = na.core_title.chars().count().min(nb.core_title.chars().count());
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
    }

    // Handle `"Artist - Title"` vs bilingual `"한국어 (Title) / ..."` when artists align & title tokens overlap cleanly
    let combined_boost = if artists_aligned && ((c_cont >= 0.82 && min_chars >= 4) || (shared_title_toks >= 2 && c_cont >= 0.65)) {
        0.88f32
    } else {
        0.0
    };
    let mut score = title_sim.max(combined_boost);
    if artists_aligned {
        score = (score + 0.07).min(0.99);
    }
    if let Some(d) = dur_diff {
        if d <= 3 {
            score = (score + 0.04).min(0.99);
        }
    } else {
        // Slightly stricter when duration is unknown
        score -= 0.04;
    }

    if score < 0.80 {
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
const FP_MIN_OVERLAP_FRAMES: usize = 80; // ~5.1 s minimum overlap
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

// ═══ Union-Find Clustering & Ranking ═══

struct UnionFind {
    parent: Vec<usize>,
}

impl UnionFind {
    fn new(n: usize) -> Self {
        Self { parent: (0..n).collect() }
    }
    fn find(&mut self, x: usize) -> usize {
        if self.parent[x] != x {
            let root = self.find(self.parent[x]);
            self.parent[x] = root;
        }
        self.parent[x]
    }
    fn union(&mut self, a: usize, b: usize) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra != rb {
            self.parent[rb] = ra;
        }
    }
}

/// Run hybrid smart duplicate detection over `tracks`.
/// - `include_audio_fp`: decode local audio files with perceptual spectral fingerprinting.
/// - `cache_file`: optional path to `audio_fp_v1.json` for fast incremental rescans.
pub fn find_smart_duplicates(
    tracks: Vec<SmartTrackInput>,
    include_audio_fp: bool,
    cache_file: Option<&Path>,
) -> Vec<SmartDupGroup> {
    let n = tracks.len();
    if n < 2 {
        return Vec::new();
    }

    let normalized: Vec<NormalizedTrack> = tracks
        .iter()
        .map(|t| normalize_track(&t.title, &t.artist))
        .collect();

    // Compute / load cached acoustic fingerprints for local files (only useful with >= 2 local files)
    let local_count = tracks.iter().filter(|t| !t.is_online && Path::new(&t.path).is_file()).count();
    let mut fps: Vec<Option<Vec<u8>>> = vec![None; n];
    if include_audio_fp && local_count >= 2 {
        let mut cache = load_fp_cache(cache_file);
        let mut cache_dirty = false;
        for (i, t) in tracks.iter().enumerate() {
            if t.is_online {
                continue;
            }
            let p = Path::new(&t.path);
            let Some((sz, mtime)) = file_sig(p) else { continue };
            let key = norm_path(&t.path);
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

    // Evaluate pairs and build edges
    let mut uf = UnionFind::new(n);
    struct EdgeInfo {
        a: usize,
        kind: SmartMatchKind,
        conf: u8,
        reason: String,
    }
    let mut edges: Vec<EdgeInfo> = Vec::new();

    for i in 0..n {
        for j in (i + 1)..n {
            if norm_path(&tracks[i].path) == norm_path(&tracks[j].path) {
                continue;
            }
            // Same YouTube video ID (e.g. one local download + one online `yt:` stub, or two local rips of same ID)
            let id_i = tracks[i].yt_id.clone().or_else(|| yt_id_for_path(&tracks[i].path));
            let id_j = tracks[j].yt_id.clone().or_else(|| yt_id_for_path(&tracks[j].path));
            if let (Some(yi), Some(yj)) = (&id_i, &id_j) {
                if yi == yj {
                    uf.union(i, j);
                    edges.push(EdgeInfo {
                        a: i,
                        kind: SmartMatchKind::SameVideo,
                        conf: 100,
                        reason: format!("Same YouTube ID ({yi})"),
                    });
                    continue;
                }
            }

            let meta_hit = evaluate_metadata_pair(&tracks[i], &normalized[i], &tracks[j], &normalized[j]);

            // Audio fingerprint match (local files with compatible duration ±25 s / 20%)
            let audio_sim = if let (Some(fa), Some(fb)) = (fps[i].as_deref(), fps[j].as_deref()) {
                let dur_ok = if tracks[i].duration_secs > 0 && tracks[j].duration_secs > 0 {
                    let diff = tracks[i].duration_secs.abs_diff(tracks[j].duration_secs);
                    let min_d = tracks[i].duration_secs.min(tracks[j].duration_secs);
                    diff <= 25u64.max((min_d as f64 * 0.20).round() as u64)
                } else {
                    true
                };
                if dur_ok {
                    let s = compare_fingerprints(fa, fb);
                    if s >= 0.78 { Some(s) } else { None }
                } else {
                    None
                }
            } else {
                None
            };

            match (meta_hit, audio_sim) {
                (Some((ms, mreason)), Some(as_)) => {
                    let pct = (((ms * 0.45 + as_ * 0.55) * 100.0).round() as u8).clamp(80, 99);
                    let apct = (as_ * 100.0).round() as u8;
                    uf.union(i, j);
                    edges.push(EdgeInfo {
                        a: i,
                        kind: SmartMatchKind::Hybrid,
                        conf: pct,
                        reason: format!("{mreason} · Audio {apct}%"),
                    });
                }
                (Some((ms, mreason)), None) => {
                    let pct = ((ms * 100.0).round() as u8).clamp(80, 99);
                    uf.union(i, j);
                    edges.push(EdgeInfo {
                        a: i,
                        kind: SmartMatchKind::Metadata,
                        conf: pct,
                        reason: mreason,
                    });
                }
                (None, Some(as_)) => {
                    let pct = ((as_ * 100.0).round() as u8).clamp(78, 99);
                    uf.union(i, j);
                    edges.push(EdgeInfo {
                        a: i,
                        kind: SmartMatchKind::Audio,
                        conf: pct,
                        reason: format!("Same audio fingerprint ({pct}%) — different video/title"),
                    });
                }
                (None, None) => {}
            }
        }
    }

    // Assemble groups
    let mut clusters: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in 0..n {
        let r = uf.find(i);
        clusters.entry(r).or_default().push(i);
    }

    let mut groups = Vec::new();
    for (root, mut members) in clusters {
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
        for e in &edges {
            if uf.find(e.a) == root {
                if e.conf > best_conf || (e.conf == best_conf && matches!(e.kind, SmartMatchKind::Hybrid | SmartMatchKind::SameVideo)) {
                    best_conf = e.conf;
                    best_kind = e.kind;
                    best_reason = e.reason.clone();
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
}
