//! Bounded LRU GPU texture manager (zero base64 roundtrips, direct in-memory
//! decode via `lofty` + `image`, disk thumbnail cache, CPU pre-blurred static
//! background texture for 0% per-frame GPU blur cost).

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;

const MAX_ROW_THUMBS: usize = 128;   // 96x96 RGBA (~4.7 MB VRAM max)
const MAX_CARD_THUMBS: usize = 56;   // 320x180 RGBA (~12.9 MB VRAM max)
const MAX_HERO_COVERS: usize = 4;    // 512x512 RGBA (~4 MB VRAM max)
const MAX_CONCURRENT_DECODES: usize = 4;
const MAX_FAILED_CACHE: usize = 512;
const REMOTE_RETRY_AFTER: Duration = Duration::from_secs(60);
const LOCAL_RETRY_AFTER: Duration = Duration::from_secs(600);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum TexKind {
    RowThumb,
    CardThumb,
    HeroCover,
}

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
struct TexKey {
    kind: TexKind,
    source: String,
}

struct Entry {
    handle: TextureHandle,
    last_used: u64,
    bytes: usize,
}

struct ReadyImage {
    key: TexKey,
    image: Option<ColorImage>,
}

pub struct ReadyBackdrop {
    pub key: String,
    pub blurred: Option<ColorImage>,
    pub sample_rgba: Option<Vec<u8>>,
}

pub struct Textures {
    entries: HashMap<TexKey, Entry>,
    failed: HashMap<TexKey, Instant>,
    pending: HashSet<TexKey>,
    ready: Arc<Mutex<Vec<ReadyImage>>>,
    backdrop_key: String,
    backdrop_tex: Option<TextureHandle>,
    backdrop_pending: Option<String>,
    backdrop_ready: Arc<Mutex<Option<ReadyBackdrop>>>,
    latest_sample_rgba: Option<(String, Vec<u8>)>,
    tick: u64,
    sem: Arc<Semaphore>,
}

impl Default for Textures {
    fn default() -> Self {
        Self::new()
    }
}

