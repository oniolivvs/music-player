//! Reusable polished UI primitives for Music Player Native (matching the crisp
//! 1px border design system of v0.22.164–v0.22.167 and `anime-app/native`).

use crate::theme::{self, Palette, with_alpha};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Response, RichText, Sense, Stroke,
    StrokeKind, TextureId, Ui, Vec2,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

const BD_GRID: usize = 48;

struct BackdropSampler {
    key: String,
    dim_alpha: u8,
    panel_fill: Color32,
    light_surface: bool,
    screen: Rect,
    /// Pre-composited `48×48` RGB pixels (`backdrop * (1 - dim)` blended with `panel_fill`).
    rgb: Vec<[u8; 3]>,
}

impl BackdropSampler {
    fn sample_at(&self, pos: Pos2) -> Color32 {
        let sw = self.screen.width().max(1.0);
        let sh = self.screen.height().max(1.0);
        let sx = ((pos.x - self.screen.left()) / sw).clamp(0.0, 1.0);
        let sy = ((pos.y - self.screen.top()) / sh).clamp(0.0, 1.0);
        // Match the subtle `1.12x` cover crop (`uv = 0.06..0.94`) painted in `App::ui`.
        let u = 0.06 + sx * 0.88;
        let v = 0.06 + sy * 0.88;
        let gx = ((u * (BD_GRID - 1) as f32).round() as usize).min(BD_GRID - 1);
        let gy = ((v * (BD_GRID - 1) as f32).round() as usize).min(BD_GRID - 1);
        let p = self.rgb[gy * BD_GRID + gx];
        Color32::from_rgb(p[0], p[1], p[2])
    }

    /// Return the mean local composited background RGB along a horizontal text span
    /// (averaging prevents a single 1px lineart stroke from flipping an entire row).
    fn mean_bg_for_span(&self, pos: Pos2, width: f32, align: Align2) -> Color32 {
        let w = width.clamp(8.0, 260.0);
        let x0 = match align.x() {
            egui::Align::Min => pos.x,
            egui::Align::Center => pos.x - w * 0.5,
            egui::Align::Max => pos.x - w,
        };
        let (mut sr, mut sg, mut sb) = (0u32, 0u32, 0u32);
        for frac in [0.12f32, 0.37, 0.63, 0.88] {
            let c = self.sample_at(Pos2::new(x0 + w * frac, pos.y));
            sr += c.r() as u32;
            sg += c.g() as u32;
            sb += c.b() as u32;
        }
        Color32::from_rgb((sr / 4) as u8, (sg / 4) as u8, (sb / 4) as u8)
    }
}

thread_local! {
    /// Adaptive 1px contrast shadow/halo alpha for text painted over translucent artwork.
    static TEXT_SHADOW_ALPHA: Cell<u8> = const { Cell::new(0) };
    /// Pre-composited local backdrop RGB grid for pixel-aware text contrast adaptation.
    static BACKDROP_SAMPLER: RefCell<Option<BackdropSampler>> = const { RefCell::new(None) };
}

/// Update the cached `48×48` composited backdrop sampler when key/dim/panel changes.
pub fn update_backdrop_sampler(
    sample: Option<&(String, Vec<u8>)>,
    screen: Rect,
    dim_alpha: u8,
    panel_fill: Color32,
    light_surface: bool,
) {
    let Some((key, rgba)) = sample else {
        clear_backdrop_sampler();
        return;
    };
    if panel_fill.a() >= 235 || rgba.len() < BD_GRID * BD_GRID * 4 {
        clear_backdrop_sampler();
        return;
    }
    BACKDROP_SAMPLER.with(|cell| {
        let mut slot = cell.borrow_mut();
        if let Some(cur) = slot.as_mut() {
            if cur.key == *key
                && cur.dim_alpha == dim_alpha
                && cur.panel_fill == panel_fill
                && cur.light_surface == light_surface
            {
                cur.screen = screen;
                return;
            }
        }
        let keep_dim = 1.0 - (dim_alpha as f32 / 255.0);
        let pa = panel_fill.a() as f32 / 255.0;
        let inv_pa = 1.0 - pa;
        let (pr, pg, pb) = (panel_fill.r() as f32 * pa, panel_fill.g() as f32 * pa, panel_fill.b() as f32 * pa);
        let mut rgb = Vec::with_capacity(BD_GRID * BD_GRID);
        for px in rgba.chunks_exact(4).take(BD_GRID * BD_GRID) {
            let r = (px[0] as f32 * keep_dim * inv_pa + pr).round().clamp(0.0, 255.0) as u8;
            let g = (px[1] as f32 * keep_dim * inv_pa + pg).round().clamp(0.0, 255.0) as u8;
            let b = (px[2] as f32 * keep_dim * inv_pa + pb).round().clamp(0.0, 255.0) as u8;
            rgb.push([r, g, b]);
        }
        *slot = Some(BackdropSampler {
            key: key.clone(),
            dim_alpha,
            panel_fill,
            light_surface,
            screen,
            rgb,
        });
    });
}

pub fn clear_backdrop_sampler() {
    BACKDROP_SAMPLER.with(|cell| {
        if cell.borrow().is_some() {
            *cell.borrow_mut() = None;
        }
    });
}

/// Adapt `color` to stay legible over the actual composited background pixels behind
/// a text span `(pos, est_width, align)`. No-op on opaque panels and inside modals/menus.
pub fn backdrop_adapted_color(pos: Pos2, est_width: f32, align: Align2, color: Color32) -> Color32 {
    if TEXT_SHADOW_ALPHA.with(|c| c.get()) == 0 {
        return color;
    }
    BACKDROP_SAMPLER.with(|cell| {
        let guard = cell.borrow();
        let Some(sampler) = guard.as_ref() else { return color };
        let bg = sampler.mean_bg_for_span(pos, est_width, align);
        theme::adapt_fg_to_backdrop(color, bg, sampler.light_surface)
    })
}

pub fn set_text_shadow_for_palette(p: &Palette) {
    let a = if p.has_backdrop {
        let pa = p.panel_fill().a();
        if pa < 235 {
            (((235 - pa) as f32 / 145.0).clamp(0.0, 1.0) * 165.0).round() as u8
        } else {
            0
        }
    } else {
        0
    };
    TEXT_SHADOW_ALPHA.with(|c| c.set(a));
}

pub struct TextShadowGuard(u8);

impl Drop for TextShadowGuard {
    fn drop(&mut self) {
        TEXT_SHADOW_ALPHA.with(|c| c.set(self.0));
    }
}

/// Temporarily disable backdrop text shadows & local adaptation inside solid opaque surfaces (modals, popups).
pub fn suppress_text_shadow() -> TextShadowGuard {
    let prev = TEXT_SHADOW_ALPHA.with(|c| c.replace(0));
    TextShadowGuard(prev)
}

thread_local! {
    /// Cached optical cap-height midpoint (`"H"` rasterized `mesh_bounds.center().y`) keyed by
    /// `(font_epoch, family_tag, size_tenths, ppp_hundredths)` so every centered label aligns
    /// automatically with `paint_icon_centered` regardless of font family, weight, scale, or DPI.
    static CAP_MID_CACHE: RefCell<HashMap<(u64, u8, u32, u32), f32>> = RefCell::new(HashMap::new());
}

fn font_family_tag(family: &egui::FontFamily) -> u8 {
    match family {
        egui::FontFamily::Proportional => 0,
        egui::FontFamily::Monospace => 1,
        egui::FontFamily::Name(n) if n.as_ref() == theme::BOLD => 2,
        egui::FontFamily::Name(n) if n.as_ref() == theme::ICONS => 3,
        egui::FontFamily::Name(_) => 4,
    }
}

