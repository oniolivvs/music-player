//! Visual design system for Music Player Native:
//! - Windows typography (`Segoe UI` with optical vertical centering + `Meiryo` / `Yu Gothic` / `Malgun Gothic` CJK fallback)
//! - Shared vector icon font (`assets/anime-icons.ttf`, 109 glyphs from `oniolivvs/anime-app-icons`, fallback `SegoeIcons.ttf`)
//! - All 5 built-in themes (`dark`, `midnight`, `black`, `plum`, `forest`) + `custom`
//! - All 7 accents (`violet`, `green`, `blue`, `pink`, `orange`, `red`, `teal`) + `custom`
//! - Dynamic WCAG artwork palette (`palette_from_pixels`) + smooth crossfade (`Palette::lerp`)
//! - Unified crisp 1px button & field borders matching v0.22.164–v0.22.167.

use crate::models::Settings;
use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle, Visuals};
use std::collections::HashMap;
use std::sync::Arc;

pub const ICONS: &str = "icons";
pub const BOLD: &str = "bold";
pub const CONTROL_H: f32 = 34.0;
#[allow(dead_code)]
pub const BAR_CONTROL_H: f32 = 32.0;
pub const TEXT_Y_OFFSET: f32 = -0.06;

/// Shared `anime-icons.ttf` (109 glyphs) codepoints from `oniolivvs/anime-app-icons`.
#[allow(dead_code)]
pub mod icon {
    // Base icons (preserved byte-exact from anime-icons.ttf)
    pub const HOME: &str = "\u{E80F}";
    pub const HISTORY: &str = "\u{E81C}";
    pub const STATS: &str = "\u{E9D2}";
    pub const DOWNLOAD: &str = "\u{E896}";
    pub const SETTINGS: &str = "\u{E713}";
    pub const BELL: &str = "\u{EA8F}";
    pub const PLAY: &str = "\u{E768}";
    pub const PAUSE: &str = "\u{E769}";
    pub const NEXT: &str = "\u{E893}";
    pub const PREVIOUS: &str = "\u{E892}";
    pub const VOLUME: &str = "\u{E767}";
    pub const MUTE: &str = "\u{E74F}";
    pub const PICTURE: &str = "\u{E793}";
    pub const MUSIC: &str = "\u{E8D6}";
    pub const EYE: &str = "\u{E7B3}";
    pub const EYE_OFF: &str = "\u{ED1A}";
    pub const BACK: &str = "\u{E72B}";
    pub const FORWARD: &str = "\u{E72A}";
    pub const CLOSE: &str = "\u{E711}";
    pub const REFRESH: &str = "\u{E72C}";
    pub const SEARCH: &str = "\u{E721}";
    pub const FILTER: &str = "\u{E71C}";
    pub const SHUFFLE: &str = "\u{E8B1}";
    pub const LIST: &str = "\u{E8FD}";
    pub const PLUS: &str = "\u{E710}";
    pub const MINUS: &str = "\u{E738}";
    pub const CHECK: &str = "\u{E73E}";
    pub const UNCHECKED: &str = "\u{E739}";
    pub const SAVE: &str = "\u{E74E}";
    pub const UNDO: &str = "\u{E7A7}";
    pub const TRASH: &str = "\u{E74D}";
    pub const FOLDER: &str = "\u{E8B7}";
    pub const LINK: &str = "\u{E71B}";
    pub const CHEVRON_LEFT: &str = "\u{E76B}";
    pub const CHEVRON_RIGHT: &str = "\u{E76C}";
    pub const CHEVRON_UP: &str = "\u{E70E}";
    pub const CHEVRON_DOWN: &str = "\u{E70D}";
    pub const HEART: &str = "\u{EB51}";
    pub const HEART_FILL: &str = "\u{EB52}";
    pub const STAR: &str = "\u{E735}";
    pub const SPARKLE: &str = "\u{E734}";
    pub const USER: &str = "\u{E77B}";
    pub const KEY: &str = "\u{E8D7}";
    pub const CLOUD: &str = "\u{E753}";
    pub const UPDATE: &str = "\u{E895}";
    pub const OFFLINE: &str = "\u{F384}";
    pub const INFO: &str = "\u{E946}";
    pub const WARNING: &str = "\u{E7BA}";
    // Thematic AnimeApp icons reused
    pub const HEADPHONES: &str = "\u{E00F}";
    // MoonBot icons compiled into anime-icons.ttf
    pub const GLOBE: &str = "\u{E774}";
    pub const UPLOAD: &str = "\u{E898}";
    pub const PIN: &str = "\u{E718}";
    pub const PENCIL: &str = "\u{E70F}";
    pub const BAN: &str = "\u{E026}";
    pub const GRID: &str = "\u{E80A}";
    pub const MIC: &str = "\u{E720}";
    pub const PALETTE: &str = "\u{E790}";
    pub const SLIDERS: &str = "\u{E9E9}";
    pub const FOLDERS: &str = "\u{E027}";
    pub const LOCK: &str = "\u{E72E}";
    pub const SHIELD_CHECK: &str = "\u{E028}";
    pub const COOKIE: &str = "\u{E029}";
    pub const BROOM: &str = "\u{E02A}";
    pub const PACKAGE: &str = "\u{E02B}";
    pub const ARROW_UP_RIGHT: &str = "\u{E02C}";
    // 17 bespoke Music Player Option-1 icons
    pub const DISC: &str = "\u{E958}";
    pub const REPEAT: &str = "\u{E8EE}";
    pub const REPEAT_ONE: &str = "\u{E8ED}";
    pub const PLAYLIST: &str = "\u{E020}";
    pub const QUEUE: &str = "\u{E021}";
    pub const LYRICS: &str = "\u{E022}";
    pub const VOLUME_LOW: &str = "\u{E993}";
    pub const RADIO: &str = "\u{E93C}";
    pub const DRIVE: &str = "\u{EDA2}";
    pub const WIFI: &str = "\u{E701}";
    pub const POWER: &str = "\u{E7E8}";
    pub const DOTS: &str = "\u{E712}";
    pub const MENU: &str = "\u{E700}";
    pub const ROWS: &str = "\u{E023}";
    pub const SWAP_SOURCE: &str = "\u{E024}";
    pub const MUSIC_NOTE: &str = "\u{E025}";
    pub const MEDIA_STOP: &str = "\u{E71A}";
}

pub const THEME_PRESETS: &[(&str, &str)] = &[
    ("dark", "Dark"),
    ("midnight", "Midnight"),
    ("black", "Pure Black"),
    ("plum", "Plum"),
    ("forest", "Forest"),
    ("custom", "Custom"),
];

pub const ACCENT_PRESETS: &[(&str, &str, &str, &str)] = &[
    ("violet", "Violet", "#8B5CF6", "#A78BFA"),
    ("green", "Green", "#1DB954", "#1ED760"),
    ("blue", "Blue", "#3B82F6", "#60A5FA"),
    ("pink", "Pink", "#EC4899", "#F472B6"),
    ("orange", "Orange", "#F59E0B", "#FBBF24"),
    ("red", "Red", "#EF4444", "#F87171"),
    ("teal", "Teal", "#14B8A6", "#2DD4BF"),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub bg0: Color32,
    pub bg1: Color32,
    pub bg2: Color32,
    pub bg3: Color32,
    pub bg4: Color32,
    pub tx1: Color32,
    pub tx2: Color32,
    pub tx3: Color32,
    pub accent: Color32,
    pub accent2: Color32,
    pub icon_surface: Color32,
    pub icon_fg: Color32,
    pub icon_border: Color32,
    pub light_surface: bool,
    pub has_backdrop: bool,
    pub panel_alpha: u8,
    pub radius: f32,
    // Crisp 1px border & semantic tokens
    pub border: Color32,
    pub border_strong: Color32,
    pub btn_bg: Color32,
    pub btn_bg_hover: Color32,
    pub btn_bg_active: Color32,
    pub btn_bd: Color32,
    pub btn_bd_subtle: Color32,
    pub btn_bd_hover: Color32,
    pub btn_bd_active: Color32,
    pub btn_primary_bd: Color32,
    pub btn_play_bd: Color32,
    pub field_bd: Color32,
    pub good: Color32,
    pub warn: Color32,
    pub bad: Color32,
}