impl Textures {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
            failed: HashMap::new(),
            pending: HashSet::new(),
            ready: Arc::new(Mutex::new(Vec::new())),
            backdrop_key: String::new(),
            backdrop_tex: None,
            backdrop_pending: None,
            backdrop_ready: Arc::new(Mutex::new(None)),
            latest_sample_rgba: None,
            tick: 0,
            sem: Arc::new(Semaphore::new(MAX_CONCURRENT_DECODES)),
        }
    }

    pub fn begin_frame(&mut self, ctx: &egui::Context) -> Option<(String, Vec<u8>)> {
        self.tick = self.tick.wrapping_add(1);
        let ready: Vec<ReadyImage> = std::mem::take(&mut *self.ready.lock());
        for item in ready {
            self.pending.remove(&item.key);
            match item.image {
                Some(img) => {
                    let bytes = img.size[0] * img.size[1] * 4;
                    let name = format!("{:?}:{}", item.key.kind, item.key.source);
                    let handle = ctx.load_texture(name, img, TextureOptions::LINEAR);
                    self.entries.insert(
                        item.key.clone(),
                        Entry { handle, last_used: self.tick, bytes },
                    );
                    self.evict_kind(item.key.kind);
                }
                None => {
                    if self.failed.len() >= MAX_FAILED_CACHE {
                        let now = Instant::now();
                        self.failed.retain(|k, at| {
                            let ttl = if k.source.starts_with("http://") || k.source.starts_with("https://") {
                                REMOTE_RETRY_AFTER
                            } else {
                                LOCAL_RETRY_AFTER
                            };
                            now.saturating_duration_since(*at) < ttl
                        });
                        if self.failed.len() >= MAX_FAILED_CACHE {
                            if let Some(oldest) = self.failed.iter().min_by_key(|(_, at)| **at).map(|(k, _)| k.clone()) {
                                self.failed.remove(&oldest);
                            }
                        }
                    }
                    self.failed.insert(item.key, Instant::now());
                }
            }
        }

        let mut new_sample = None;
        if let Some(bd) = self.backdrop_ready.lock().take() {
            if self.backdrop_pending.as_deref() == Some(bd.key.as_str()) {
                self.backdrop_pending = None;
            }
            self.backdrop_key = bd.key.clone();
            self.backdrop_tex = bd
                .blurred
                .map(|img| ctx.load_texture("mp-backdrop", img, TextureOptions::LINEAR));
            if let Some(sample) = bd.sample_rgba {
                self.latest_sample_rgba = Some((bd.key.clone(), sample.clone()));
                new_sample = Some((bd.key, sample));
            }
        }
        new_sample
    }

    #[allow(dead_code)]
    pub fn clear_failed(&mut self) {
        self.failed.clear();
    }

    pub fn vram_bytes(&self) -> usize {
        let base: usize = self.entries.values().map(|e| e.bytes).sum();
        let bd = self.backdrop_tex.as_ref().map(|t| {
            let s = t.size();
            s[0] * s[1] * 4
        }).unwrap_or(0);
        base + bd
    }

    pub fn texture_count(&self) -> usize {
        self.entries.len() + usize::from(self.backdrop_tex.is_some())
    }

    /// Look up or enqueue async decode of a track cover (local path or remote URL).
    pub fn get(&mut self, ctx: &egui::Context, kind: TexKind, source: &str) -> Option<egui::TextureId> {
        let source = source.trim();
        if source.is_empty() || source.starts_with("yt:") {
            return None;
        }
        let key = TexKey { kind, source: source.to_string() };
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.last_used = self.tick;
            return Some(entry.handle.id());
        }
        if let Some(&failed_at) = self.failed.get(&key) {
            let ttl = if source.starts_with("http://") || source.starts_with("https://") {
                REMOTE_RETRY_AFTER
            } else {
                LOCAL_RETRY_AFTER
            };
            if failed_at.elapsed() < ttl {
                return None;
            }
            self.failed.remove(&key);
        }
        if self.pending.contains(&key) {
            return None;
        }
        self.pending.insert(key.clone());
        let ready = self.ready.clone();
        let sem = self.sem.clone();
        let ctx = ctx.clone();
        crate::runtime::fire(async move {
            let Ok(_permit) = sem.acquire_owned().await else { return };
            let src = key.source.clone();
            let k = key.kind;
            let decoded = tokio::task::spawn_blocking(move || decode_source(&src, k))
                .await
                .ok()
                .flatten();
            ready.lock().push(ReadyImage { key, image: decoded });
            ctx.request_repaint();
        });
        None
    }

    /// Request or retrieve the static CPU pre-blurred background wallpaper/artwork texture.
    pub fn backdrop(
        &mut self,
        ctx: &egui::Context,
        source: Option<&str>,
        blur_px: u16,
    ) -> Option<egui::TextureId> {
        let Some(src) = source.map(str::trim).filter(|s| !s.is_empty() && !s.starts_with("yt:")) else {
            self.backdrop_key.clear();
            self.backdrop_tex = None;
            self.backdrop_pending = None;
            return None;
        };
        let key = format!("{src}#b{blur_px}");
        if self.backdrop_key == key {
            return self.backdrop_tex.as_ref().map(|h| h.id());
        }
        if self.backdrop_pending.as_deref() != Some(key.as_str()) {
            self.backdrop_pending = Some(key.clone());
            let slot = self.backdrop_ready.clone();
            let src_owned = src.to_string();
            let key_owned = key;
            let ctx = ctx.clone();
            crate::runtime::fire(async move {
                let res = tokio::task::spawn_blocking(move || {
                    build_backdrop(&src_owned, blur_px)
                })
                .await
                .unwrap_or((None, None));
                *slot.lock() = Some(ReadyBackdrop {
                    key: key_owned,
                    blurred: res.0,
                    sample_rgba: res.1,
                });
                ctx.request_repaint();
            });
        }
        // Keep previous texture visible while new artwork blurs off-thread (zero flash!).
        self.backdrop_tex.as_ref().map(|h| h.id())
    }

    pub fn last_sample(&self) -> Option<&(String, Vec<u8>)> {
        self.latest_sample_rgba.as_ref()
    }

    fn evict_kind(&mut self, kind: TexKind) {
        let cap = match kind {
            TexKind::RowThumb => MAX_ROW_THUMBS,
            TexKind::CardThumb => MAX_CARD_THUMBS,
            TexKind::HeroCover => MAX_HERO_COVERS,
        };
        let mut of_kind: Vec<(TexKey, u64)> = self
            .entries
            .iter()
            .filter(|(k, _)| k.kind == kind)
            .map(|(k, v)| (k.clone(), v.last_used))
            .collect();
        if of_kind.len() <= cap {
            return;
        }
        of_kind.sort_by_key(|(_, ts)| *ts);
        let remove_n = of_kind.len() - cap;
        for (k, _) in of_kind.into_iter().take(remove_n) {
            self.entries.remove(&k);
        }
    }
}