/// Measure (and cache) the exact vertical ink center of capital `"H"` for `font`.
/// Locking centered text to cap-height ink center rather than raw font em-box center keeps
/// adjacent icons (`paint_icon_centered`) and labels dead-level across every font & weight.
fn cap_height_mid_y(painter: &egui::Painter, font: &FontId) -> f32 {
    let key = (
        theme::font_epoch(),
        font_family_tag(&font.family),
        (font.size * 10.0).round() as u32,
        (painter.ctx().pixels_per_point() * 100.0).round() as u32,
    );
    if let Some(cached) = CAP_MID_CACHE.with(|c| c.borrow().get(&key).copied()) {
        return cached;
    }
    let g = painter.layout_no_wrap("H".to_string(), font.clone(), Color32::WHITE);
    let mid = if g.mesh_bounds.is_positive() {
        g.mesh_bounds.center().y
    } else {
        g.rect.center().y
    };
    CAP_MID_CACHE.with(|c| {
        let mut map = c.borrow_mut();
        if map.len() > 256 {
            map.clear();
        }
        map.insert(key, mid);
    });
    mid
}

/// Compute the top-left draw origin of a single-line text `Galley` so its horizontal anchor
/// matches `align.x()` and its vertical center matches `cap_mid_y` when `align.y() == Center`.
pub(crate) fn aligned_galley_pos(
    pos: Pos2,
    align: Align2,
    galley: &egui::Galley,
    cap_mid_y: Option<f32>,
) -> Pos2 {
    let size = galley.size();
    let x = match align.x() {
        egui::Align::Min => pos.x,
        egui::Align::Center => pos.x - size.x * 0.5,
        egui::Align::Max => pos.x - size.x,
    };
    let y = match align.y() {
        egui::Align::Min => pos.y,
        egui::Align::Center => pos.y - cap_mid_y.unwrap_or_else(|| galley.rect.center().y),
        egui::Align::Max => pos.y - size.y,
    };
    Pos2::new(x, y)
}

/// Compute the top-left draw origin for an icon `Galley` so its rasterized GPU quad
/// (`mesh_bounds`) lands strictly centered on `center` (`<= 0.05 px` error for all glyphs).
pub(crate) fn icon_galley_pos(center: Pos2, galley: &egui::Galley) -> Pos2 {
    let bounds = if galley.mesh_bounds.is_positive() {
        galley.mesh_bounds
    } else {
        galley.rect
    };
    center - bounds.center().to_vec2()
}

/// Paint single-line text with automatic optical cap-height vertical centering (when
/// `align.y() == Center`), pixel-aware backdrop contrast, and subtle contrast shadow.
pub fn paint_text_crisp(
    painter: &egui::Painter,
    pos: Pos2,
    align: Align2,
    text: &str,
    font: FontId,
    color: Color32,
) {
    let strength = TEXT_SHADOW_ALPHA.with(|c| c.get());
    let est_w = (text.chars().count() as f32 * font.size * 0.58).max(font.size);
    let fg = if strength > 0 {
        backdrop_adapted_color(pos, est_w, align, color)
    } else {
        color
    };
    let cap_mid = if align.y() == egui::Align::Center && !text.contains('\n') {
        Some(cap_height_mid_y(painter, &font))
    } else {
        None
    };
    let galley = painter.layout_no_wrap(text.to_string(), font, fg);
    let draw_pos = aligned_galley_pos(pos, align, &galley, cap_mid);
    if strength > 8 && fg.a() > 90 {
        let luma = fg.r() as u32 * 299 + fg.g() as u32 * 587 + fg.b() as u32 * 114;
        let scaled = ((strength as u32 * fg.a() as u32) / 255) as u8;
        let shadow = if luma >= 128_000 {
            Color32::from_rgba_unmultiplied(0, 0, 0, scaled)
        } else {
            Color32::from_rgba_unmultiplied(248, 250, 253, ((scaled as f32) * 0.88) as u8)
        };
        painter.galley_with_override_text_color(
            Pos2::new(draw_pos.x, draw_pos.y + 1.0),
            galley.clone(),
            shadow,
        );
    }
    painter.galley(draw_pos, galley, fg);
}

#[allow(dead_code)]
pub fn icon(code: &str, size: f32) -> RichText {
    RichText::new(code).font(theme::icon_font(size))
}

/// AUTOMATIC ICON ALIGNMENT RULE:
/// Every UI icon in `native/src/views/` MUST go through `paint_icon_centered`,
/// `paint_icon_box`, or a widget backed by them (enforced by unit tests + `tests/icon-alignment.test.mjs`).
/// Centers the glyph's actual rasterized GPU quad (`galley.mesh_bounds`) strictly on `center`,
/// matching `paint_text_crisp`'s cap-height optical centerline to the sub-pixel for every font.
pub fn paint_icon_centered(
    painter: &egui::Painter,
    center: Pos2,
    code: &str,
    size: f32,
    color: Color32,
) {
    let strength = TEXT_SHADOW_ALPHA.with(|c| c.get());
    let fg = if strength > 0 {
        backdrop_adapted_color(center, size, Align2::CENTER_CENTER, color)
    } else {
        color
    };
    let font = theme::icon_font(size);
    let galley = painter.layout_no_wrap(code.to_string(), font, fg);
    let draw_pos = icon_galley_pos(center, &galley);
    if strength > 8 && fg.a() > 90 {
        let luma = fg.r() as u32 * 299 + fg.g() as u32 * 587 + fg.b() as u32 * 114;
        let scaled = ((strength as u32 * fg.a() as u32) / 255) as u8;
        let shadow = if luma >= 128_000 {
            Color32::from_rgba_unmultiplied(0, 0, 0, scaled)
        } else {
            Color32::from_rgba_unmultiplied(248, 250, 253, ((scaled as f32) * 0.88) as u8)
        };
        painter.galley_with_override_text_color(
            Pos2::new(draw_pos.x, draw_pos.y + 1.0),
            galley.clone(),
            shadow,
        );
    }
    painter.galley(draw_pos, galley, fg);
}

/// Allocate an inline square icon box and paint the glyph optically dead-center.
/// Prefer this over `ui.label(widgets::icon(...))` so inline header/card icons align identically.
pub fn paint_icon_box(ui: &mut Ui, code: &str, icon_px: f32, box_px: f32, color: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(box_px.max(icon_px)), Sense::hover());
    paint_icon_centered(ui.painter(), rect.center(), code, icon_px, color);
    resp
}

pub fn paint_cover(
    ui: &Ui,
    rect: Rect,
    tex: Option<TextureId>,
    radius: f32,
    fallback_icon: &str,
    p: &Palette,
) {
    let cr = CornerRadius::same(radius.round().clamp(0.0, 32.0) as u8);
    if let Some(id) = tex {
        egui::Image::from_texture((id, rect.size()))
            .corner_radius(cr)
            .paint_at(ui, rect);
    } else {
        ui.painter().rect_filled(rect, cr, p.icon_surface);
        let sz = (rect.height().min(rect.width()) * 0.44).clamp(11.0, 48.0);
        paint_icon_centered(ui.painter(), rect.center(), fallback_icon, sz, p.icon_fg);
    }
    ui.painter().rect_stroke(rect, cr, Stroke::new(1.0, with_alpha(p.tx1, 24)), StrokeKind::Inside);
}

