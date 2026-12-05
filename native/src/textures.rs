//! Bounded LRU GPU texture manager (zero base64 roundtrips, direct in-memory
//! decode via `lofty` + `image`, disk thumbnail cache, CPU pre-blurred static
//! background texture for 0% per-frame GPU blur cost).

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::Semaphore;

const MAX_ROW_THUMBS: usize = 128;   // 96x96 RGBA (~4.7 MB VRAM max)
const MAX_CARD_THUMBS: usize = 56;   // 320x180 RGBA (~12.9 MB VRAM max)
const MAX_HERO_COVERS: usize = 4;    // 512x512 RGBA (~4 MB VRAM max)
const MAX_CONCURRENT_DECODES: usize = 4;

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
    failed: HashSet<TexKey>,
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
            failed: HashSet::new(),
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
                    self.failed.insert(item.key);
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
        if self.failed.contains(&key) || self.pending.contains(&key) {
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
    // Trim dark uniform pillarbox bars on 16:9 YouTube square-album covers (e.g. 1280x720)
    // so light artwork sidebars never inherit harsh dark edges.
    let (iw, ih) = (img.width(), img.height());
    if iw > ih + 40 {
        let rgb = img.to_rgb8();
        let bar = (iw - ih) / 2;
        if bar >= 32 {
            let probe_xs = [bar / 4, bar / 2, iw - 1 - bar / 4, iw - 1 - bar / 2];
            let mut dark_hits = 0u32;
            let mut total = 0u32;
            for &x in &probe_xs {
                for step in 1..=6 {
                    let y = (ih * step) / 7;
                    let p = rgb.get_pixel(x, y);
                    total += 1;
                    if p[0] < 24 && p[1] < 24 && p[2] < 24 {
                        dark_hits += 1;
                    }
                }
            }
            if dark_hits * 4 >= total * 3 {
                img = img.crop_imm(bar, 0, ih, ih);
            }
        }
    }
    let sample = img
        .resize_exact(48, 48, image::imageops::FilterType::Triangle)
        .to_rgba8()
        .into_raw();
    let mut small = img
        .resize_to_fill(320, 180, image::imageops::FilterType::Triangle)
        .to_rgba8();
    let radius = ((blur_px as f32) * 0.45).round() as usize;
    if radius > 0 {
        let (w, h) = small.dimensions();
        box_blur_3pass(small.as_mut(), w as usize, h as usize, radius.min(28));
    }
    let (w, h) = small.dimensions();
    let ci = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], small.as_raw());
    (Some(ci), Some(sample))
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