fn thumb_cache_path(url: &str) -> Option<PathBuf> {
    let dir = tauri::cache_dir().ok()?.join("thumbs");
    let _ = std::fs::create_dir_all(&dir);
    let mut h = Sha256::new();
    h.update(url.as_bytes());
    let name = format!("{:x}.bin", h.finalize());
    Some(dir.join(name))
}

fn load_raw_bytes(source: &str) -> Option<Vec<u8>> {
    if source.starts_with("http://") || source.starts_with("https://") {
        if let Some(cp) = thumb_cache_path(source) {
            if let Ok(bytes) = std::fs::read(&cp) {
                if !bytes.is_empty() {
                    return Some(bytes);
                }
            }
            if let Ok((bytes, _mime)) = crate::library::fetch_remote_image(source) {
                let _ = std::fs::write(&cp, &bytes);
                return Some(bytes);
            }
            return None;
        }
        return crate::library::fetch_remote_image(source).ok().map(|(b, _)| b);
    }
    let lower = source.to_lowercase();
    if lower.ends_with(".png")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".webp")
        || lower.ends_with(".gif")
        || lower.ends_with(".bmp")
    {
        return std::fs::read(source).ok();
    }
    crate::library::embedded_picture(source).map(|(b, _)| b)
}

fn decode_source(source: &str, kind: TexKind) -> Option<ColorImage> {
    let raw = load_raw_bytes(source)?;
    let img = image::load_from_memory(&raw).ok()?;
    let resized = match kind {
        TexKind::RowThumb => img.resize_to_fill(96, 96, image::imageops::FilterType::Triangle),
        TexKind::CardThumb => img.resize_to_fill(320, 180, image::imageops::FilterType::Triangle),
        TexKind::HeroCover => img.resize_to_fill(512, 512, image::imageops::FilterType::CatmullRom),
    };
    let rgba = resized.to_rgba8();
    let (w, h) = rgba.dimensions();
    Some(ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba.as_raw()))
}

fn build_backdrop(source: &str, blur_px: u16) -> (Option<ColorImage>, Option<Vec<u8>>) {
    let Some(raw) = load_raw_bytes(source) else {
        return (None, None);
    };
    let Ok(mut img) = image::load_from_memory(&raw) else {
        return (None, None);
    };
    // Trim uniform solid pillarbox bars on wide YouTube square-album covers (e.g. 1280x720
    // padded with rgb(0,0,0), rgb(64,64,64), or flat white) so artwork fills edge-to-edge
    // behind the Playlists sidebar and Now Playing drawer.
    img = trim_uniform_pillarbox(img);
    // Keep sharp (low/zero blur) wallpapers crisp at 640x360 (~0.9 MB VRAM);
    // blurred backdrops stay tiny at 320x180 (~0.23 MB VRAM).
    let (bw, bh, radius_scale) = if blur_px <= 4 {
        (640u32, 360u32, 0.90f32)
    } else {
        (320u32, 180u32, 0.45f32)
    };
    let mut small = img
        .resize_to_fill(bw, bh, image::imageops::FilterType::Triangle)
        .to_rgba8();
    let radius = ((blur_px as f32) * radius_scale).round() as usize;
    if radius > 0 {
        let (w, h) = small.dimensions();
        box_blur_3pass(small.as_mut(), w as usize, h as usize, radius.min(28));
    }
    enhance_bright_backdrop(small.as_mut());
    // Sample directly from the cropped/blurred/enhanced `small` texture so `(u, v)`
    // lookup coordinates match the exact backdrop pixels painted behind every label.
    let sample = image::imageops::resize(&small, 48, 48, image::imageops::FilterType::Triangle)
        .into_raw();
    let (w, h) = small.dimensions();
    let ci = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], small.as_raw());
    (Some(ci), Some(sample))
}