/// True pixel-width text elision (handles double-width CJK Japanese/Korean/Chinese glyphs accurately).
pub fn elide(ui: &Ui, text: &str, font: &FontId, max_width: f32) -> String {
    if max_width <= 8.0 || text.is_empty() {
        return String::new();
    }
    let full = ui.painter().layout_no_wrap(text.to_string(), font.clone(), Color32::WHITE);
    if full.size().x <= max_width {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let mut cand: String = chars[..mid].iter().collect();
        cand.push('…');
        let w = ui.painter().layout_no_wrap(cand, font.clone(), Color32::WHITE).size().x;
        if w <= max_width {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    if lo == 0 {
        return "…".into();
    }
    let mut out: String = chars[..lo].iter().collect();
    out.push('…');
    out
}

/// Paint single-line text strictly clipped & pixel-elided to `max_width`.
pub fn paint_text_elided(
    ui: &Ui,
    pos: Pos2,
    align: Align2,
    text: &str,
    font: FontId,
    color: Color32,
    max_width: f32,
) {
    let fitted = elide(ui, text, &font, max_width);
    if fitted.is_empty() {
        return;
    }
    paint_text_crisp(ui.painter(), pos, align, &fitted, font, color);
}

/// Top navigation bar item (icon + optional label, crisp active accent fill & border).
pub fn nav_item(
    ui: &mut Ui,
    ico: &str,
    label: &str,
    active: bool,
    show_label: bool,
    height: f32,
    p: &Palette,
) -> Response {
    let font_lbl = if active { theme::bold(13.0) } else { FontId::proportional(13.0) };
    let lbl_g = if show_label {
        Some(ui.painter().layout_no_wrap(label.to_string(), font_lbl.clone(), p.tx1))
    } else {
        None
    };
    let ico_box = 16.0;
    let pad_x = if show_label { 11.0 } else { 9.0 };
    let gap = if lbl_g.is_some() { 6.0 } else { 0.0 };
    let w = pad_x * 2.0 + ico_box + gap + lbl_g.as_ref().map_or(0.0, |g| g.size().x);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, height), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let cr = CornerRadius::same(8);
    let (fill, bd, fg) = if active {
        (with_alpha(p.accent, 42), p.btn_bd_active, p.tx1)
    } else if resp.is_pointer_button_down_on() {
        (p.btn_bg_active, p.btn_bd_active, p.tx1)
    } else if resp.hovered() {
        (p.btn_bg_hover, p.btn_bd_hover, p.tx1)
    } else {
        (Color32::TRANSPARENT, Color32::TRANSPARENT, p.tx2)
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, cr, fill);
    }
    if bd != Color32::TRANSPARENT {
        ui.painter().rect_stroke(rect, cr, Stroke::new(1.0, bd), StrokeKind::Inside);
    }
    let mut x = rect.left() + pad_x;
    let ico_col = if active { p.accent2 } else { fg };
    paint_icon_centered(
        ui.painter(),
        Pos2::new(x + ico_box * 0.5, rect.center().y),
        ico,
        14.5,
        ico_col,
    );
    if show_label {
        x += ico_box + gap;
        paint_text_crisp(
            ui.painter(),
            Pos2::new(x, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            if active { theme::bold(13.0) } else { FontId::proportional(13.0) },
            fg,
        );
    }
    resp
}

/// Standard crisp bordered button (optional leading icon).
pub fn btn(ui: &mut Ui, ico: Option<&str>, label: &str, h: f32, p: &Palette) -> Response {
    styled_btn(ui, ico, label, h, false, false, false, p)
}

pub fn btn_primary(ui: &mut Ui, ico: Option<&str>, label: &str, h: f32, p: &Palette) -> Response {
    styled_btn(ui, ico, label, h, true, false, false, p)
}

pub fn btn_active(ui: &mut Ui, ico: Option<&str>, label: &str, h: f32, active: bool, p: &Palette) -> Response {
    styled_btn(ui, ico, label, h, false, active, false, p)
}

pub fn btn_danger(ui: &mut Ui, ico: Option<&str>, label: &str, h: f32, p: &Palette) -> Response {
    styled_btn(ui, ico, label, h, false, false, true, p)
}

#[allow(clippy::too_many_arguments)]
fn styled_btn(
    ui: &mut Ui,
    ico: Option<&str>,
    label: &str,
    h: f32,
    primary: bool,
    active: bool,
    danger: bool,
    p: &Palette,
) -> Response {
    let font_size = if h <= 28.0 { 12.0 } else { 13.0 };
    let ico_size = if h <= 28.0 { 12.5 } else { 14.0 };
    let lbl_font = if primary || active { theme::bold(font_size) } else { FontId::proportional(font_size) };
    let lbl_g = if !label.is_empty() {
        Some(ui.painter().layout_no_wrap(label.to_string(), lbl_font.clone(), p.tx1))
    } else {
        None
    };
    let ico_w = if ico.is_some() { ico_size } else { 0.0 };
    let gap = if ico.is_some() && lbl_g.is_some() { 6.0 } else { 0.0 };
    let pad_x = if lbl_g.is_some() { if h <= 28.0 { 9.0 } else { 12.0 } } else { (h - ico_w) * 0.5 };
    let w = (pad_x * 2.0 + ico_w + gap + lbl_g.as_ref().map_or(0.0, |g| g.size().x)).max(h);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    if resp.hovered() && ui.is_enabled() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let cr = CornerRadius::same(if h <= 28.0 { 7 } else { 8 });
    let enabled = ui.is_enabled();
    let (fill, bd, fg) = if !enabled {
        (with_alpha(p.btn_bg, 120), p.btn_bd_subtle, p.tx3)
    } else if primary {
        let on_acc = if theme::luminance(p.accent) > 0.42 { Color32::from_rgb(12, 14, 18) } else { Color32::WHITE };
        if resp.is_pointer_button_down_on() {
            (theme::blend(p.accent, Color32::BLACK, 0.14), p.btn_primary_bd, on_acc)
        } else if resp.hovered() {
            (p.accent2, theme::blend(p.accent2, Color32::WHITE, 0.3), on_acc)
        } else {
            (p.accent, p.btn_primary_bd, on_acc)
        }
    } else if danger {
        if resp.hovered() {
            (with_alpha(p.bad, 48), p.bad, p.bad)
        } else {
            (with_alpha(p.bad, 20), with_alpha(p.bad, 130), p.bad)
        }
    } else if active {
        (with_alpha(p.accent, 42), p.btn_bd_active, p.accent2)
    } else if resp.is_pointer_button_down_on() {
        (p.btn_bg_active, p.btn_bd_active, p.tx1)
    } else if resp.hovered() {
        (p.btn_bg_hover, p.btn_bd_hover, p.tx1)
    } else {
        (p.btn_bg, p.btn_bd, p.tx1)
    };
    ui.painter().rect_filled(rect, cr, fill);
    ui.painter().rect_stroke(rect, cr, Stroke::new(1.0, bd), StrokeKind::Inside);

    let total = ico_w + gap + lbl_g.as_ref().map_or(0.0, |g| g.size().x);
    let mut x = rect.center().x - total * 0.5;
    if let Some(code) = ico {
        let _no_s = suppress_text_shadow();
        paint_icon_centered(
            ui.painter(),
            Pos2::new(x + ico_w * 0.5, rect.center().y),
            code,
            ico_size,
            fg,
        );
        x += ico_w + gap;
    }
    if !label.is_empty() {
        let _no_s = suppress_text_shadow();
        paint_text_crisp(
            ui.painter(),
            Pos2::new(x, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            lbl_font,
            fg,
        );
    }
    resp
}

/// Square icon-only transport / toolbar button (clean subtle border on hover or active).
pub fn icon_btn(
    ui: &mut Ui,
    ico: &str,
    size: f32,
    icon_px: f32,
    active: bool,
    bordered: bool,
    p: &Palette,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let cr = CornerRadius::same((size * 0.28).round().clamp(6.0, 12.0) as u8);
    let (fill, bd, fg) = if active {
        (with_alpha(p.accent, 38), p.btn_bd_active, p.accent2)
    } else if resp.is_pointer_button_down_on() {
        (p.btn_bg_active, p.btn_bd_active, p.tx1)
    } else if resp.hovered() {
        (p.btn_bg_hover, p.btn_bd_hover, p.tx1)
    } else if bordered {
        (p.btn_bg, p.btn_bd_subtle, p.tx2)
    } else {
        (Color32::TRANSPARENT, Color32::TRANSPARENT, p.tx2)
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, cr, fill);
    }
    if bd != Color32::TRANSPARENT {
        ui.painter().rect_stroke(rect, cr, Stroke::new(1.0, bd), StrokeKind::Inside);
    }
    let _no_s = if fill.a() >= 150 { Some(suppress_text_shadow()) } else { None };
    paint_icon_centered(ui.painter(), rect.center(), ico, icon_px, fg);
    if active {
        let dot = Pos2::new(rect.center().x, rect.bottom() - 3.5);
        ui.painter().circle_filled(dot, 1.8, p.accent2);
    }
    resp
}

/// Elevated circular primary Play/Pause button for the player bar.
pub fn play_circle_btn(ui: &mut Ui, playing: bool, size: f32, icon_px: f32, p: &Palette) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let fill = if resp.is_pointer_button_down_on() {
        theme::blend(p.tx1, p.accent, 0.22)
    } else if resp.hovered() {
        theme::blend(p.tx1, p.accent2, 0.14)
    } else {
        p.tx1
    };
    let fg = if theme::luminance(fill) > 0.42 {
        Color32::from_rgb(12, 13, 18)
    } else {
        Color32::WHITE
    };
    let center = rect.center();
    let r = size * 0.5;
    ui.painter().circle_filled(center, r, fill);
    ui.painter().circle_stroke(center, r - 0.5, Stroke::new(1.0, p.btn_play_bd));
    let glyph = if playing { theme::icon::PAUSE } else { theme::icon::PLAY };
    let nudge_x = if playing { 0.0 } else { 1.0 };
    let _no_s = suppress_text_shadow();
    paint_icon_centered(ui.painter(), Pos2::new(center.x + nudge_x, center.y), glyph, icon_px, fg);
    resp
}