impl Palette {
    pub fn from_settings(s: &Settings, dynamic: Option<DynamicPalette>, has_backdrop: bool) -> Self {
        let panel_alpha = if has_backdrop {
            ((s.panel_alpha.clamp(20, 100) as f32 / 100.0) * 255.0).round() as u8
        } else {
            255
        };
        let radius = s.radius.clamp(0, 22) as f32;

        if let Some(dp) = dynamic {
            return Self::finalize(
                dp.background,
                dp.panel,
                dp.surface2,
                dp.surface3,
                dp.surface4,
                dp.text,
                dp.muted,
                dp.subtle,
                dp.accent,
                dp.accent2,
                dp.icon_surface,
                dp.icon_fg,
                dp.icon_border,
                dp.light_surface,
                has_backdrop,
                panel_alpha,
                radius,
            );
        }

        let (bg0, bg1, bg2, bg3, bg4, tx1, tx2, tx3) = match s.theme.as_str() {
            "midnight" => (
                hex("#070c17"), hex("#0c1322"), hex("#121c30"), hex("#192640"), hex("#223354"),
                hex("#f1f5fc"), hex("#c2d3ee"), hex("#9bb2d4"),
            ),
            "black" => (
                hex("#000000"), hex("#070709"), hex("#0e0f13"), hex("#16181f"), hex("#21242e"),
                hex("#f6f6f8"), hex("#c6c8d2"), hex("#9fa2ad"),
            ),
            "plum" => (
                hex("#110b14"), hex("#18101d"), hex("#211627"), hex("#2b1d34"), hex("#372642"),
                hex("#f8f4fb"), hex("#d8cae4"), hex("#b5a1c6"),
            ),
            "forest" => (
                hex("#08100c"), hex("#0e1913"), hex("#14221a"), hex("#1c2e24"), hex("#253c2f"),
                hex("#f1f8f4"), hex("#c0d9c9"), hex("#97b7a3"),
            ),
            "custom" => {
                let c0 = parse_hex(&s.custom_bg).unwrap_or_else(|| hex("#0b0b0f"));
                let c1 = parse_hex(&s.custom_panel).unwrap_or_else(|| hex("#111218"));
                let ct = parse_hex(&s.custom_text).unwrap_or_else(|| hex("#f5f6fa"));
                let is_light = luminance(c1) > 0.42;
                let step = if is_light { Color32::BLACK } else { Color32::WHITE };
                (
                    c0,
                    c1,
                    blend(c1, step, 0.05),
                    blend(c1, step, 0.11),
                    blend(c1, step, 0.18),
                    ct,
                    ensure_contrast(blend(ct, c1, 0.20), c1, ct, 6.2),
                    ensure_contrast(blend(ct, c1, 0.34), c1, ct, 4.6),
                )
            }
            _ => (
                hex("#0b0b0f"), hex("#111218"), hex("#171821"), hex("#1f212d"), hex("#292c3b"),
                hex("#f5f6fa"), hex("#c7ccd9"), hex("#a0a7bb"),
            ),
        };

        let (accent, accent2) = if s.accent == "custom" {
            (
                parse_hex(&s.custom_accent_a).unwrap_or_else(|| hex("#8B5CF6")),
                parse_hex(&s.custom_accent_b).unwrap_or_else(|| hex("#A78BFA")),
            )
        } else {
            ACCENT_PRESETS
                .iter()
                .find(|(k, _, _, _)| *k == s.accent)
                .map(|(_, _, a, b)| (hex(a), hex(b)))
                .unwrap_or_else(|| (hex("#8B5CF6"), hex("#A78BFA")))
        };

        let light_surface = luminance(bg1) > 0.45;
        let icon_surface = blend(bg1, accent, if light_surface { 0.14 } else { 0.16 });
        let icon_fg = readable_accent(blend(accent2, tx1, 0.55), icon_surface, light_surface);
        let icon_border = readable_border(blend(accent, tx1, 0.2), bg1, light_surface);

        Self::finalize(
            bg0, bg1, bg2, bg3, bg4, tx1, tx2, tx3, accent, accent2,
            icon_surface, icon_fg, icon_border, light_surface, has_backdrop, panel_alpha, radius,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn finalize(
        bg0: Color32,
        bg1: Color32,
        bg2: Color32,
        bg3: Color32,
        bg4: Color32,
        tx1: Color32,
        tx2: Color32,
        tx3: Color32,
        accent: Color32,
        accent2: Color32,
        icon_surface: Color32,
        icon_fg: Color32,
        icon_border: Color32,
        light_surface: bool,
        has_backdrop: bool,
        panel_alpha: u8,
        radius: f32,
    ) -> Self {
        // Lift secondary/muted/accent text legibility over translucent artwork while keeping
        // a clear 3-tier hierarchy (tx1 primary > tx2 secondary > tx3 metadata).
        let accent = readable_accent(accent, bg1, light_surface);
        let accent2_base = readable_accent(accent2, bg1, light_surface);
        let (tx2, tx3, accent2) = if has_backdrop && panel_alpha < 195 {
            let t = ((195 - panel_alpha) as f32 / 145.0).clamp(0.0, 1.0);
            let m = ensure_contrast(blend(tx2, tx1, 0.28 * t), bg1, tx1, 7.0);
            let s = ensure_contrast(blend(tx3, tx1, 0.40 * t), bg1, tx1, 5.4);
            let a2 = ensure_contrast(blend(accent2_base, tx1, 0.36 * t), bg1, tx1, 6.8);
            (m, s, a2)
        } else {
            (
                ensure_contrast(tx2, bg1, tx1, 6.0),
                ensure_contrast(tx3, bg1, tx1, 4.6),
                ensure_contrast(accent2_base, bg1, tx1, 5.2),
            )
        };
        let ink = if light_surface { Color32::from_rgb(10, 13, 20) } else { Color32::WHITE };
        let border = if light_surface && has_backdrop {
            with_alpha(blend(bg1, ink, 0.36), 185)
        } else {
            blend(bg1, ink, if has_backdrop { 0.17 } else { 0.11 })
        };
        let border_strong = if light_surface && has_backdrop {
            with_alpha(blend(bg1, ink, 0.50), 218)
        } else {
            blend(bg1, ink, if has_backdrop { 0.28 } else { 0.18 })
        };
        let btn_bg_solid = blend(bg2, bg3, 0.22);
        let btn_bg = if has_backdrop {
            with_alpha(btn_bg_solid, if light_surface { 190 } else { 182 })
        } else {
            btn_bg_solid
        };
        let btn_bg_hover = if has_backdrop {
            with_alpha(bg3, if light_surface { 222 } else { 216 })
        } else {
            bg3
        };
        let btn_bg_active = if has_backdrop {
            with_alpha(bg4, 236)
        } else {
            bg4
        };
        let btn_bd = readable_border(blend(bg2, ink, if light_surface && has_backdrop { 0.28 } else { 0.18 }), bg2, light_surface);
        let btn_bd_subtle = blend(bg2, ink, if light_surface && has_backdrop { 0.20 } else { 0.12 });
        let btn_bd_hover = blend(bg3, ink, 0.34);
        let btn_bd_active = blend(btn_bd_hover, accent2, 0.62);
        let btn_primary_bd = blend(accent, Color32::WHITE, 0.24);
        let btn_play_bd = blend(accent, tx1, 0.65);
        let field_bd = blend(bg2, ink, if light_surface && has_backdrop { 0.32 } else { 0.24 });
        Self {
            bg0,
            bg1,
            bg2,
            bg3,
            bg4,
            tx1,
            tx2,
            tx3,
            accent,
            accent2,
            icon_surface,
            icon_fg,
            icon_border,
            light_surface,
            has_backdrop,
            panel_alpha,
            radius,
            border,
            border_strong,
            btn_bg,
            btn_bg_hover,
            btn_bg_active,
            btn_bd,
            btn_bd_subtle,
            btn_bd_hover,
            btn_bd_active,
            btn_primary_bd,
            btn_play_bd,
            field_bd,
            good: if light_surface { hex("#146c35") } else if has_backdrop { hex("#4ade80") } else { hex("#34d399") },
            warn: if light_surface { hex("#9a4206") } else if has_backdrop { hex("#fcd34d") } else { hex("#fbbf24") },
            bad: if light_surface { hex("#a61b1b") } else if has_backdrop { hex("#fca5a5") } else { hex("#f87171") },
        }
    }

    /// Slightly denser glass fill for top navigation & bottom player chrome so controls,
    /// labels, and playback timestamps remain effortlessly readable over busy artwork edges.
    pub fn chrome_fill(&self) -> Color32 {
        let a = if self.has_backdrop {
            let base = self.panel_fill().a();
            if self.light_surface {
                base.saturating_add(44).min(212)
            } else {
                base.saturating_add(58).min(218)
            }
        } else {
            255
        };
        with_alpha(self.bg1, a)
    }

    /// Surface fill honoring `panelAlpha` when an artwork/wallpaper sits behind it.
    /// On bright (`light_surface`) artwork we avoid an opaque white scrim so the
    /// cover remains clearly visible while dark ink keeps crisp legibility.
    pub fn panel_fill(&self) -> Color32 {
        let a = if self.has_backdrop && self.light_surface {
            if self.panel_alpha >= 245 {
                self.panel_alpha
            } else {
                ((self.panel_alpha as f32) * 0.56 + 52.0)
                    .round()
                    .clamp(88.0, 166.0) as u8
            }
        } else {
            self.panel_alpha
        };
        with_alpha(self.bg1, a)
    }

    pub fn card_fill(&self) -> Color32 {
        let a = if self.has_backdrop {
            let base = self.panel_fill().a();
            if self.light_surface {
                base.saturating_add(24).clamp(112, 198)
            } else {
                base.saturating_add(34).clamp(118, 208)
            }
        } else {
            255
        };
        with_alpha(self.bg2, a)
    }

    pub fn lerp(a: &Self, b: &Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        if t <= 0.0 { return *a; }
        if t >= 1.0 { return *b; }
        Self {
            bg0: blend(a.bg0, b.bg0, t),
            bg1: blend(a.bg1, b.bg1, t),
            bg2: blend(a.bg2, b.bg2, t),
            bg3: blend(a.bg3, b.bg3, t),
            bg4: blend(a.bg4, b.bg4, t),
            tx1: blend(a.tx1, b.tx1, t),
            tx2: blend(a.tx2, b.tx2, t),
            tx3: blend(a.tx3, b.tx3, t),
            accent: blend(a.accent, b.accent, t),
            accent2: blend(a.accent2, b.accent2, t),
            icon_surface: blend(a.icon_surface, b.icon_surface, t),
            icon_fg: blend(a.icon_fg, b.icon_fg, t),
            icon_border: blend(a.icon_border, b.icon_border, t),
            light_surface: b.light_surface,
            has_backdrop: b.has_backdrop,
            panel_alpha: egui::lerp(a.panel_alpha as f32..=b.panel_alpha as f32, t).round() as u8,
            radius: egui::lerp(a.radius..=b.radius, t),
            border: blend(a.border, b.border, t),
            border_strong: blend(a.border_strong, b.border_strong, t),
            btn_bg: blend(a.btn_bg, b.btn_bg, t),
            btn_bg_hover: blend(a.btn_bg_hover, b.btn_bg_hover, t),
            btn_bg_active: blend(a.btn_bg_active, b.btn_bg_active, t),
            btn_bd: blend(a.btn_bd, b.btn_bd, t),
            btn_bd_subtle: blend(a.btn_bd_subtle, b.btn_bd_subtle, t),
            btn_bd_hover: blend(a.btn_bd_hover, b.btn_bd_hover, t),
            btn_bd_active: blend(a.btn_bd_active, b.btn_bd_active, t),
            btn_primary_bd: blend(a.btn_primary_bd, b.btn_primary_bd, t),
            btn_play_bd: blend(a.btn_play_bd, b.btn_play_bd, t),
            field_bd: blend(a.field_bd, b.field_bd, t),
            good: blend(a.good, b.good, t),
            warn: blend(a.warn, b.warn, t),
            bad: blend(a.bad, b.bad, t),
        }
    }

    pub fn apply_visuals(&self, ctx: &egui::Context) {
        let mut style = (*ctx.global_style()).clone();
        let mut v = if self.light_surface { Visuals::light() } else { Visuals::dark() };
        v.panel_fill = self.bg0;
        v.window_fill = self.bg1;
        v.extreme_bg_color = self.bg0;
        v.faint_bg_color = self.bg2;
        v.window_stroke = Stroke::new(1.0, self.border_strong);
        let r = self.radius.round() as u8;
        v.window_corner_radius = CornerRadius::same(r.max(8));
        v.menu_corner_radius = CornerRadius::same(10);
        v.popup_shadow = egui::epaint::Shadow {
            offset: [0, 8],
            blur: 20,
            spread: 0,
            color: Color32::from_black_alpha(if self.light_surface { 42 } else { 115 }),
        };
        v.selection.bg_fill = with_alpha(self.accent, 110);
        v.selection.stroke = Stroke::new(1.0, self.accent2);
        v.hyperlink_color = self.accent2;
        v.override_text_color = Some(self.tx1);

        let btn_r = CornerRadius::same(r.min(9).max(5));
        for (ws, fill, stroke) in [
            (&mut v.widgets.noninteractive, self.bg1, self.border),
            (&mut v.widgets.inactive, self.btn_bg, self.btn_bd),
            (&mut v.widgets.hovered, self.btn_bg_hover, self.btn_bd_hover),
            (&mut v.widgets.active, self.btn_bg_active, self.btn_bd_active),
            (&mut v.widgets.open, self.btn_bg_hover, self.accent),
        ] {
            ws.bg_fill = fill;
            ws.weak_bg_fill = fill;
            ws.bg_stroke = Stroke::new(1.0, stroke);
            ws.fg_stroke = Stroke::new(1.0, self.tx1);
            ws.corner_radius = btn_r;
        }
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, self.tx1);
        style.spacing.scroll.fade.strength = 0.0;
        style.spacing.scroll.fade.size = 0.0;
        style.visuals = v;
        ctx.set_global_style(style);
    }
}

#[derive(Clone, Copy, Debug)]
pub struct DynamicPalette {
    pub background: Color32,
    pub panel: Color32,
    pub surface2: Color32,
    pub surface3: Color32,
    pub surface4: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub subtle: Color32,
    pub accent: Color32,
    pub accent2: Color32,
    pub icon_surface: Color32,
    pub icon_fg: Color32,
    pub icon_border: Color32,
    pub light_surface: bool,
}

/// Port of `src/artwork-theme.mjs::paletteFromPixels` with WCAG contrast enforcement.
pub fn palette_from_pixels(rgba: &[u8], allow_neutral: bool, text_mode: &str, dim_pct: u16) -> Option<DynamicPalette> {
    if rgba.len() < 4 {
        return None;
    }
    struct Bin { count: u64, r: f64, g: f64, b: f64, sat: f64 }
    let mut bins: HashMap<u16, Bin> = HashMap::new();
    let mut visible = 0u64;
    let mut scene_lum = 0.0f64;
    let (mut sr, mut sg, mut sb) = (0.0f64, 0.0f64, 0.0f64);
    let brightness = 1.0 - (dim_pct.min(100) as f64) / 100.0;

    for px in rgba.chunks_exact(4) {
        if px[3] < 128 { continue; }
        let r = (px[0] as f64 * brightness).clamp(0.0, 255.0);
        let g = (px[1] as f64 * brightness).clamp(0.0, 255.0);
        let b = (px[2] as f64 * brightness).clamp(0.0, 255.0);
        let c = Color32::from_rgb(r.round() as u8, g.round() as u8, b.round() as u8);
        let lum = luminance(c);
        visible += 1;
        scene_lum += lum;
        sr += r; sg += g; sb += b;
        if !(0.02..=0.97).contains(&lum) { continue; }
        let sat = saturation(c);
        let key = (((c.r() >> 5) as u16) << 6) | (((c.g() >> 5) as u16) << 3) | ((c.b() >> 5) as u16);
        let entry = bins.entry(key).or_insert(Bin { count: 0, r: 0.0, g: 0.0, b: 0.0, sat: 0.0 });
        entry.count += 1;
        entry.r += r;
        entry.g += g;
        entry.b += b;
        entry.sat += sat;
    }
    if visible == 0 {
        return None;
    }
    let winner = bins.values().max_by(|a, b| {
        let sa = (a.count as f64) * (a.sat / a.count as f64);
        let sb_v = (b.count as f64) * (b.sat / b.count as f64);
        sa.partial_cmp(&sb_v).unwrap_or(std::cmp::Ordering::Equal)
    });
    let dominant = match winner {
        Some(w) if w.sat / w.count as f64 >= 0.08 => Color32::from_rgb(
            (w.r / w.count as f64).round() as u8,
            (w.g / w.count as f64).round() as u8,
            (w.b / w.count as f64).round() as u8,
        ),
        _ if allow_neutral => Color32::from_rgb(
            (sr / visible as f64).round() as u8,
            (sg / visible as f64).round() as u8,
            (sb / visible as f64).round() as u8,
        ),
        _ => return None,
    };

    let avg_scene = scene_lum / visible as f64;
    let light_surface = text_mode == "dark"
        || (text_mode != "light" && (luminance(dominant) > 0.55 || avg_scene > 0.58));
    let black = Color32::from_rgb(7, 9, 13);
    let soft_light = Color32::from_rgb(224, 229, 236);
    let background = if light_surface {
        cap_light_surface(blend(dominant, soft_light, 0.30), 0.82)
    } else {
        blend(dominant, black, 0.78)
    };
    let panel = if light_surface {
        // Keep the artwork's hue and cap lightness below blinding white so translucent
        // panels visibly frame the cover instead of turning into a flat milky slab.
        cap_light_surface(blend(dominant, soft_light, 0.36), 0.79)
    } else {
        blend(dominant, black, 0.66)
    };
    let light_tx = Color32::from_rgb(250, 251, 254);
    let dark_tx = Color32::from_rgb(8, 10, 15);
    let mut text = if contrast_ratio(light_tx, panel) > contrast_ratio(dark_tx, panel) { light_tx } else { dark_tx };
    if contrast_ratio(text, panel) < 4.5 {
        text = if luminance(panel) > 0.18 { Color32::BLACK } else { Color32::WHITE };
    }
    let accent = readable_accent(dominant, panel, light_surface);
    let accent2 = readable_accent(shifted_accent(accent, light_surface), panel, light_surface);
    let icon_surface = if light_surface {
        cap_light_surface(blend(dominant, soft_light, 0.38), 0.76)
    } else {
        blend(dominant, black, 0.62)
    };
    let fg_seed = if light_surface { blend(dominant, black, 0.76) } else { blend(dominant, white_ink(), 0.78) };
    let icon_fg = readable_accent(fg_seed, icon_surface, light_surface);
    let bd_seed = if light_surface { blend(dominant, black, 0.42) } else { blend(dominant, white_ink(), 0.36) };
    let icon_border = readable_border(bd_seed, panel, light_surface);
    let step = if light_surface { black } else { white_ink() };
    let muted = if light_surface {
        ensure_contrast(blend(text, panel, 0.11), panel, text, 6.5)
    } else {
        ensure_contrast(blend(text, panel, 0.14), panel, text, 6.5)
    };
    let subtle = if light_surface {
        ensure_contrast(blend(text, panel, 0.20), panel, text, 5.0)
    } else {
        ensure_contrast(blend(text, panel, 0.24), panel, text, 4.9)
    };

    Some(DynamicPalette {
        background,
        panel,
        surface2: blend(panel, step, if light_surface { 0.08 } else { 0.06 }),
        surface3: blend(panel, step, if light_surface { 0.14 } else { 0.12 }),
        surface4: blend(panel, step, if light_surface { 0.21 } else { 0.19 }),
        text,
        muted,
        subtle,
        accent,
        accent2,
        icon_surface,
        icon_fg,
        icon_border,
        light_surface,
    })
}

fn white_ink() -> Color32 {
    Color32::from_rgb(250, 251, 253)
}

/// Caps HSL lightness on bright dynamic surfaces and adds a gentle cool-neutral depth
/// on near-achromatic white covers so glass panels stay distinct without bleaching artwork.
fn cap_light_surface(c: Color32, max_l: f64) -> Color32 {
    let (h, s, l) = rgb_to_hsl(c);
    if s < 0.08 && l > 0.74 {
        let toned = hsl_to_rgb(218.0, 0.09, l.min(max_l - 0.04));
        return blend(hsl_to_rgb(h, s, l.min(max_l)), toned, 0.62);
    }
    let keep_sat = if l > 0.72 { (s * 1.12).min(0.42) } else { s };
    hsl_to_rgb(h, keep_sat, l.min(max_l))
}

/// Adapt a foreground text color against the REAL composited local background color
/// right behind that text (`backdrop * (1 - dim)` alpha-blended with `panel_fill`).
/// 1. Keeps `fg` unchanged whenever contrast is already strong (`>= 5.2:1`).
/// 2. Pulls `fg` toward the panel's primary high-contrast ink (handles same-hue cases
///    like violet `31 tracks · Followed` sitting over a violet background patch).
/// 3. If even pure primary ink is poor (`< 3.8:1`, e.g. bright white highlight under a
///    dark theme or pitch-black area under a light theme at low `panelAlpha`), switches
///    cleanly to the opposite high-contrast ink when it achieves meaningfully higher contrast.
pub fn adapt_fg_to_backdrop(fg: Color32, bg: Color32, light_surface: bool) -> Color32 {
    let alpha = fg.a();
    if alpha < 64 {
        return fg;
    }
    let opaque_fg = Color32::from_rgb(fg.r(), fg.g(), fg.b());
    if contrast_ratio(opaque_fg, bg) >= 5.2 {
        return fg;
    }
    let light_ink = Color32::from_rgb(248, 250, 253);
    let dark_ink = Color32::from_rgb(8, 10, 15);
    let (primary, opposite) = if light_surface { (dark_ink, light_ink) } else { (light_ink, dark_ink) };

    for w in [0.28, 0.52, 0.74, 0.90, 1.0] {
        let cand = blend(opaque_fg, primary, w);
        if contrast_ratio(cand, bg) >= 5.2 {
            return with_alpha(cand, alpha);
        }
    }
    let cr_prim = contrast_ratio(primary, bg);
    let cr_opp = contrast_ratio(opposite, bg);
    let best = if cr_prim < 3.0 && cr_opp > cr_prim * 1.75 {
        opposite
    } else {
        primary
    };
    with_alpha(best, alpha)
}

fn ensure_contrast(fg: Color32, bg: Color32, fallback: Color32, min_ratio: f64) -> Color32 {
    if contrast_ratio(fg, bg) >= min_ratio {
        return fg;
    }
    for w in [0.25, 0.5, 0.75, 1.0] {
        let cand = blend(fg, fallback, w);
        if contrast_ratio(cand, bg) >= min_ratio {
            return cand;
        }
    }
    fallback
}

pub fn with_alpha(c: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
}

pub fn blend(a: Color32, b: Color32, w: f32) -> Color32 {
    let w = w.clamp(0.0, 1.0);
    let r = (a.r() as f32 * (1.0 - w) + b.r() as f32 * w).round() as u8;
    let g = (a.g() as f32 * (1.0 - w) + b.g() as f32 * w).round() as u8;
    let bl = (a.b() as f32 * (1.0 - w) + b.b() as f32 * w).round() as u8;
    let al = (a.a() as f32 * (1.0 - w) + b.a() as f32 * w).round() as u8;
    Color32::from_rgba_unmultiplied(r, g, bl, al)
}

pub fn hex(s: &str) -> Color32 {
    parse_hex(s).unwrap_or(Color32::from_rgb(139, 92, 246))
}

pub fn parse_hex(s: &str) -> Option<Color32> {
    let h = s.trim().trim_start_matches('#');
    if !h.is_ascii() || h.len() != 6 { return None; }
    let r = u8::from_str_radix(&h[0..2], 16).ok()?;
    let g = u8::from_str_radix(&h[2..4], 16).ok()?;
    let b = u8::from_str_radix(&h[4..6], 16).ok()?;
    Some(Color32::from_rgb(r, g, b))
}

pub fn to_hex(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

fn chan_lum(v: u8) -> f64 {
    let c = v as f64 / 255.0;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

pub fn luminance(c: Color32) -> f64 {
    0.2126 * chan_lum(c.r()) + 0.7152 * chan_lum(c.g()) + 0.0722 * chan_lum(c.b())
}

pub fn contrast_ratio(a: Color32, b: Color32) -> f64 {
    let la = luminance(a);
    let lb = luminance(b);
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

fn saturation(c: Color32) -> f64 {
    let r = c.r() as f64 / 255.0;
    let g = c.g() as f64 / 255.0;
    let b = c.b() as f64 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    if d == 0.0 { return 0.0; }
    let l = (max + min) / 2.0;
    d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-6)
}

fn rgb_to_hsl(c: Color32) -> (f64, f64, f64) {
    let r = c.r() as f64 / 255.0;
    let g = c.g() as f64 / 255.0;
    let b = c.b() as f64 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let mut h = 0.0;
    if d > 0.0 {
        if (max - r).abs() < 1e-9 { h = ((g - b) / d) % 6.0; }
        else if (max - g).abs() < 1e-9 { h = (b - r) / d + 2.0; }
        else { h = (r - g) / d + 4.0; }
        h *= 60.0;
        if h < 0.0 { h += 360.0; }
    }
    let l = (max + min) / 2.0;
    let s = if d > 0.0 { d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-6) } else { 0.0 };
    (h, s, l)
}

fn hsl_to_rgb(h: f64, s: f64, l: f64) -> Color32 {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = if h < 60.0 { (c, x, 0.0) }
        else if h < 120.0 { (x, c, 0.0) }
        else if h < 180.0 { (0.0, c, x) }
        else if h < 240.0 { (0.0, x, c) }
        else if h < 300.0 { (x, 0.0, c) }
        else { (c, 0.0, x) };
    Color32::from_rgb(
        ((r + m) * 255.0).clamp(0.0, 255.0).round() as u8,
        ((g + m) * 255.0).clamp(0.0, 255.0).round() as u8,
        ((b + m) * 255.0).clamp(0.0, 255.0).round() as u8,
    )
}

fn shifted_accent(c: Color32, light_surface: bool) -> Color32 {
    let (h, mut s, mut l) = rgb_to_hsl(c);
    s = s.clamp(0.45, 0.92);
    l = (l + if light_surface { -0.12 } else { 0.12 }).clamp(0.26, 0.72);
    hsl_to_rgb(h, s, l)
}

fn readable_accent(c: Color32, panel: Color32, light_surface: bool) -> Color32 {
    if contrast_ratio(c, panel) >= 4.5 { return c; }
    let target = if light_surface { Color32::from_rgb(10, 12, 16) } else { Color32::from_rgb(250, 250, 252) };
    for w in [0.2, 0.35, 0.5, 0.65, 0.8] {
        let cand = blend(c, target, w);
        if contrast_ratio(cand, panel) >= 4.5 { return cand; }
    }
    target
}

fn readable_border(c: Color32, panel: Color32, light_surface: bool) -> Color32 {
    let (h, s, l) = rgb_to_hsl(c);
    let calm = hsl_to_rgb(h, s.min(0.34), l);
    if contrast_ratio(calm, panel) >= 1.9 { return calm; }
    let target = if light_surface { Color32::from_rgb(15, 20, 30) } else { Color32::from_rgb(242, 245, 250) };
    for w in [0.16, 0.3, 0.45, 0.6] {
        let cand = blend(calm, target, w);
        if contrast_ratio(cand, panel) >= 1.9 { return cand; }
    }
    blend(panel, target, 0.42)
}

#[cfg(target_os = "windows")]
fn system_font_face(candidates: &[(&str, u32)]) -> Option<(Vec<u8>, u32)> {
    let dir = std::env::var_os("WINDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| "C:\\Windows".into())
        .join("Fonts");
    for &(name, want_idx) in candidates {
        if let Ok(bytes) = std::fs::read(dir.join(name)) {
            let idx = clamp_ttc_index(&bytes, want_idx);
            return Some((bytes, idx));
        }
    }
    None
}

#[cfg(target_os = "linux")]
fn linux_font_index() -> &'static HashMap<String, std::path::PathBuf> {
    static INDEX: std::sync::OnceLock<HashMap<String, std::path::PathBuf>> = std::sync::OnceLock::new();
    INDEX.get_or_init(|| {
        let mut map = HashMap::new();
        let mut roots = vec![
            std::path::PathBuf::from("/usr/share/fonts"),
            std::path::PathBuf::from("/usr/local/share/fonts"),
        ];
        if let Some(data) = dirs::data_local_dir() {
            roots.push(data.join("fonts"));
        }
        if let Some(home) = dirs::home_dir() {
            roots.push(home.join(".fonts"));
        }
        for root in roots {
            if !root.is_dir() {
                continue;
            }
            for entry in walkdir::WalkDir::new(root).follow_links(true).into_iter().filter_map(Result::ok) {
                if !entry.file_type().is_file() {
                    continue;
                }
                let fname = entry.file_name().to_string_lossy().to_ascii_lowercase();
                if fname.ends_with(".ttf") || fname.ends_with(".otf") || fname.ends_with(".ttc") {
                    map.entry(fname).or_insert_with(|| entry.into_path());
                }
            }
        }
        map
    })
}

#[cfg(target_os = "linux")]
fn system_font_face(candidates: &[(&str, u32)]) -> Option<(Vec<u8>, u32)> {
    let index = linux_font_index();
    for &(name, want_idx) in candidates {
        if let Some(path) = index.get(&name.to_ascii_lowercase()) {
            if let Ok(bytes) = std::fs::read(path) {
                let idx = clamp_ttc_index(&bytes, want_idx);
                return Some((bytes, idx));
            }
        }
    }
    None
}

/// Clamp a requested TTC collection face index to the actual number of faces inside `bytes`.
fn clamp_ttc_index(bytes: &[u8], want_idx: u32) -> u32 {
    if bytes.get(0..4) == Some(b"ttcf") {
        if let Some(b) = bytes.get(8..12) {
            let count = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
            if count > 0 && want_idx < count {
                return want_idx;
            }
        }
    }
    0
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct FontLineMetrics {
    pub ascent: f32,
    pub descent: f32,
    pub leading: f32,
    pub cap_height: Option<f32>,
}

impl FontLineMetrics {
    pub fn row_height(self) -> f32 {
        self.ascent - self.descent + self.leading
    }
}

/// Parse normalized (per-em) vertical line metrics from a TrueType/OpenType TTF or TTC face,
/// mirroring `skrifa::metrics::Metrics::new` (`OS/2` `USE_TYPO_METRICS` bit `0x80`, else `hhea`).
pub(crate) fn parse_font_line_metrics(bytes: &[u8], face_index: u32) -> Option<FontLineMetrics> {
    let u16_be = |o: usize| -> Option<u16> {
        let b = bytes.get(o..o + 2)?;
        Some(u16::from_be_bytes([b[0], b[1]]))
    };
    let i16_be = |o: usize| -> Option<i16> {
        let b = bytes.get(o..o + 2)?;
        Some(i16::from_be_bytes([b[0], b[1]]))
    };
    let u32_be = |o: usize| -> Option<u32> {
        let b = bytes.get(o..o + 4)?;
        Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    };

    let sfnt_off = if bytes.get(0..4) == Some(b"ttcf") {
        let count = u32_be(8)?;
        let idx = if count > 0 && face_index < count { face_index } else { 0 };
        u32_be(12 + idx as usize * 4)? as usize
    } else {
        0
    };

    let num_tables = u16_be(sfnt_off + 4)? as usize;
    let mut head_o = None;
    let mut hhea_o = None;
    let mut os2_o = None;
    for i in 0..num_tables {
        let rec = sfnt_off + 12 + i * 16;
        let tag = bytes.get(rec..rec + 4)?;
        let off = u32_be(rec + 8)? as usize;
        match tag {
            b"head" => head_o = Some(off),
            b"hhea" => hhea_o = Some(off),
            b"OS/2" => os2_o = Some(off),
            _ => {}
        }
    }
    let upem = u16_be(head_o? + 18)? as f32;
    if upem <= 0.0 {
        return None;
    }

    let mut asc = 0.0f32;
    let mut desc = 0.0f32;
    let mut lead = 0.0f32;
    let mut cap_height = None;
    let mut used_typo = false;

    if let Some(o2) = os2_o {
        let ver = u16_be(o2).unwrap_or(0);
        let fs_sel = u16_be(o2 + 62).unwrap_or(0);
        if (fs_sel & 0x0080) != 0 {
            if let (Some(a), Some(d), Some(l)) = (i16_be(o2 + 68), i16_be(o2 + 70), i16_be(o2 + 72)) {
                asc = a as f32 / upem;
                desc = d as f32 / upem;
                lead = l as f32 / upem;
                used_typo = true;
            }
        }
        if ver >= 2 {
            if let Some(cap) = i16_be(o2 + 88) {
                if cap > 0 {
                    cap_height = Some(cap as f32 / upem);
                }
            }
        }
    }
    if !used_typo {
        if let Some(hh) = hhea_o {
            asc = i16_be(hh + 4)? as f32 / upem;
            desc = i16_be(hh + 6)? as f32 / upem;
            lead = i16_be(hh + 8)? as f32 / upem;
        }
    }
    if asc == 0.0 && desc == 0.0 {
        return None;
    }
    Some(FontLineMetrics { ascent: asc, descent: desc, leading: lead, cap_height })
}

/// Compute the exact `(scale, y_offset_factor)` `FontTweak` that locks `fallback`'s baseline
/// directly onto `primary`'s baseline inside `epaint 0.37`'s mixed-font row layout:
///   Y_base_P = a_p * s_p + s_p * y_p
///   Y_base_F = a_f * s_f + 0.5 * (H_p - H_f) + s_f * y_f
/// Solving `Y_base_F == Y_base_P` guarantees zero vertical drift for any Windows CJK/Cyrillic/
/// symbol fallback font (`Yu Gothic`, `Meiryo`, `MS Gothic`, `Malgun`, `YaHei`, `Segoe UI`).
pub(crate) fn calibrate_fallback_tweak(
    primary: FontLineMetrics,
    primary_scale: f32,
    primary_y_off: f32,
    fallback: FontLineMetrics,
    scale_range: (f32, f32),
    optical_y_nudge: f32,
) -> (f32, f32) {
    let fallback_scale = match (primary.cap_height, fallback.cap_height) {
        (Some(cp), Some(cf)) if cf > 0.1 => ((cp * primary_scale) / cf).clamp(scale_range.0, scale_range.1),
        _ => 1.0f32.clamp(scale_range.0, scale_range.1),
    };
    let a_p = primary.ascent * primary_scale;
    let h_p = primary.row_height() * primary_scale;
    let y_base_p = a_p + primary_scale * primary_y_off;

    let a_f = fallback.ascent * fallback_scale;
    let h_f = fallback.row_height() * fallback_scale;
    let y_base_f_raw = a_f + 0.5 * (h_p - h_f);
    let y_off = (y_base_p - y_base_f_raw) / fallback_scale.max(0.01) + optical_y_nudge;
    (fallback_scale, y_off)
}

const ICON_FONT_BYTES: &[u8] = include_bytes!("../assets/anime-icons.ttf");
const UI_FONT_REGULAR_BYTES: &[u8] = include_bytes!("../assets/PlusJakartaSans-Bold.ttf");
const UI_FONT_BOLD_BYTES: &[u8] = include_bytes!("../assets/PlusJakartaSans-ExtraBold.ttf");
const MONO_FONT_BYTES: &[u8] = include_bytes!("../assets/JetBrainsMono-Bold.ttf");

/// Vertical tweak & fuller scale so Plus Jakarta Sans Bold/ExtraBold (asc=1038, desc=-222,
/// cap=745) renders thicker, punchier global typography while staying optically centered.
const JAKARTA_Y_OFFSET: f32 = -0.025;
const JAKARTA_SCALE: f32 = 1.03;
const MONO_Y_OFFSET: f32 = -0.01;
const MONO_SCALE: f32 = 0.99;

static FONT_EPOCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Monotonic counter bumped whenever the active font definitions are rebuilt or hot-swapped
/// so cached optical text/icon alignment metrics auto-invalidate immediately.
pub fn font_epoch() -> u64 {
    FONT_EPOCH.load(std::sync::atomic::Ordering::Relaxed)
}

pub const FONT_PRESETS: &[(&str, &str)] = &[
    ("jakarta", "Plus Jakarta Sans (default)"),
    #[cfg(target_os = "windows")]
    ("system", "Segoe UI (system)"),
    #[cfg(not(target_os = "windows"))]
    ("system", "System Sans"),
];

/// Compute normalized optical centering offsets `(ox, oy)` for every glyph in
/// `anime-icons.ttf` from its TrueType `glyf` ink bounding box. Older base glyphs
/// are origin-anchored at `(0, 0)` while newer audio glyphs are centered at
/// `(upem/2, upem/2)` — compensating per-glyph aligns every icon column to the sub-pixel.
fn parse_icon_optical_table(ttf: &[u8]) -> HashMap<char, (f32, f32)> {
    let mut map = HashMap::new();
    let u16_be = |off: usize| -> Option<u16> {
        let b = ttf.get(off..off + 2)?;
        Some(u16::from_be_bytes([b[0], b[1]]))
    };
    let i16_be = |off: usize| -> Option<i16> {
        let b = ttf.get(off..off + 2)?;
        Some(i16::from_be_bytes([b[0], b[1]]))
    };
    let u32_be = |off: usize| -> Option<u32> {
        let b = ttf.get(off..off + 4)?;
        Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    };

    let Some(num_tables) = u16_be(4) else { return map };
    let mut tables: HashMap<[u8; 4], (usize, usize)> = HashMap::new();
    for i in 0..num_tables as usize {
        let o = 12 + i * 16;
        let Some(tag_b) = ttf.get(o..o + 4) else { break };
        let (Some(off), Some(len)) = (u32_be(o + 8), u32_be(o + 12)) else { break };
        tables.insert([tag_b[0], tag_b[1], tag_b[2], tag_b[3]], (off as usize, len as usize));
    }
    let (Some(&(head_o, _)), Some(&(hhea_o, _)), Some(&(hmtx_o, _)), Some(&(cmap_o, _)), Some(&(loca_o, _)), Some(&(glyf_o, _))) = (
        tables.get(b"head"),
        tables.get(b"hhea"),
        tables.get(b"hmtx"),
        tables.get(b"cmap"),
        tables.get(b"loca"),
        tables.get(b"glyf"),
    ) else {
        return map;
    };
    let (Some(upem), Some(loca_fmt)) = (u16_be(head_o + 18), i16_be(head_o + 50)) else { return map };
    if upem == 0 { return map; }
    let (Some(asc), Some(desc), Some(num_hmetrics)) = (i16_be(hhea_o + 4), i16_be(hhea_o + 6), u16_be(hhea_o + 34)) else {
        return map;
    };
    if num_hmetrics == 0 { return map; }
    let mid_y = (asc as f32 + desc as f32) * 0.5;
    let upem_f = upem as f32;

    // Locate cmap format 4 subtable
    let Some(nsub) = u16_be(cmap_o + 2) else { return map };
    let mut sub_o = None;
    for i in 0..nsub as usize {
        if let Some(rel) = u32_be(cmap_o + 4 + i * 8 + 4) {
            let so = cmap_o.saturating_add(rel as usize);
            if u16_be(so) == Some(4) {
                sub_o = Some(so);
                break;
            }
        }
    }
    let Some(so) = sub_o else { return map };
    let Some(seg_x2) = u16_be(so + 6) else { return map };
    let segs = (seg_x2 / 2) as usize;
    let end_o = so + 14;
    let start_o = end_o + segs * 2 + 2;
    let delta_o = start_o + segs * 2;
    let range_o = delta_o + segs * 2;

    let glyph_loc = |gid: usize| -> Option<usize> {
        if loca_fmt == 0 {
            u16_be(loca_o + gid * 2).map(|v| v as usize * 2)
        } else {
            u32_be(loca_o + gid * 4).map(|v| v as usize)
        }
    };

    for i in 0..segs {
        let (Some(s), Some(e), Some(delta), Some(ro)) = (
            u16_be(start_o + i * 2),
            u16_be(end_o + i * 2),
            i16_be(delta_o + i * 2),
            u16_be(range_o + i * 2),
        ) else {
            break;
        };
        if s == 0xFFFF || e < s { continue; }
        for cp in s..=e {
            if !(0xE000..=0xF8FF).contains(&cp) { continue; }
            let gid = if ro == 0 {
                (cp as i32 + delta as i32).rem_euclid(65536) as usize
            } else {
                let idx = range_o + i * 2 + ro as usize + (cp - s) as usize * 2;
                match u16_be(idx) {
                    Some(0) | None => 0,
                    Some(g) => (g as i32 + delta as i32).rem_euclid(65536) as usize,
                }
            };
            if gid == 0 { continue; }
            let Some(adv) = u16_be(hmtx_o + gid.min(num_hmetrics as usize - 1) * 4) else { continue };
            let (Some(l0), Some(l1)) = (glyph_loc(gid), glyph_loc(gid + 1)) else { continue };
            if l1 <= l0 { continue; }
            let go = glyf_o + l0;
            let (Some(x_min), Some(y_min), Some(x_max), Some(y_max)) =
                (i16_be(go + 2), i16_be(go + 4), i16_be(go + 6), i16_be(go + 8))
            else {
                continue;
            };
            let cx = (x_min as f32 + x_max as f32) * 0.5;
            let cy = (y_min as f32 + y_max as f32) * 0.5;
            // Screen X goes right (+), screen Y goes down (+), font Y goes up (+).
            let ox = (adv as f32 * 0.5 - cx) / upem_f;
            let oy = (cy - mid_y) / upem_f;
            if let Some(ch) = char::from_u32(cp as u32) {
                map.insert(ch, (ox, oy));
            }
        }
    }
    map
}

/// Pixel offset computed from TrueType `glyf` bbox (retained as reference/diagnostic;
/// `widgets::paint_icon_centered` centers directly on `epaint`'s rasterized `galley.mesh_bounds`).
#[allow(dead_code)]
pub fn icon_optical_offset(code: &str, size: f32) -> egui::Vec2 {
    static TABLE: std::sync::OnceLock<HashMap<char, (f32, f32)>> = std::sync::OnceLock::new();
    let table = TABLE.get_or_init(|| parse_icon_optical_table(ICON_FONT_BYTES));
    let Some(ch) = code.chars().next() else { return egui::Vec2::ZERO };
    match table.get(&ch) {
        Some(&(ox, oy)) => egui::Vec2::new(ox * size, oy * size),
        None => egui::Vec2::ZERO,
    }
}

/// Build `FontDefinitions` using the embedded SIL OFL `Plus Jakarta Sans` UI font
/// (+ `JetBrains Mono` for tabular timestamps/durations/logs), Windows CJK fallbacks
/// for Japanese/Korean/Chinese track titles, and the 109-glyph `anime-icons.ttf` vector icons.
pub fn build_font_definitions(font_preset: &str) -> FontDefinitions {
    FONT_EPOCH.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut fonts = FontDefinitions::default();

    #[cfg(target_os = "windows")]
    let (segoe_raw, segoe_bold_raw) = (
        system_font_face(&[("seguisb.ttf", 0), ("segoeui.ttf", 0)]),
        system_font_face(&[("segoeuib.ttf", 0), ("seguisb.ttf", 0)]),
    );
    #[cfg(target_os = "linux")]
    let (segoe_raw, segoe_bold_raw) = (
        system_font_face(&[
            ("Inter-SemiBold.ttf", 0),
            ("Ubuntu-M.ttf", 0),
            ("Ubuntu-R.ttf", 0),
            ("Cantarell-Bold.otf", 0),
            ("Cantarell-Regular.otf", 0),
            ("NotoSans-SemiBold.ttf", 0),
            ("NotoSans-Regular.ttf", 0),
            ("DejaVuSans.ttf", 0),
            ("LiberationSans-Regular.ttf", 0),
        ]),
        system_font_face(&[
            ("Inter-Bold.ttf", 0),
            ("Ubuntu-B.ttf", 0),
            ("Cantarell-Bold.otf", 0),
            ("NotoSans-Bold.ttf", 0),
            ("DejaVuSans-Bold.ttf", 0),
            ("LiberationSans-Bold.ttf", 0),
        ]),
    );
    let use_system = font_preset == "system" && segoe_raw.is_some();

    let jakarta_metrics = parse_font_line_metrics(UI_FONT_REGULAR_BYTES, 0).unwrap_or(FontLineMetrics {
        ascent: 1.038,
        descent: -0.222,
        leading: 0.0,
        cap_height: Some(0.745),
    });
    let segoe_metrics = segoe_raw
        .as_ref()
        .and_then(|(b, idx)| parse_font_line_metrics(b, *idx));

    let (primary_metrics, primary_scale, primary_y_off) = if use_system {
        (
            segoe_metrics.unwrap_or(FontLineMetrics {
                ascent: 1.079,
                descent: -0.251,
                leading: 0.0,
                cap_height: Some(0.700),
            }),
            1.0,
            TEXT_Y_OFFSET,
        )
    } else {
        (jakarta_metrics, JAKARTA_SCALE, JAKARTA_Y_OFFSET)
    };

    // Primary embedded Plus Jakarta Sans (calibrated as fallback if user selects "system")
    let (jak_scale, jak_y_off) = if use_system {
        calibrate_fallback_tweak(primary_metrics, primary_scale, primary_y_off, jakarta_metrics, (0.94, 1.06), 0.0)
    } else {
        (JAKARTA_SCALE, JAKARTA_Y_OFFSET)
    };
    let mut jakarta_reg = FontData::from_static(UI_FONT_REGULAR_BYTES);
    jakarta_reg.tweak.y_offset_factor = jak_y_off;
    jakarta_reg.tweak.scale = jak_scale;
    fonts.font_data.insert("jakarta".into(), Arc::new(jakarta_reg));

    let mut jakarta_bold = FontData::from_static(UI_FONT_BOLD_BYTES);
    jakarta_bold.tweak.y_offset_factor = jak_y_off;
    jakarta_bold.tweak.scale = jak_scale;
    fonts.font_data.insert("jakarta-bold".into(), Arc::new(jakarta_bold));

    let mut jb_mono = FontData::from_static(MONO_FONT_BYTES);
    jb_mono.tweak.y_offset_factor = MONO_Y_OFFSET;
    jb_mono.tweak.scale = MONO_SCALE;
    fonts.font_data.insert("jetbrains-mono".into(), Arc::new(jb_mono));

    let mut insert_calibrated = |name: &str,
                                 raw: Option<(Vec<u8>, u32)>,
                                 as_primary: bool,
                                 scale_range: (f32, f32),
                                 optical_y_nudge: f32|
     -> bool {
        let Some((bytes, idx)) = raw else { return false };
        let (sc, y_off) = if as_primary {
            (1.0, TEXT_Y_OFFSET)
        } else if let Some(fm) = parse_font_line_metrics(&bytes, idx) {
            calibrate_fallback_tweak(
                primary_metrics,
                primary_scale,
                primary_y_off,
                fm,
                scale_range,
                optical_y_nudge,
            )
        } else {
            (1.0, primary_y_off)
        };
        let mut data = FontData::from_owned(bytes);
        data.index = idx;
        data.tweak.scale = sc;
        data.tweak.y_offset_factor = y_off;
        fonts.font_data.insert(name.to_string(), Arc::new(data));
        true
    };

    // Latin/Cyrillic/Greek system fallback (`Segoe UI Semibold`/`Bold`)
    let segoe = insert_calibrated("segoe", segoe_raw, use_system, (0.96, 1.07), 0.0);
    let segoe_bold = insert_calibrated("segoe-bold", segoe_bold_raw, use_system, (0.96, 1.07), 0.0);

    // CJK fallbacks: Windows UI `.ttc` faces or Linux Noto Sans CJK / WenQuanYi,
    // dynamically baseline-locked to the active primary font (`jakarta` or system sans).
    #[cfg(target_os = "windows")]
    let (jp_raw, kr_raw, cn_raw, sym_raw, fluent_raw) = (
        system_font_face(&[
            ("meiryob.ttc", 1),
            ("YuGothB.ttc", 1),
            ("meiryo.ttc", 1),
            ("YuGothM.ttc", 1),
            ("msgothic.ttc", 1),
        ]),
        system_font_face(&[("malgunbd.ttf", 0), ("malgun.ttf", 0)]),
        system_font_face(&[("msyhbd.ttc", 1), ("msyh.ttc", 1)]),
        system_font_face(&[("seguisym.ttf", 0)]),
        system_font_face(&[("SegoeIcons.ttf", 0), ("segmdl2.ttf", 0)]),
    );
    #[cfg(target_os = "linux")]
    let (jp_raw, kr_raw, cn_raw, sym_raw, fluent_raw) = (
        system_font_face(&[
            ("NotoSansCJK-Bold.ttc", 0),
            ("NotoSansCJK-Regular.ttc", 0),
            ("NotoSansJP-Bold.otf", 0),
            ("NotoSansJP-Regular.otf", 0),
            ("wqy-zenhei.ttc", 0),
        ]),
        system_font_face(&[
            ("NotoSansCJK-Bold.ttc", 1),
            ("NotoSansCJK-Regular.ttc", 1),
            ("NotoSansKR-Bold.otf", 0),
            ("NotoSansKR-Regular.otf", 0),
        ]),
        system_font_face(&[
            ("NotoSansCJK-Bold.ttc", 2),
            ("NotoSansCJK-Regular.ttc", 2),
            ("NotoSansSC-Bold.otf", 0),
            ("NotoSansSC-Regular.otf", 0),
            ("wqy-zenhei.ttc", 0),
        ]),
        system_font_face(&[
            ("NotoSansSymbols2-Regular.ttf", 0),
            ("NotoSansSymbols-Regular.ttf", 0),
            ("DejaVuSans.ttf", 0),
        ]),
        None,
    );
    #[cfg(target_os = "windows")]
    let (jp_scale, kr_scale, cn_scale, cjk_y_nudge) = ((0.94, 1.02), (0.93, 0.99), (0.94, 1.02), 0.0f32);
    #[cfg(target_os = "linux")]
    // Noto Sans CJK glyphs fill ~92% of the em-box (extending ~0.12em below Latin baseline);
    // slightly compacting scale + lifting optically by -0.05em locks CJK optical midpoints onto Latin.
    let (jp_scale, kr_scale, cn_scale, cjk_y_nudge) = ((0.88, 0.93), (0.88, 0.93), (0.88, 0.93), -0.05f32);

    let jp = insert_calibrated("cjk-jp", jp_raw, false, jp_scale, cjk_y_nudge);
    let kr = insert_calibrated("cjk-kr", kr_raw, false, kr_scale, cjk_y_nudge);
    let cn = insert_calibrated("cjk-cn", cn_raw, false, cn_scale, cjk_y_nudge);
    let symbols = insert_calibrated("symbols", sym_raw, false, (0.95, 1.05), 0.0);
    let fluent = insert_calibrated("fluent", fluent_raw, false, (1.0, 1.0), 0.0);

    fonts.font_data.insert(
        "anime-icons".to_string(),
        Arc::new(FontData::from_static(ICON_FONT_BYTES)),
    );

    let use_system = font_preset == "system" && segoe;

    let prop = fonts.families.entry(FontFamily::Proportional).or_default();
    if use_system {
        prop.insert(0, "jakarta".into());
        prop.insert(0, "segoe".into());
    } else {
        if segoe { prop.insert(0, "segoe".into()); }
        prop.insert(0, "jakarta".into());
    }
    if jp { prop.push("cjk-jp".into()); }
    if kr { prop.push("cjk-kr".into()); }
    if cn { prop.push("cjk-cn".into()); }
    if symbols { prop.push("symbols".into()); }
    let prop_snapshot = prop.clone();

    let mut bold_fam = Vec::new();
    if use_system && segoe_bold {
        bold_fam.push("segoe-bold".into());
        bold_fam.push("jakarta-bold".into());
    } else {
        bold_fam.push("jakarta-bold".into());
        if segoe_bold { bold_fam.push("segoe-bold".into()); }
    }
    bold_fam.extend(prop_snapshot.iter().cloned());
    fonts.families.insert(FontFamily::Name(BOLD.into()), bold_fam);

    let mono = fonts.families.entry(FontFamily::Monospace).or_default();
    mono.insert(0, "jetbrains-mono".into());
    if jp { mono.push("cjk-jp".into()); }
    if kr { mono.push("cjk-kr".into()); }
    if cn { mono.push("cjk-cn".into()); }
    if symbols { mono.push("symbols".into()); }

    let mut icon_fam = vec!["anime-icons".to_string()];
    if fluent { icon_fam.push("fluent".into()); }
    icon_fam.extend(prop_snapshot);
    fonts.families.insert(FontFamily::Name(ICONS.into()), icon_fam);

    fonts
}

/// Hot-swap the UI font family without rebuilding global spacing/scroll styles.
pub fn apply_font_preset(ctx: &egui::Context, font_preset: &str) {
    ctx.set_fonts(build_font_definitions(font_preset));
}

/// Install Music Player typography (`Plus Jakarta Sans` + `JetBrains Mono` + CJK fallback +
/// embedded 109-glyph `anime-icons.ttf`) and base egui spacing/style.
pub fn install_fonts_and_style(ctx: &egui::Context, palette: &Palette, font_preset: &str) {
    ctx.set_fonts(build_font_definitions(font_preset));

    let mut style = (*ctx.global_style()).clone();
    style.text_styles = [
        (TextStyle::Heading, FontId::new(22.0, FontFamily::Name(BOLD.into()))),
        (TextStyle::Body, FontId::new(13.5, FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::new(12.5, FontFamily::Monospace)),
        (TextStyle::Button, FontId::new(13.0, FontFamily::Proportional)),
        (TextStyle::Small, FontId::new(11.5, FontFamily::Proportional)),
    ]
    .into();
    style.spacing.item_spacing = egui::vec2(7.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.interact_size.y = CONTROL_H;
    style.interaction.selectable_labels = false;
    style.spacing.scroll = egui::style::ScrollStyle {
        floating: true,
        bar_width: 7.0,
        floating_width: 4.5,
        floating_allocated_width: 12.0,
        bar_inner_margin: 3.0,
        bar_outer_margin: 3.0,
        handle_min_length: 34.0,
        foreground_color: true,
        dormant_background_opacity: 0.0,
        active_background_opacity: 0.10,
        interact_background_opacity: 0.24,
        dormant_handle_opacity: 0.22,
        active_handle_opacity: 0.42,
        interact_handle_opacity: 0.68,
        // Disable egui 0.37's default dark top/bottom/side ScrollArea fade everywhere
        // (edge fades are drawn exclusively on the Quick Picks horizontal rail).
        fade: egui::style::ScrollFadeStyle {
            strength: 0.0,
            size: 0.0,
        },
        ..egui::style::ScrollStyle::floating()
    };
    ctx.set_global_style(style);
    palette.apply_visuals(ctx);
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}

pub fn icon_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(ICONS.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artwork_palette_enforces_wcag_contrast() {
        let mut rgba = Vec::with_capacity(48 * 48 * 4);
        for _ in 0..(48 * 48) {
            rgba.extend_from_slice(&[196, 62, 118, 255]);
        }
        let dp = palette_from_pixels(&rgba, true, "auto", 40).expect("palette");
        assert!(contrast_ratio(dp.text, dp.panel) >= 4.5);
        assert!(contrast_ratio(dp.accent, dp.panel) >= 4.5);
    }

    #[test]
    fn palette_handles_bright_background() {
        let mut rgba = Vec::with_capacity(16 * 16 * 4);
        for _ in 0..(16 * 16) {
            rgba.extend_from_slice(&[244, 240, 232, 255]);
        }
        let dp = palette_from_pixels(&rgba, true, "auto", 0).expect("palette");
        assert!(dp.light_surface);
        assert!(contrast_ratio(dp.text, dp.panel) >= 4.5);
        assert!(contrast_ratio(dp.muted, dp.panel) >= 4.5);
        assert!(contrast_ratio(dp.subtle, dp.panel) >= 4.5);
    }

    #[test]
    fn pure_white_artwork_caps_luminance_and_preserves_backdrop_visibility() {
        let mut rgba = Vec::with_capacity(16 * 16 * 4);
        for _ in 0..(16 * 16) {
            rgba.extend_from_slice(&[255, 255, 255, 255]);
        }
        let dp = palette_from_pixels(&rgba, true, "auto", 0).expect("palette");
        assert!(dp.light_surface);
        // Never bleach panels into solid near-pure white (#fafafa).
        assert!(luminance(dp.panel) <= 0.68, "panel lum too bright: {}", luminance(dp.panel));
        assert!(contrast_ratio(dp.text, dp.panel) >= 7.0);
        assert!(contrast_ratio(dp.muted, dp.panel) >= 4.5);
        assert!(contrast_ratio(dp.accent, dp.panel) >= 4.5);

        let mut s = Settings::default();
        s.panel_alpha = 35;
        let low = Palette::from_settings(&s, Some(dp), true);
        assert!(low.panel_fill().a() <= 112, "low panelAlpha hijacked: {}", low.panel_fill().a());

        s.panel_alpha = 85;
        let def = Palette::from_settings(&s, Some(dp), true);
        assert!(def.panel_fill().a() <= 170, "default light scrim too opaque: {}", def.panel_fill().a());

        s.panel_alpha = 100;
        let solid = Palette::from_settings(&s, Some(dp), true);
        assert_eq!(solid.panel_fill().a(), 255);
    }

    #[test]
    fn parse_hex_rejects_non_ascii_without_panicking() {
        // 6-byte UTF-8 inputs previously panicked on `&h[0..2]` byte slicing.
        assert_eq!(parse_hex("音楽"), None);
        assert_eq!(parse_hex("ééé"), None);
        assert_eq!(parse_hex("#12345z"), None);
        assert_eq!(parse_hex("#8b5cf6"), Some(Color32::from_rgb(139, 92, 246)));
    }

    #[test]
    fn low_alpha_backdrop_keeps_strong_text_contrast_on_all_presets() {
        for &(name, _) in THEME_PRESETS {
            let mut s = Settings::default();
            s.theme = name.into();
            s.panel_alpha = 35;
            let p = Palette::from_settings(&s, None, true);
            assert!(contrast_ratio(p.tx1, p.bg1) >= 10.0, "{name} tx1 low contrast");
            assert!(contrast_ratio(p.tx2, p.bg1) >= 6.8, "{name} tx2 low contrast");
            assert!(contrast_ratio(p.tx3, p.bg1) >= 5.2, "{name} tx3 low contrast");
        }
    }

    #[test]
    fn icon_optical_offset_centers_origin_anchored_and_keeps_centered_glyphs() {
        let play_off = icon_optical_offset(icon::PLAY, 16.0);
        assert!(play_off.x > 0.5 && play_off.y < -0.5, "PLAY offset unexpected: {play_off:?}");
        let ban_off = icon_optical_offset(icon::BAN, 16.0);
        assert!(ban_off.x.abs() < 0.05 && ban_off.y.abs() < 0.05, "BAN should stay centered: {ban_off:?}");
        let minus_off = icon_optical_offset(icon::MINUS, 16.0);
        assert!(minus_off.y < -2.0, "MINUS should lift toward center: {minus_off:?}");
    }

    #[test]
    fn adapt_fg_to_backdrop_fixes_same_hue_and_extreme_patches() {
        // Violet accent text over violet artwork patch -> lifted to strong contrast
        let violet = hex("#a78bfa");
        let violet_bg = hex("#5d4d7e");
        let lifted = adapt_fg_to_backdrop(violet, violet_bg, false);
        assert!(contrast_ratio(lifted, violet_bg) >= 5.2, "violet-on-violet not lifted: {:?}", lifted);

        // Dark-theme text over a bright white patch flips to dark ink
        let white_patch = Color32::from_rgb(236, 238, 242);
        let flipped_dark = adapt_fg_to_backdrop(violet, white_patch, false);
        assert!(luminance(flipped_dark) < 0.05 && contrast_ratio(flipped_dark, white_patch) >= 12.0);

        // Light-theme dark text over a pitch-black patch flips to light ink
        let black_patch = Color32::from_rgb(16, 18, 24);
        let flipped_light = adapt_fg_to_backdrop(Color32::from_rgb(18, 22, 30), black_patch, true);
        assert!(luminance(flipped_light) > 0.85 && contrast_ratio(flipped_light, black_patch) >= 12.0);

        // Already high-contrast color stays unchanged
        let crisp = Color32::from_rgb(245, 246, 250);
        assert_eq!(adapt_fg_to_backdrop(crisp, black_patch, false), crisp);
    }

    #[test]
    fn bundled_ofl_fonts_are_valid_static_ttf_and_prioritized() {
        for (name, bytes, min_weight) in [
            ("jakarta", UI_FONT_REGULAR_BYTES, 700u16),
            ("jakarta-bold", UI_FONT_BOLD_BYTES, 800u16),
            ("jetbrains-mono", MONO_FONT_BYTES, 550u16),
        ] {
            assert!(bytes.len() > 32_000, "{name} unexpectedly tiny");
            assert_eq!(&bytes[0..4], &[0x00, 0x01, 0x00, 0x00], "{name} invalid TrueType sfnt header");
            let n_tables = u16::from_be_bytes([bytes[4], bytes[5]]) as usize;
            let mut os2_off = None;
            for i in 0..n_tables {
                let o = 12 + i * 16;
                let tag = &bytes[o..o + 4];
                assert_ne!(tag, b"fvar", "{name} must be a static TTF (no fvar table)");
                if tag == b"OS/2" {
                    os2_off = Some(u32::from_be_bytes([bytes[o + 8], bytes[o + 9], bytes[o + 10], bytes[o + 11]]) as usize);
                }
            }
            let off = os2_off.expect("OS/2 table missing");
            let weight = u16::from_be_bytes([bytes[off + 4], bytes[off + 5]]);
            assert!(weight >= min_weight, "{name} weight {weight} < expected {min_weight}");
        }
        let defs = build_font_definitions("jakarta");
        assert_eq!(
            defs.families.get(&FontFamily::Proportional).and_then(|v| v.first()).map(String::as_str),
            Some("jakarta")
        );
        assert_eq!(
            defs.families.get(&FontFamily::Name(BOLD.into())).and_then(|v| v.first()).map(String::as_str),
            Some("jakarta-bold")
        );
        assert_eq!(
            defs.families.get(&FontFamily::Monospace).and_then(|v| v.first()).map(String::as_str),
            Some("jetbrains-mono")
        );
        assert_eq!(
            defs.families.get(&FontFamily::Name(ICONS.into())).and_then(|v| v.first()).map(String::as_str),
            Some("anime-icons")
        );
    }

    #[test]
    fn cjk_and_multiscript_fallbacks_align_with_latin_in_both_presets() {
        // Verify dynamic baseline calibration math directly on Yu Gothic Bold (huge 0.50 lineGap)
        let jak = parse_font_line_metrics(UI_FONT_REGULAR_BYTES, 0).expect("jakarta metrics");
        let yugoth_doc = FontLineMetrics {
            ascent: 1802.0 / 2048.0,
            descent: -455.0 / 2048.0,
            leading: 1024.0 / 2048.0,
            cap_height: Some(1585.0 / 2048.0),
        };
        let (sc, yoff) = calibrate_fallback_tweak(jak, JAKARTA_SCALE, JAKARTA_Y_OFFSET, yugoth_doc, (0.94, 1.02), 0.0);
        let y_base_p = jak.ascent * JAKARTA_SCALE + JAKARTA_SCALE * JAKARTA_Y_OFFSET;
        let y_base_f = yugoth_doc.ascent * sc
            + 0.5 * (jak.row_height() * JAKARTA_SCALE - yugoth_doc.row_height() * sc)
            + sc * yoff;
        assert!(
            (y_base_p - y_base_f).abs() < 0.001,
            "calibrated baseline drift: primary={y_base_p} vs fallback={y_base_f}"
        );

        // Headless egui rasterization check across Latin, Japanese (Hiragana/Katakana/Kanji/Fullwidth),
        // Korean, Chinese, and Cyrillic for both `"jakarta"` and `"system"` presets + Proportional & BOLD.
        let defs_probe = build_font_definitions("jakarta");
        let has_jp = defs_probe.font_data.contains_key("cjk-jp");
        let has_kr = defs_probe.font_data.contains_key("cjk-kr");
        let has_cn = defs_probe.font_data.contains_key("cjk-cn");
        let has_sys = defs_probe.font_data.contains_key("segoe");
        let ctx = egui::Context::default();
        let p = Palette::from_settings(&Settings::default(), None, false);
        for preset in ["jakarta", "system"] {
            install_fonts_and_style(&ctx, &p, preset);
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let painter = ui.painter();
                for font in [FontId::proportional(13.0), bold(13.0), FontId::proportional(16.0)] {
                    let g_lat = painter.layout_no_wrap("TV2023".into(), font.clone(), Color32::WHITE);
                    let lat_mid = g_lat.mesh_bounds.center().y;
                    let lat_bot = g_lat.mesh_bounds.bottom();
                    for (label, sample, enabled) in [
                        ("JP-Katakana", "アニメ", has_jp),
                        ("JP-Hiragana", "あの夏", has_jp),
                        ("JP-Kanji", "熱異常", has_jp),
                        ("JP-Punct", "「時」", has_jp),
                        ("KR-Hangul", "사랑해", has_kr),
                        ("CN-Han", "中文歌曲", has_cn),
                        ("Cyrillic", "ПРИВЕТ", has_sys),
                    ] {
                        if !enabled {
                            continue;
                        }
                        let g = painter.layout_no_wrap(sample.into(), font.clone(), Color32::WHITE);
                        assert!(g.mesh_bounds.is_positive(), "{preset}/{label} empty mesh");
                        let mid_diff = (g.mesh_bounds.center().y - lat_mid).abs();
                        let bot_diff = (g.mesh_bounds.bottom() - lat_bot).abs();
                        assert!(
                            mid_diff <= 1.25,
                            "optical vertical drift too large for {preset}/{label} ({font:?}): dMid={mid_diff:.2}px (dBot={bot_diff:.2}px)"
                        );
                    }

                    // Mixed single-row check: Latin + digits + CJK/Korean/Chinese/Cyrillic on the exact same Row.
                    for (mixed, enabled) in [
                        ("あの夏のいつかは (2023 Ver.)", has_jp),
                        ("25時、ナイトコードで。", has_jp),
                        ("TVアニメ「灰と幻想のグ", has_jp),
                        ("熱異常 (feat. 宵崎奏)", has_jp),
                        ("사랑해 (2023)", has_kr),
                        ("中文歌曲 (2023)", has_cn),
                        ("ПРИВЕТ (2023)", has_sys),
                    ] {
                        if !enabled {
                            continue;
                        }
                        let g = painter.layout_no_wrap(mixed.into(), font.clone(), Color32::WHITE);
                        let row = g.rows.first().expect("single row");
                        let mut lat_mids = Vec::new();
                        let mut non_lat_mids = Vec::new();
                        for gl in &row.glyphs {
                            let sz = gl.uv_rect.size;
                            if sz.y <= 0.5 || gl.chr.is_whitespace() {
                                continue;
                            }
                            let top = gl.pos.y + gl.uv_rect.offset.y;
                            let mid = top + sz.y * 0.5;
                            if gl.chr.is_ascii_uppercase() || gl.chr.is_ascii_digit() {
                                lat_mids.push(mid);
                            } else if !gl.chr.is_ascii()
                                && !matches!(gl.chr, '、' | '。' | '・' | '「' | '」')
                            {
                                non_lat_mids.push(mid);
                            }
                        }
                        if !lat_mids.is_empty() && !non_lat_mids.is_empty() {
                            let avg_lat = lat_mids.iter().sum::<f32>() / lat_mids.len() as f32;
                            let avg_non = non_lat_mids.iter().sum::<f32>() / non_lat_mids.len() as f32;
                            let drift = (avg_non - avg_lat).abs();
                            assert!(
                                drift <= 1.25,
                                "mixed-row vertical drift too large for {preset} ({font:?}) `{mixed}`: {drift:.2}px"
                            );
                        }
                    }
                }
            });
            out.textures_delta.clear();
        }
    }
}