/// For very bright / pastel / near-white covers, gently boosts color separation and
/// rolls off clipped pure-white highlights so artwork details stay unmistakably visible
/// behind translucent light-surface panels instead of washing out to flat white.
fn enhance_bright_backdrop(rgba: &mut [u8]) {
    let n = rgba.len() / 4;
    if n == 0 {
        return;
    }
    let mut sum_luma = 0.0f64;
    for px in rgba.chunks_exact(4) {
        sum_luma += (0.2126 * px[0] as f64 + 0.7152 * px[1] as f64 + 0.0722 * px[2] as f64) / 255.0;
    }
    let avg = sum_luma / n as f64;
    if avg <= 0.64 {
        return;
    }
    // Smoothly ramp strength from 0 at avg=0.64 up to 1.0 at avg>=0.90.
    let strength = ((avg - 0.64) / 0.26).clamp(0.0, 1.0) as f32;
    let sat_boost = 1.0 + 0.24 * strength;
    let hi_knee = 216.0f32;
    let hi_ceil = 255.0 - 19.0 * strength; // max ~236 on near-pure-white covers
    for px in rgba.chunks_exact_mut(4) {
        let mut r = px[0] as f32;
        let mut g = px[1] as f32;
        let mut b = px[2] as f32;
        let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        // Subtle chroma lift preserves faint pastel tints over bright canvas
        r = y + (r - y) * sat_boost;
        g = y + (g - y) * sat_boost;
        b = y + (b - y) * sat_boost;
        // Soft highlight rolloff prevents blowing out near-white detail into flat #fff
        let roll = |v: f32| -> u8 {
            let vc = v.clamp(0.0, 255.0);
            if vc > hi_knee {
                let t = (vc - hi_knee) / (255.0 - hi_knee);
                (hi_knee + t * (hi_ceil - hi_knee)).round().clamp(0.0, 255.0) as u8
            } else {
                vc.round() as u8
            }
        };
        px[0] = roll(r);
        px[1] = roll(g);
        px[2] = roll(b);
    }
}

/// Trims symmetric uniform solid pillarbox bars (black, grey `rgb(64,64,64)`, etc.)
/// from wide thumbnails while preserving genuine widescreen scenes.
fn trim_uniform_pillarbox(img: image::DynamicImage) -> image::DynamicImage {
    let (iw, ih) = (img.width(), img.height());
    if iw <= ih + 40 || ih < 32 {
        return img;
    }
    let rgb = img.to_rgb8();
    let max_bar = ((iw - ih) / 2).saturating_add(16).min(iw / 3);
    if max_bar < 32 {
        return img;
    }
    let near = |a: [u8; 3], b: [u8; 3], tol: i16| -> bool {
        (a[0] as i16 - b[0] as i16).abs() <= tol
            && (a[1] as i16 - b[1] as i16).abs() <= tol
            && (a[2] as i16 - b[2] as i16).abs() <= tol
    };
    let left_ref = rgb.get_pixel(0, ih / 2).0;
    let right_ref = rgb.get_pixel(iw - 1, ih / 2).0;
    if !near(left_ref, right_ref, 18) {
        return img;
    }
    let col_uniform = |x: u32, ref_rgb: [u8; 3]| -> bool {
        let mut hits = 0u32;
        let samples = 12u32;
        for step in 1..=samples {
            let y = (ih * step) / (samples + 1);
            if near(rgb.get_pixel(x, y).0, ref_rgb, 14) {
                hits += 1;
            }
        }
        hits * 10 >= samples * 9
    };
    let mut left = 0u32;
    while left < max_bar && col_uniform(left, left_ref) {
        left += 1;
    }
    let mut right = 0u32;
    while right < max_bar && col_uniform(iw - 1 - right, right_ref) {
        right += 1;
    }
    let bar = left.min(right);
    if bar < 32 || left.abs_diff(right) > 28 {
        return img;
    }
    // Trim 2 extra px past the solid bar to drop JPEG/resampling edge fringes.
    let pad = (bar + 2).min((iw.saturating_sub(ih)) / 2 + 8);
    let new_w = iw.saturating_sub(pad * 2);
    if new_w < (ih * 4) / 5 {
        return img;
    }
    img.crop_imm(pad, 0, new_w, ih)
}