/// Sleek single-line text input with crisp 1px border, optional leading icon & clear button.
pub fn text_input(
    ui: &mut Ui,
    id_salt: &str,
    text: &mut String,
    hint: &str,
    width: f32,
    h: f32,
    leading_icon: Option<&str>,
    password: bool,
    p: &Palette,
) -> (Response, bool) {
    let backdrop = ui.painter().add(egui::Shape::Noop);
    let (rect, bg) = ui.allocate_exact_size(Vec2::new(width.max(60.0), h), Sense::click());
    let left_pad = if leading_icon.is_some() { 30.0 } else { 10.0 };
    let show_clear = !password && !text.is_empty();
    let right_pad = if show_clear { 26.0 } else { 10.0 };
    let inner = Rect::from_min_max(
        Pos2::new(rect.left() + left_pad, rect.top()),
        Pos2::new((rect.right() - right_pad).max(rect.left() + left_pad + 12.0), rect.bottom()),
    );
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(("mp-input", id_salt, bg.id))
            .max_rect(inner)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    child.set_clip_rect(child.clip_rect().intersect(inner));
    child.spacing_mut().interact_size.y = 0.0;
    let edit = egui::TextEdit::singleline(text)
        .id(ui.make_persistent_id(("mp-te", id_salt)))
        .frame(egui::Frame::new())
        .desired_width(inner.width())
        .margin(egui::Margin::same(0))
        .hint_text(RichText::new(hint).color(p.tx3))
        .text_color(p.tx1)
        .password(password);
    let mut resp = child.add(edit);

    let mut cleared = false;
    if show_clear {
        let cr = Rect::from_center_size(Pos2::new(rect.right() - 14.0, rect.center().y), Vec2::splat(20.0));
        let c_resp = ui.interact(cr, bg.id.with("clr"), Sense::click());
        if c_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let _no_s = suppress_text_shadow();
        paint_icon_centered(
            ui.painter(),
            cr.center(),
            theme::icon::CLOSE,
            11.0,
            if c_resp.hovered() { p.tx1 } else { p.tx3 },
        );
        if c_resp.clicked() {
            text.clear();
            cleared = true;
            resp.mark_changed();
        }
    }

    if bg.clicked() && !resp.has_focus() {
        resp.request_focus();
    }
    if bg.hovered() && !show_clear {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
    }
    let focused = resp.has_focus();
    let hovered = bg.hovered() || resp.hovered();
    let fill = if focused {
        with_alpha(p.bg0, 235)
    } else if hovered {
        with_alpha(p.bg2, 230)
    } else {
        with_alpha(p.bg2, 200)
    };
    let bd = if focused {
        p.accent
    } else if hovered {
        p.btn_bd_hover
    } else {
        p.field_bd
    };
    let cr = CornerRadius::same(8);
    ui.painter().set(backdrop, egui::Shape::rect_filled(rect, cr, fill));
    ui.painter().rect_stroke(rect, cr, Stroke::new(1.0, bd), StrokeKind::Inside);
    if let Some(ico) = leading_icon {
        let _no_s = suppress_text_shadow();
        paint_icon_centered(
            ui.painter(),
            Pos2::new(rect.left() + 15.0, rect.center().y),
            ico,
            13.5,
            if focused { p.accent2 } else { p.tx3 },
        );
    }
    resp.rect = rect;
    (resp, cleared)
}

/// Custom accent-filled slider (used for playback seekbar, volume, and settings sliders).
/// Returns `(changed, released, hovered_fraction)`.
pub fn sleek_slider(
    ui: &mut Ui,
    id_salt: &str,
    value: &mut f32,
    min: f32,
    max: f32,
    width: f32,
    thumb_diam: f32,
    p: &Palette,
) -> (bool, bool, Option<f32>) {
    let h = thumb_diam.max(18.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width.max(32.0), h), Sense::click_and_drag());
    let span = (max - min).max(1e-6);
    let mut frac = ((*value - min) / span).clamp(0.0, 1.0);
    let pad = (thumb_diam * 0.5).max(4.0);
    let x0 = rect.left() + pad;
    let x1 = (rect.right() - pad).max(x0 + 1.0);
    let track_w = x1 - x0;

    let mut changed = false;
    let active = resp.dragged() || resp.clicked();
    if active {
        if let Some(pos) = resp.interact_pointer_pos() {
            let nf = ((pos.x - x0) / track_w).clamp(0.0, 1.0);
            let nv = min + nf * span;
            if (nv - *value).abs() > 1e-5 {
                *value = nv;
                frac = nf;
                changed = true;
            }
        }
    }
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let cy = rect.center().y;
    let track_h = if resp.hovered() || resp.dragged() { 5.0 } else { 4.0 };
    let track_rect = Rect::from_min_max(Pos2::new(x0, cy - track_h * 0.5), Pos2::new(x1, cy + track_h * 0.5));
    let cr = CornerRadius::same(3);
    ui.painter().rect_filled(track_rect, cr, with_alpha(p.tx1, 36));

    let fill_x = x0 + track_w * frac;
    if fill_x > x0 + 0.5 {
        let fill_rect = Rect::from_min_max(track_rect.min, Pos2::new(fill_x, track_rect.max.y));
        let col = if resp.hovered() || resp.dragged() { p.accent2 } else { p.accent };
        ui.painter().rect_filled(fill_rect, cr, col);
    }

    if resp.hovered() || resp.dragged() || id_salt == "vol" {
        let r = if resp.dragged() { thumb_diam * 0.54 } else { thumb_diam * 0.46 };
        ui.painter().circle_filled(Pos2::new(fill_x, cy), r, Color32::WHITE);
        ui.painter().circle_stroke(Pos2::new(fill_x, cy), r, Stroke::new(1.5, p.accent));
    }

    let hover_frac = if resp.hovered() {
        ui.input(|i| i.pointer.hover_pos()).map(|pos| ((pos.x - x0) / track_w).clamp(0.0, 1.0))
    } else {
        None
    };
    let released = resp.drag_stopped() || resp.clicked();
    (changed, released, hover_frac)
}

