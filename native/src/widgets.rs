//! Reusable polished UI primitives for Music Player Native (matching the crisp
//! 1px border design system of v0.22.164–v0.22.167 and `anime-app/native`).

use crate::theme::{self, Palette, with_alpha};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Response, RichText, Sense, Stroke,
    StrokeKind, TextureId, Ui, Vec2,
};
use std::cell::Cell;

thread_local! {
    /// Adaptive 1px contrast shadow/halo alpha for text painted over translucent artwork.
    static TEXT_SHADOW_ALPHA: Cell<u8> = const { Cell::new(0) };
}

pub fn set_text_shadow_for_palette(p: &Palette) {
    let a = if p.has_backdrop {
        let pa = p.panel_fill().a();
        if pa < 200 {
            (((200 - pa) as f32 / 120.0).clamp(0.0, 1.0) * 165.0).round() as u8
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

/// Temporarily disable backdrop text shadows inside solid opaque surfaces (modals, popups).
pub fn suppress_text_shadow() -> TextShadowGuard {
    let prev = TEXT_SHADOW_ALPHA.with(|c| c.replace(0));
    TextShadowGuard(prev)
}

/// Paint single-line text with an automatic subtle 1px contrast shadow (for light ink)
/// or light lift halo (for dark ink) when translucent artwork sits behind the panel.
pub fn paint_text_crisp(
    painter: &egui::Painter,
    pos: Pos2,
    align: Align2,
    text: &str,
    font: FontId,
    color: Color32,
) {
    let strength = TEXT_SHADOW_ALPHA.with(|c| c.get());
    if strength > 8 && color.a() > 90 {
        let luma = color.r() as u32 * 299 + color.g() as u32 * 587 + color.b() as u32 * 114;
        let scaled = ((strength as u32 * color.a() as u32) / 255) as u8;
        let shadow = if luma >= 128_000 {
            Color32::from_rgba_unmultiplied(0, 0, 0, scaled)
        } else {
            Color32::from_rgba_unmultiplied(248, 250, 253, ((scaled as f32) * 0.88) as u8)
        };
        painter.text(Pos2::new(pos.x, pos.y + 1.0), align, text, font.clone(), shadow);
    }
    painter.text(pos, align, text, font, color);
}

pub fn icon(code: &str, size: f32) -> RichText {
    RichText::new(code).font(theme::icon_font(size))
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
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            fallback_icon,
            theme::icon_font(sz),
            p.icon_fg,
        );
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
    let font_ico = theme::icon_font(14.5);
    let font_lbl = FontId::proportional(13.0);
    let ico_g = ui.painter().layout_no_wrap(ico.to_string(), font_ico, p.tx1);
    let lbl_g = if show_label {
        Some(ui.painter().layout_no_wrap(label.to_string(), font_lbl, p.tx1))
    } else {
        None
    };
    let pad_x = if show_label { 11.0 } else { 9.0 };
    let gap = if lbl_g.is_some() { 6.0 } else { 0.0 };
    let w = pad_x * 2.0 + ico_g.size().x + gap + lbl_g.as_ref().map_or(0.0, |g| g.size().x);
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
    paint_text_crisp(
        ui.painter(),
        Pos2::new(x, rect.center().y),
        Align2::LEFT_CENTER,
        ico,
        theme::icon_font(14.5),
        ico_col,
    );
    if show_label {
        x += ico_g.size().x + gap;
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
    let lbl_g = if !label.is_empty() {
        Some(ui.painter().layout_no_wrap(label.to_string(), FontId::proportional(font_size), p.tx1))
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
        ui.painter().text(
            Pos2::new(x + ico_w * 0.5, rect.center().y),
            Align2::CENTER_CENTER,
            code,
            theme::icon_font(ico_size),
            fg,
        );
        x += ico_w + gap;
    }
    if !label.is_empty() {
        ui.painter().text(
            Pos2::new(x, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            if primary || active { theme::bold(font_size) } else { FontId::proportional(font_size) },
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
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, ico, theme::icon_font(icon_px), fg);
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
    let nudge_x = if playing { 0.0 } else { 0.8 };
    ui.painter().text(
        Pos2::new(center.x + nudge_x, center.y),
        Align2::CENTER_CENTER,
        glyph,
        theme::icon_font(icon_px),
        fg,
    );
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
        ui.painter().text(
            cr.center(),
            Align2::CENTER_CENTER,
            theme::icon::CLOSE,
            theme::icon_font(11.0),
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
        ui.painter().text(
            Pos2::new(rect.left() + 15.0, rect.center().y),
            Align2::CENTER_CENTER,
            ico,
            theme::icon_font(13.5),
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
    let g = ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(11.0), col);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(g.size().x + 12.0, 20.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(6), with_alpha(col, if p.light_surface { 40 } else { 44 }));
    ui.painter().rect_stroke(rect, CornerRadius::same(6), Stroke::new(1.0, with_alpha(col, 138)), StrokeKind::Inside);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, theme::bold(11.0), col);
}

/// Single-row setting container with label, optional hint, and right-aligned control.
pub fn setting_row(
    ui: &mut Ui,
    label: &str,
    hint: Option<&str>,
    p: &Palette,
    control: impl FnOnce(&mut Ui),
) {
    ui.horizontal(|ui| {
        ui.set_min_height(34.0);
        let total_w = ui.available_width();
        let left_w = (total_w * 0.56).max(160.0);
        ui.allocate_ui_with_layout(
            Vec2::new(left_w, 34.0),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                ui.add_space(if hint.is_some() { 2.0 } else { 8.0 });
                ui.label(RichText::new(label).size(13.0).color(p.tx1));
                if let Some(h) = hint {
                    ui.label(RichText::new(h).size(11.0).color(p.tx3));
                }
            },
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.set_min_height(34.0);
            control(ui);
        });
    });
    ui.add_space(2.0);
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
    let mut close = false;
    let screen = ctx.content_rect();
    let win_w = max_size.x.min((screen.width() - 36.0).max(320.0));
    let win_h = max_size.y.min((screen.height() - 48.0).max(220.0));
    let win_rect = Rect::from_center_size(screen.center(), Vec2::new(win_w, win_h));
    let cr = CornerRadius::same(p.radius.clamp(10.0, 18.0).round() as u8);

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
                .fill(p.bg1)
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
                    let head_h = 48.0;
                    let (hrect, _) = ui.allocate_exact_size(Vec2::new(win_w, head_h), Sense::hover());
                    ui.painter().line_segment(
                        [Pos2::new(hrect.left(), hrect.bottom()), Pos2::new(hrect.right(), hrect.bottom())],
                        Stroke::new(1.0, p.border),
                    );
                    ui.painter().text(
                        Pos2::new(hrect.left() + 18.0, hrect.center().y),
                        Align2::LEFT_CENTER,
                        title,
                        theme::bold(16.0),
                        p.tx1,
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
                    // Body
                    let body_h = (win_h - head_h).max(80.0);
                    let body_rect = Rect::from_min_size(Pos2::new(hrect.left(), hrect.bottom()), Vec2::new(win_w, body_h));
                    let mut b_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(body_rect.shrink2(Vec2::new(18.0, 14.0)))
                            .layout(egui::Layout::top_down(egui::Align::LEFT)),
                    );
                    b_ui.set_clip_rect(body_rect);
                    body(&mut b_ui);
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

/// Build a `LayoutJob` combining an `anime-icons.ttf` vector glyph with proportional text.
/// Prevents tofu/missing-glyph boxes (`▯`) inside egui context menus & submenus.
pub fn icon_label_job(ico: &str, label: &str, icon_color: Color32, text_color: Color32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.append(
        ico,
        0.0,
        egui::TextFormat {
            font_id: theme::icon_font(13.0),
            color: icon_color,
            valign: egui::Align::Center,
            ..Default::default()
        },
    );
    job.append(
        label,
        8.0,
        egui::TextFormat {
            font_id: FontId::proportional(12.5),
            color: text_color,
            valign: egui::Align::Center,
            ..Default::default()
        },
    );
    job
}

/// Sleek context-menu action row rendering its icon with `theme::ICONS` (`anime-icons.ttf`).
pub fn menu_item(ui: &mut Ui, ico: &str, label: &str, color: Color32, p: &Palette) -> Response {
    let w = ui.available_width().max(176.0);
    let h = 28.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        ui.painter().rect_filled(rect, CornerRadius::same(6), p.btn_bg_hover);
    }
    let ico_col = if color == p.tx1 {
        if resp.hovered() { p.accent2 } else { p.tx2 }
    } else {
        color
    };
    ui.painter().text(
        Pos2::new(rect.left() + 14.0, rect.center().y),
        Align2::CENTER_CENTER,
        ico,
        theme::icon_font(13.0),
        ico_col,
    );
    ui.painter().text(
        Pos2::new(rect.left() + 28.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.5),
        color,
    );
    resp
}

/// Context-menu submenu row whose icon uses `theme::ICONS` (`anime-icons.ttf`) via `LayoutJob`.
pub fn menu_sub<R>(
    ui: &mut Ui,
    ico: &str,
    label: &str,
    p: &Palette,
    add_contents: impl FnOnce(&mut Ui) -> R,
) {
    let job = icon_label_job(ico, label, p.tx2, p.tx1);
    ui.scope(|ui| {
        ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::NONE;
        ui.visuals_mut().widgets.hovered.weak_bg_fill = p.btn_bg_hover;
        ui.visuals_mut().widgets.hovered.bg_stroke = Stroke::NONE;
        ui.visuals_mut().widgets.open.weak_bg_fill = p.btn_bg_hover;
        ui.visuals_mut().widgets.open.bg_stroke = Stroke::NONE;
        ui.spacing_mut().button_padding = Vec2::new(7.0, 5.0);
        let _ = ui.menu_button(job, add_contents);
    });
}

/// Paints a smooth multi-stop horizontal alpha fade gradient (left or right edge)
/// using a lightweight GPU vertex mesh (`0` shader cost) so horizontal carousels
/// fade gently instead of clipping harshly.
pub fn paint_horizontal_fade(ui: &Ui, rect: Rect, base_rgb: Color32, max_alpha: u8, fade_to_right: bool) {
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
    ui.painter().add(egui::Shape::mesh(mesh));
}

/// Compact pill segment toggle button (used for Quick Picks/Favorites, Global/Local, Stats mode).
pub fn seg_pill(ui: &mut Ui, ico: Option<&str>, label: &str, active: bool, height: f32, p: &Palette) -> Response {
    let font = if active { theme::bold(11.5) } else { FontId::proportional(11.5) };
    let text_g = ui.painter().layout_no_wrap(label.to_string(), font.clone(), p.tx1);
    let ico_w = if ico.is_some() { 16.0 } else { 0.0 };
    let pad_x = 9.0;
    let w = (pad_x * 2.0 + ico_w + text_g.size().x).max(height);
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
        with_alpha(p.bg2, if p.has_backdrop { 110 } else { 180 })
    };
    let bd = if active { p.btn_bd_active } else if resp.hovered() { p.btn_bd_hover } else { p.btn_bd_subtle };
    ui.painter().rect_filled(rect, cr, fill);
    ui.painter().rect_stroke(rect, cr, Stroke::new(1.0, bd), StrokeKind::Inside);

    let fg = if active { p.tx1 } else { p.tx2 };
    let mut cx = rect.left() + pad_x;
    if let Some(ic) = ico {
        ui.painter().text(
            Pos2::new(cx + 5.5, rect.center().y),
            Align2::CENTER_CENTER,
            ic,
            theme::icon_font(11.0),
            if active { p.accent2 } else { p.tx3 },
        );
        cx += ico_w;
    }
    ui.painter().text(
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