/// Fast O(W*H) 3-pass separable box blur approximating a smooth Gaussian blur
/// on CPU so the GPU never pays a per-frame fullscreen blur shader cost.
fn box_blur_3pass(rgba: &mut [u8], w: usize, h: usize, r: usize) {
    if w == 0 || h == 0 || r == 0 {
        return;
    }
    let mut tmp = vec![0u8; rgba.len()];
    for _ in 0..3 {
        // Horizontal
        let div = (r * 2 + 1) as u32;
        for y in 0..h {
            let row = y * w * 4;
            let mut sr = 0u32;
            let mut sg = 0u32;
            let mut sb = 0u32;
            for dx in -(r as isize)..=(r as isize) {
                let x = dx.clamp(0, (w - 1) as isize) as usize;
                let i = row + x * 4;
                sr += rgba[i] as u32;
                sg += rgba[i + 1] as u32;
                sb += rgba[i + 2] as u32;
            }
            for x in 0..w {
                let o = row + x * 4;
                tmp[o] = (sr / div) as u8;
                tmp[o + 1] = (sg / div) as u8;
                tmp[o + 2] = (sb / div) as u8;
                tmp[o + 3] = 255;
                let rem = (x as isize - r as isize).clamp(0, (w - 1) as isize) as usize;
                let add = (x as isize + r as isize + 1).clamp(0, (w - 1) as isize) as usize;
                let ri = row + rem * 4;
                let ai = row + add * 4;
                sr = sr + rgba[ai] as u32 - rgba[ri] as u32;
                sg = sg + rgba[ai + 1] as u32 - rgba[ri + 1] as u32;
                sb = sb + rgba[ai + 2] as u32 - rgba[ri + 2] as u32;
            }
        }
        // Vertical
        for x in 0..w {
            let mut sr = 0u32;
            let mut sg = 0u32;
            let mut sb = 0u32;
            for dy in -(r as isize)..=(r as isize) {
                let y = dy.clamp(0, (h - 1) as isize) as usize;
                let i = (y * w + x) * 4;
                sr += tmp[i] as u32;
                sg += tmp[i + 1] as u32;
                sb += tmp[i + 2] as u32;
            }
            for y in 0..h {
                let o = (y * w + x) * 4;
                rgba[o] = (sr / div) as u8;
                rgba[o + 1] = (sg / div) as u8;
                rgba[o + 2] = (sb / div) as u8;
                rgba[o + 3] = 255;
                let rem = (y as isize - r as isize).clamp(0, (h - 1) as isize) as usize;
                let add = (y as isize + r as isize + 1).clamp(0, (h - 1) as isize) as usize;
                let ri = (rem * w + x) * 4;
                let ai = (add * w + x) * 4;
                sr = sr + tmp[ai] as u32 - tmp[ri] as u32;
                sg = sg + tmp[ai + 1] as u32 - tmp[ri + 1] as u32;
                sb = sb + tmp[ai + 2] as u32 - tmp[ri + 2] as u32;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trims_grey_youtube_pillarbox_bars() {
        let mut buf = image::RgbImage::from_pixel(1280, 720, image::Rgb([64, 64, 64]));
        for y in 0..720 {
            for x in 250..1030 {
                buf.put_pixel(x, y, image::Rgb([(x % 200) as u8 + 40, (y % 180) as u8 + 50, 220]));
            }
        }
        let cropped = trim_uniform_pillarbox(image::DynamicImage::ImageRgb8(buf));
        assert!(cropped.width() <= 780, "expected bars trimmed, got {}", cropped.width());
        assert_eq!(cropped.height(), 720);
    }

    #[test]
    fn preserves_full_width_widescreen_scene() {
        let mut buf = image::RgbImage::new(1280, 720);
        for y in 0..720 {
            for x in 0..1280 {
                buf.put_pixel(x, y, image::Rgb([((x * 255) / 1280) as u8, ((y * 255) / 720) as u8, 120]));
            }
        }
        let kept = trim_uniform_pillarbox(image::DynamicImage::ImageRgb8(buf));
        assert_eq!(kept.width(), 1280);
    }
}