/// Compact pill toggle switch (exact aligned height for Settings rows).
pub fn toggle(ui: &mut Ui, on: &mut bool, p: &Palette) -> bool {
    let size = Vec2::new(38.0, 21.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let mut changed = false;
    if resp.clicked() {
        *on = !*on;
        changed = true;
    }
    let t = if *on { 1.0 } else { 0.0 };
    let r = CornerRadius::same(11);
    let fill = if *on { p.accent } else { p.bg3 };
    let bd = if *on { p.btn_primary_bd } else { p.btn_bd };
    ui.painter().rect_filled(rect, r, fill);
    ui.painter().rect_stroke(rect, r, Stroke::new(1.0, bd), StrokeKind::Inside);
    let kx = egui::lerp((rect.left() + 10.5)..=(rect.right() - 10.5), t);
    ui.painter().circle_filled(Pos2::new(kx, rect.center().y), 7.5, Color32::WHITE);
    changed
}

/// Small pill badge (e.g. `Native`, `Blocked`, `YouTube`, `Followed`).
pub fn badge(ui: &mut Ui, text: &str, col: Color32, p: &Palette) {
    let font = theme::bold(11.0);
    let g = ui.painter().layout_no_wrap(text.to_string(), font.clone(), col);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(g.size().x + 12.0, 20.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(6), with_alpha(col, if p.light_surface { 40 } else { 44 }));
    ui.painter().rect_stroke(rect, CornerRadius::same(6), Stroke::new(1.0, with_alpha(col, 138)), StrokeKind::Inside);
    let _no_s = suppress_text_shadow();
    paint_text_crisp(ui.painter(), rect.center(), Align2::CENTER_CENTER, text, font, col);
}

/// Single-row setting container with label, optional wrapping hint, and right-aligned control.
/// Uses dynamic vertical sizing (minimum 34 px) so long wrapped hints never clip or overlap the next row.
pub fn setting_row(
    ui: &mut Ui,
    label: &str,
    hint: Option<&str>,
    p: &Palette,
    control: impl FnOnce(&mut Ui),
) {
    ui.horizontal_top(|ui| {
        let total_w = ui.available_width();
        let left_w = (total_w * 0.50).clamp(150.0, 290.0).min((total_w - 110.0).max(120.0));
        let left_resp = ui.allocate_ui_with_layout(
            Vec2::new(left_w, 0.0),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                ui.set_width(left_w);
                ui.set_min_height(34.0);
                ui.add_space(if hint.is_some() { 2.0 } else { 7.0 });
                ui.add(egui::Label::new(RichText::new(label).size(13.0).color(p.tx1)).wrap());
                if let Some(h) = hint {
                    ui.add(egui::Label::new(RichText::new(h).size(11.0).color(p.tx3)).wrap());
                    ui.add_space(2.0);
                }
            },
        );
        let right_w = ui.available_width().max(80.0);
        let row_h = left_resp.response.rect.height().max(34.0);
        ui.allocate_ui_with_layout(
            Vec2::new(right_w, row_h),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                control(ui);
            },
        );
    });
    ui.add_space(4.0);
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ModalGeometry {
    pub win_rect: Rect,
    pub head_rect: Rect,
    pub title_max_w: f32,
    pub body_rect: Rect,
    pub footer_rect: Option<Rect>,
}

pub(crate) fn compute_modal_geometry(screen: Rect, max_size: Vec2, footer_h: f32) -> ModalGeometry {
    let win_w = max_size.x.min((screen.width() - 36.0).max(320.0));
    let win_h = max_size.y.min((screen.height() - 48.0).max(180.0));
    let win_rect = Rect::from_center_size(screen.center(), Vec2::new(win_w, win_h));
    let head_h = 48.0;
    let head_rect = Rect::from_min_size(win_rect.min, Vec2::new(win_w, head_h));
    let title_max_w = (win_w - 64.0).max(80.0);
    let foot_h = if footer_h > 0.0 { footer_h.min((win_h - head_h - 48.0).max(0.0)) } else { 0.0 };
    let body_h = (win_h - head_h - foot_h).max(48.0);
    let body_rect = Rect::from_min_size(Pos2::new(win_rect.left(), head_rect.bottom()), Vec2::new(win_w, body_h));
    let footer_rect = if foot_h > 0.0 {
        Some(Rect::from_min_size(Pos2::new(win_rect.left(), body_rect.bottom()), Vec2::new(win_w, foot_h)))
    } else {
        None
    };
    ModalGeometry { win_rect, head_rect, title_max_w, body_rect, footer_rect }
}

/// Framed modal backdrop + centered card window in a SINGLE `Order::Foreground` `egui::Area`.
/// Using one single Area (4 outer click-dismiss strips around `win_rect` + child UI for the card)
/// guarantees egui can NEVER click-raise the dim backdrop in front of the modal card (which used
/// to leave Settings dimmed/unclickable after dismissing once by clicking outside!).
/// Still sits strictly above toasts (`Order::Middle`) and below `ComboBox`/menu popups.
pub fn modal_frame(
    ctx: &egui::Context,
    id: &str,
    title: &str,
    max_size: Vec2,
    p: &Palette,
    body: impl FnOnce(&mut Ui),
) -> bool {
    modal_frame_inner(ctx, id, title, max_size, 0.0, p, body, |_| {})
}

/// Framed modal with a dedicated pinned bottom footer strip (54 px + top divider) so action
/// buttons (`Cancel`, `Delete`, `Save`, `Import`, `Get started`) can NEVER be clipped or
/// pushed outside the card regardless of message length, file path length, or UI zoom.
pub fn modal_frame_with_footer(
    ctx: &egui::Context,
    id: &str,
    title: &str,
    max_size: Vec2,
    p: &Palette,
    body: impl FnOnce(&mut Ui),
    footer: impl FnOnce(&mut Ui),
) -> bool {
    modal_frame_inner(ctx, id, title, max_size, 54.0, p, body, footer)
}

#[allow(clippy::too_many_arguments)]
fn modal_frame_inner(
    ctx: &egui::Context,
    id: &str,
    title: &str,
    max_size: Vec2,
    footer_h: f32,
    p: &Palette,
    body: impl FnOnce(&mut Ui),
    footer: impl FnOnce(&mut Ui),
) -> bool {
    let mut close = false;
    let screen = ctx.content_rect();
    let geo = compute_modal_geometry(screen, max_size, footer_h);
    let win_rect = geo.win_rect;
    let win_w = win_rect.width();
    let cr = CornerRadius::same(p.radius.clamp(10.0, 18.0).round() as u8);
    let opaque_bg = Color32::from_rgb(p.bg1.r(), p.bg1.g(), p.bg1.b());

    egui::Area::new(egui::Id::unique(("modal-shell", id)))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .constrain(false)
        .show(ctx, |ui| {
            ui.set_min_size(screen.size());
            ui.set_max_size(screen.size());
            // Paint dimmed backdrop first inside the same layer so it is ALWAYS behind the card.
            ui.painter().rect_filled(screen, CornerRadius::ZERO, Color32::from_black_alpha(152));

            // 4 outer click-to-dismiss strips strictly outside `win_rect`.
            let strips = [
                ("top", Rect::from_min_max(screen.min, Pos2::new(screen.right(), win_rect.top()))),
                ("bot", Rect::from_min_max(Pos2::new(screen.left(), win_rect.bottom()), screen.max)),
                ("lft", Rect::from_min_max(Pos2::new(screen.left(), win_rect.top()), Pos2::new(win_rect.left(), win_rect.bottom()))),
                ("rgt", Rect::from_min_max(Pos2::new(win_rect.right(), win_rect.top()), Pos2::new(screen.right(), win_rect.bottom()))),
            ];
            for (tag, sr) in strips {
                if sr.width() > 0.5 && sr.height() > 0.5 {
                    let r = ui.interact(sr, ui.scope_id().with(("bg-strip", id, tag)), Sense::click());
                    if r.clicked() {
                        close = true;
                    }
                }
            }

            // Solid opaque card — suppress translucent-backdrop text shadows inside.
            let _no_shadow = suppress_text_shadow();
            let mut card_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(win_rect)
                    .layout(egui::Layout::top_down(egui::Align::LEFT)),
            );
            card_ui.set_min_size(win_rect.size());
            card_ui.set_max_size(win_rect.size());
            egui::Frame::new()
                .fill(opaque_bg)
                .stroke(Stroke::new(1.0, p.border_strong))
                .corner_radius(cr)
                .shadow(egui::epaint::Shadow {
                    offset: [0, 14],
                    blur: 36,
                    spread: 2,
                    color: Color32::from_black_alpha(150),
                })
                .inner_margin(egui::Margin::same(0))
                .show(&mut card_ui, |ui| {
                    ui.set_min_size(win_rect.size());
                    ui.set_max_size(win_rect.size());
                    // Header bar
                    let (hrect, _) = ui.allocate_exact_size(Vec2::new(win_w, geo.head_rect.height()), Sense::hover());
                    ui.painter().line_segment(
                        [Pos2::new(hrect.left(), hrect.bottom()), Pos2::new(hrect.right(), hrect.bottom())],
                        Stroke::new(1.0, p.border),
                    );
                    paint_text_elided(
                        ui,
                        Pos2::new(hrect.left() + 18.0, hrect.center().y),
                        Align2::LEFT_CENTER,
                        title,
                        theme::bold(16.0),
                        p.tx1,
                        geo.title_max_w,
                    );
                    let close_rect = Rect::from_center_size(
                        Pos2::new(hrect.right() - 26.0, hrect.center().y),
                        Vec2::splat(30.0),
                    );
                    let mut c_ui = ui.new_child(egui::UiBuilder::new().max_rect(close_rect));
                    if icon_btn(&mut c_ui, theme::icon::CLOSE, 30.0, 13.0, false, true, p)
                        .on_hover_text("Close (Esc)")
                        .clicked()
                    {
                        close = true;
                    }
                    // Body (clipped strictly inside the rounded card frame)
                    let body_rect = geo.body_rect;
                    let mut b_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(body_rect.shrink2(Vec2::new(18.0, 14.0)))
                            .layout(egui::Layout::top_down(egui::Align::LEFT)),
                    );
                    b_ui.set_clip_rect(body_rect.shrink2(Vec2::new(2.0, 2.0)));
                    body(&mut b_ui);

                    // Optional pinned bottom footer
                    if let Some(frect) = geo.footer_rect {
                        ui.painter().line_segment(
                            [Pos2::new(frect.left(), frect.top()), Pos2::new(frect.right(), frect.top())],
                            Stroke::new(1.0, p.border),
                        );
                        let f_inner = Rect::from_min_max(
                            Pos2::new(frect.left() + 18.0, frect.top() + 8.0),
                            Pos2::new(frect.right() - 18.0, frect.bottom() - 8.0),
                        );
                        let mut f_ui = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(f_inner)
                                .layout(egui::Layout::right_to_left(egui::Align::Center)),
                        );
                        f_ui.set_clip_rect(frect.shrink2(Vec2::new(2.0, 2.0)));
                        f_ui.spacing_mut().item_spacing.x = 8.0;
                        footer(&mut f_ui);
                    }
                });
        });

    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        close = true;
    }
    close
}

/// Vertical drag-resize gutter handle (used on sidebar right edge & Now Playing left edge).
/// Totally invisible at rest; paints a subtle indicator on hover and a crisp accent bar
/// strictly bounded to `[rect.top(), rect.bottom()]` (matching the panel cards) while dragging.
pub fn resize_handle(
    ui: &mut Ui,
    id: &str,
    rect: Rect,
    p: &Palette,
) -> (Option<f32>, bool) {
    static DEBUG_PREVIEW: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let preview = *DEBUG_PREVIEW.get_or_init(|| std::env::var_os("MUSIC_PLAYER_DEBUG_RESIZE").is_some());

    let resp = ui.interact(rect, egui::Id::unique(("rs-handle", id)), Sense::click_and_drag());
    let active = resp.dragged() || preview;
    if resp.hovered() || active {
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        let cx = rect.center().x;
        let (half_w, color) = if active {
            (1.0, p.accent)
        } else {
            (0.75, with_alpha(p.accent, 96))
        };
        let bar = Rect::from_min_max(
            Pos2::new(cx - half_w, rect.top()),
            Pos2::new(cx + half_w, rect.bottom()),
        );
        let painter = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::unique("mp-resize-overlay"),
        ));
        painter.rect_filled(bar, CornerRadius::same(1), color);
    }
    let delta = if resp.dragged() { Some(resp.drag_delta().x) } else { None };
    (delta, resp.double_clicked())
}

/// Compact fixed width for right-click context menus & cascading submenus.
pub const MENU_W: f32 = 216.0;
pub const SUBMENU_W: f32 = 200.0;
const MENU_ROW_H: f32 = 28.0;
const MENU_ICON_BOX_W: f32 = 20.0;
const MENU_ICON_LEFT: f32 = 7.0;
const MENU_LABEL_LEFT: f32 = 33.0;

/// Constrain an egui context-menu container to a compact, tight width so rows
/// never stretch across the entire window width.
pub fn style_context_menu(ui: &mut Ui, width: f32) {
    ui.set_min_width(width);
    ui.set_width(width);
    ui.set_max_width(width);
    ui.spacing_mut().item_spacing = Vec2::new(0.0, 2.0);
}

/// Subtle inset horizontal divider tailored for compact context menus.
pub fn menu_separator(ui: &mut Ui, p: &Palette) {
    let w = ui.available_width().clamp(150.0, 232.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 9.0), Sense::hover());
    let y = rect.center().y.round();
    ui.painter().line_segment(
        [Pos2::new(rect.left() + 8.0, y), Pos2::new(rect.right() - 8.0, y)],
        Stroke::new(1.0, p.border),
    );
}

/// Sleek context-menu action row with a fixed `20 px` optically centered icon column
/// (`anime-icons.ttf`) and strictly aligned pixel-elided label.
pub fn menu_item(ui: &mut Ui, ico: &str, label: &str, color: Color32, p: &Palette) -> Response {
    let _no_s = suppress_text_shadow();
    let w = ui.available_width().clamp(150.0, 232.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, MENU_ROW_H), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        ui.painter().rect_filled(rect, CornerRadius::same(6), p.btn_bg_hover);
    }
    let ico_col = if color == p.tx1 {
        if resp.hovered() { p.accent2 } else { p.tx2 }
    } else {
        color
    };
    let icon_center = Pos2::new(rect.left() + MENU_ICON_LEFT + MENU_ICON_BOX_W * 0.5, rect.center().y);
    paint_icon_centered(ui.painter(), icon_center, ico, 13.0, ico_col);
    let label_max_w = (rect.right() - (rect.left() + MENU_LABEL_LEFT) - 10.0).max(40.0);
    let fitted = elide(ui, label, &FontId::proportional(12.5), label_max_w);
    paint_text_crisp(
        ui.painter(),
        Pos2::new(rect.left() + MENU_LABEL_LEFT, rect.center().y),
        Align2::LEFT_CENTER,
        &fitted,
        FontId::proportional(12.5),
        color,
    );
    resp
}

/// Side-opening cascading context-menu submenu row pixel-aligned with `menu_item`.
/// Opens to the RIGHT of the parent menu (automatically flipping LEFT when near the
/// right viewport edge) so it NEVER covers sibling actions below.
/// `add_contents` returns `true` when an item was clicked (closes both submenu and parent menu).
pub fn menu_sub(
    ui: &mut Ui,
    ico: &str,
    label: &str,
    p: &Palette,
    sub_width: f32,
    add_contents: impl FnOnce(&mut Ui) -> bool,
) {
    let _no_s = suppress_text_shadow();
    let ctx = ui.ctx().clone();
    let w = ui.available_width().clamp(150.0, 232.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, MENU_ROW_H), Sense::click());

    let state_id = ui.scope_id().with(("mp-sub-state", label));
    let rect_id = ui.scope_id().with(("mp-sub-rect", label));
    let was_open = ctx.data(|d| d.get_temp::<bool>(state_id).unwrap_or(false));
    let prev_sub_rect = ctx.data(|d| d.get_temp::<Rect>(rect_id));

    static DEBUG_SUB: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let force_open = *DEBUG_SUB.get_or_init(|| std::env::var_os("MUSIC_PLAYER_DEBUG_CTXSUB").is_some());

    let ptr = ctx.input(|i| i.pointer.hover_pos());
    let mut open = force_open || resp.hovered() || resp.clicked();
    if !open && was_open {
        if let Some(pos) = ptr {
            let in_row = rect.expand2(Vec2::new(10.0, 2.0)).contains(pos);
            let in_sub = prev_sub_rect.is_some_and(|sr| sr.expand(6.0).contains(pos));
            // Generous horizontal bridge between the parent row and side submenu so
            // diagonal pointer moves toward a playlist never prematurely dismiss it.
            let in_bridge = prev_sub_rect.is_some_and(|sr| {
                let (x_lo, x_hi) = if sr.left() >= rect.center().x {
                    (rect.right() - 4.0, sr.left() + 4.0)
                } else {
                    (sr.right() - 4.0, rect.left() + 4.0)
                };
                let y_lo = rect.top().min(sr.top()) - 8.0;
                let y_hi = rect.bottom().max(sr.bottom()) + 8.0;
                pos.x >= x_lo && pos.x <= x_hi && pos.y >= y_lo && pos.y <= y_hi
            });
            open = in_row || in_sub || in_bridge;
        }
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        open = false;
    }

    if resp.hovered() {
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.hovered() || open {
        ui.painter().rect_filled(rect, CornerRadius::same(6), p.btn_bg_hover);
    }
    let ico_col = if resp.hovered() || open { p.accent2 } else { p.tx2 };
    let icon_center = Pos2::new(rect.left() + MENU_ICON_LEFT + MENU_ICON_BOX_W * 0.5, rect.center().y);
    paint_icon_centered(ui.painter(), icon_center, ico, 13.0, ico_col);
    let label_max_w = (rect.right() - (rect.left() + MENU_LABEL_LEFT) - 24.0).max(40.0);
    let fitted = elide(ui, label, &FontId::proportional(12.5), label_max_w);
    paint_text_crisp(
        ui.painter(),
        Pos2::new(rect.left() + MENU_LABEL_LEFT, rect.center().y),
        Align2::LEFT_CENTER,
        &fitted,
        FontId::proportional(12.5),
        p.tx1,
    );
    paint_icon_centered(
        ui.painter(),
        Pos2::new(rect.right() - 12.0, rect.center().y),
        theme::icon::CHEVRON_RIGHT,
        10.5,
        if open { p.tx1 } else { p.tx3 },
    );

    let mut close_parent = false;
    if open {
        let screen = ctx.content_rect();
        let outer_w = sub_width + 12.0; // 6px inner frame margin each side
        let gap = 10.0; // clears parent popup's 6px frame padding + 4px air gap
        let right_x = rect.right() + gap;
        let left_x = rect.left() - outer_w - gap;
        let sub_x = if right_x + outer_w <= screen.right() - 8.0 {
            right_x
        } else if left_x >= screen.left() + 8.0 {
            left_x
        } else {
            (screen.right() - outer_w - 8.0).max(screen.left() + 8.0)
        };
        let est_h = prev_sub_rect.map(|r| r.height()).unwrap_or(160.0);
        let sub_y = (rect.top() - 6.0)
            .min(screen.bottom() - est_h - 8.0)
            .max(screen.top() + 8.0);

        let area_resp = egui::Area::new(state_id.with("popup"))
            .order(egui::Order::Tooltip)
            .fixed_pos(Pos2::new(sub_x, sub_y))
            .constrain(true)
            .show(&ctx, |ui| {
                egui::Frame::new()
                    .fill(p.bg1)
                    .stroke(Stroke::new(1.0, p.border_strong))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(egui::Margin::same(6))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 8],
                        blur: 20,
                        spread: 0,
                        color: Color32::from_black_alpha(if p.light_surface { 46 } else { 125 }),
                    })
                    .show(ui, |ui| {
                        style_context_menu(ui, sub_width);
                        egui::ScrollArea::vertical()
                            .id_salt(state_id.with("scroll"))
                            .max_height(280.0)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                style_context_menu(ui, sub_width);
                                if add_contents(ui) {
                                    close_parent = true;
                                }
                            });
                    });
            });
        ctx.data_mut(|d| d.insert_temp(rect_id, area_resp.response.rect));
    }

    if close_parent {
        open = false;
        ui.close();
    }
    ctx.data_mut(|d| d.insert_temp(state_id, open));
}

/// Paints a smooth multi-stop horizontal alpha fade gradient (left or right edge)
/// onto a caller-provided painter (pass `ui.painter().with_clip_rect(bounds)` to
/// guarantee strict vertical/horizontal clipping).
pub fn paint_horizontal_fade_on(
    painter: &egui::Painter,
    rect: Rect,
    base_rgb: Color32,
    max_alpha: u8,
    fade_to_right: bool,
) {
    if rect.width() <= 0.5 || rect.height() <= 0.5 || max_alpha == 0 {
        return;
    }
    const STEPS: usize = 8;
    let mut mesh = egui::epaint::Mesh::default();
    mesh.vertices.reserve((STEPS + 1) * 2);
    mesh.indices.reserve(STEPS * 6);
    for i in 0..=STEPS {
        let t = i as f32 / STEPS as f32;
        let x = rect.left() + rect.width() * t;
        // Smoothstep curve produces a natural feather edge with no harsh band
        let raw = if fade_to_right { t } else { 1.0 - t };
        let ease = raw * raw * (3.0 - 2.0 * raw);
        let a = (ease * max_alpha as f32).round().clamp(0.0, 255.0) as u8;
        let col = Color32::from_rgba_unmultiplied(base_rgb.r(), base_rgb.g(), base_rgb.b(), a);
        mesh.vertices.push(egui::epaint::Vertex {
            pos: Pos2::new(x, rect.top()),
            uv: egui::epaint::WHITE_UV,
            color: col,
        });
        mesh.vertices.push(egui::epaint::Vertex {
            pos: Pos2::new(x, rect.bottom()),
            uv: egui::epaint::WHITE_UV,
            color: col,
        });
        if i < STEPS {
            let b = (i * 2) as u32;
            mesh.indices.extend_from_slice(&[b, b + 1, b + 2, b + 1, b + 3, b + 2]);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Compact pill segment toggle button (used for Quick Picks/Favorites, Global/Local, Stats mode).
pub fn seg_pill(ui: &mut Ui, ico: Option<&str>, label: &str, active: bool, height: f32, p: &Palette) -> Response {
    let font = if active { theme::bold(11.5) } else { FontId::proportional(11.5) };
    let text_g = ui.painter().layout_no_wrap(label.to_string(), font.clone(), p.tx1);
    let ico_box = if ico.is_some() { 14.0 } else { 0.0 };
    let ico_gap = if ico.is_some() { 5.0 } else { 0.0 };
    let pad_x = 10.0;
    let w = (pad_x * 2.0 + ico_box + ico_gap + text_g.size().x).max(height);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, height), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let cr = CornerRadius::same((height * 0.5).round() as u8);
    let fill = if active {
        with_alpha(p.accent, if p.light_surface { 46 } else { 58 })
    } else if resp.hovered() {
        p.btn_bg_hover
    } else {
        with_alpha(p.bg2, if p.has_backdrop { 126 } else { 188 })
    };
    let bd = if active { p.btn_bd_active } else if resp.hovered() { p.btn_bd_hover } else { p.btn_bd_subtle };
    ui.painter().rect_filled(rect, cr, fill);
    ui.painter().rect_stroke(rect, cr, Stroke::new(1.0, bd), StrokeKind::Inside);

    let fg = if active { p.tx1 } else { p.tx2 };
    let mut cx = rect.left() + pad_x;
    if let Some(ic) = ico {
        paint_icon_centered(
            ui.painter(),
            Pos2::new(cx + ico_box * 0.5, rect.center().y),
            ic,
            11.0,
            if active { p.accent2 } else { p.tx2 },
        );
        cx += ico_box + ico_gap;
    }
    paint_text_crisp(
        ui.painter(),
        Pos2::new(cx, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        fg,
    );
    resp
}

/// Truncate long text cleanly by character boundary for tight labels.
pub fn truncate(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Settings;
    use crate::theme::icon;

    #[test]
    fn automatic_icon_and_text_optical_alignment_is_subpixel_exact() {
        let ctx = egui::Context::default();
        let p = Palette::from_settings(&Settings::default(), None, false);
        for preset in ["jakarta", "system"] {
            theme::install_fonts_and_style(&ctx, &p, preset);
            let target = Pos2::new(100.0, 24.0);
            let mut checked_icons = 0usize;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let painter = ui.painter();
                let icons = [
                    icon::PLAYLIST, icon::GLOBE, icon::SPARKLE, icon::HEART, icon::HEART_FILL,
                    icon::DOTS, icon::PLAY, icon::PAUSE, icon::PREVIOUS, icon::NEXT,
                    icon::SHUFFLE, icon::REPEAT, icon::HISTORY, icon::FILTER, icon::MENU,
                    icon::CHEVRON_RIGHT, icon::CLOSE, icon::PLUS, icon::MINUS, icon::TRASH,
                    icon::LYRICS, icon::SWAP_SOURCE, icon::SEARCH, icon::SETTINGS,
                    icon::DOWNLOAD, icon::FOLDER, icon::DISC, icon::STATS, icon::QUEUE, icon::BAN,
                ];
                for code in icons {
                    for sz in [11.0f32, 13.0, 14.5, 16.0] {
                        let g = painter.layout_no_wrap(code.to_string(), theme::icon_font(sz), Color32::WHITE);
                        assert!(g.mesh_bounds.is_positive(), "empty icon mesh for preset={preset} sz={sz}");
                        let dp = icon_galley_pos(target, &g);
                        let actual_center = dp + g.mesh_bounds.center().to_vec2();
                        assert!(
                            (actual_center.x - target.x).abs() <= 0.05
                                && (actual_center.y - target.y).abs() <= 0.05,
                            "icon drifted ({preset}, sz={sz}): actual={actual_center:?} vs target={target:?}"
                        );
                        checked_icons += 1;
                    }
                }
                // Verify adjacent text cap-height center matches target.y (icon centerline) automatically
                for font in [
                    FontId::proportional(11.5),
                    FontId::proportional(13.0),
                    theme::bold(11.5),
                    theme::bold(13.0),
                    FontId::monospace(11.5),
                ] {
                    let cap_mid = cap_height_mid_y(painter, &font);
                    let ref_h = painter.layout_no_wrap("H".to_string(), font.clone(), Color32::WHITE);
                    let dp = aligned_galley_pos(target, Align2::LEFT_CENTER, &ref_h, Some(cap_mid));
                    let actual_cap_y = dp.y + ref_h.mesh_bounds.center().y;
                    assert!(
                        (actual_cap_y - target.y).abs() <= 0.05,
                        "text cap-height misaligned ({preset}, {font:?}): {actual_cap_y} vs {}",
                        target.y
                    );
                }
            });
            out.textures_delta.clear();
            assert_eq!(checked_icons, 30 * 4);
        }
    }

    #[test]
    fn modal_geometry_pins_footer_inside_card_and_clears_close_button() {
        for (sw, sh) in [(1280.0f32, 820.0), (640.0, 420.0), (480.0, 260.0)] {
            let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(sw, sh));
            let geo = compute_modal_geometry(screen, Vec2::new(470.0, 320.0), 54.0);
            let frect = geo.footer_rect.expect("footer rect must exist");
            assert!(geo.win_rect.width() <= sw, "modal overflows screen width");
            assert!(geo.win_rect.height() <= sh, "modal overflows screen height");
            assert!(geo.body_rect.top() >= geo.head_rect.bottom() - 0.01);
            assert!(frect.top() >= geo.body_rect.bottom() - 0.01);
            assert!((frect.bottom() - geo.win_rect.bottom()).abs() <= 0.01);
            assert!(frect.height() >= 48.0, "footer too short: {}", frect.height());
            // Header title max width strictly clears the 30px close button + padding
            assert!(geo.head_rect.left() + 18.0 + geo.title_max_w <= geo.head_rect.right() - 42.0);
        }
    }

    #[test]
    fn setting_row_stays_compact_inside_scroll_area() {
        let ctx = egui::Context::default();
        let p = Palette::from_settings(&Settings::default(), None, false);
        theme::install_fonts_and_style(&ctx, &p, "jakarta");
        let mut on = true;
        let mut used_h = 0.0f32;
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(600.0, 500.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                let top = ui.cursor().top();
                setting_row(
                    ui,
                    "Auto-sync (startup, changes & exit)",
                    Some("Automatically merges & pushes config, playlists, favorites & stats across all signed-in devices"),
                    &p,
                    |ui| {
                        let _ = toggle(ui, &mut on, &p);
                    },
                );
                used_h = ui.cursor().top() - top;
            });
        });
        out.textures_delta.clear();
        assert!(used_h >= 34.0 && used_h <= 110.0, "setting_row inflated inside ScrollArea: {used_h}px");
    }
}
