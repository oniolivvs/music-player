//! Container-responsive Listening Stats view faithfully matching v0.22.166:
//! - Header + Reset stats button
//! - 4→2→1 responsive KPI cards (Listening time, Total plays, Tracks discovered, Library coverage)
//! - "Your current favorite" spotlight card
//! - 2→1 leaderboard cards (Most/Least played tracks, Top/Least played artists, Top albums)
//!   with readable titles (never crushed by progress bars!), play count & minutes.

use crate::app::{App, MainView};
use crate::models::{format_total_duration, StatRow};
use crate::theme::{self, icon, Palette, with_alpha};
use crate::widgets;
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};

pub fn show(app: &mut App, ui: &mut egui::Ui, p: &Palette) {
    let ctx = ui.ctx().clone();
    let s = app.stats_cache.clone();

    ui.horizontal(|ui| {
        let (ico_r, _) = ui.allocate_exact_size(Vec2::splat(42.0), Sense::hover());
        widgets::paint_cover(ui, ico_r, None, 10.0, icon::STATS, p);
        ui.add_space(6.0);
        ui.vertical(|ui| {
            ui.label(RichText::new("Listening stats").font(theme::bold(20.0)).color(p.tx1));
            let mins = (s.total_secs / 60.0).round() as u64;
            ui.label(
                RichText::new(format!(
                    "{} plays · {} min listened · {} distinct tracks · {} never played",
                    s.total_plays, mins, s.distinct_tracks, s.unplayed_count
                ))
                .size(12.0)
                .color(p.tx2),
            );
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if s.total_plays > 0 {
                if widgets::btn(ui, Some(icon::REFRESH), "Reset stats", 32.0, p).clicked() {
                    app.ask_reset_stats();
                }
            }
        });
    });
    ui.add_space(12.0);

    let mut play_path: Option<String> = None;
    let mut filter_text: Option<String> = None;

    egui::ScrollArea::vertical()
        .id_salt("mp-stats-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let avail = ui.available_width();
            let gap = 10.0;

            // 1. Responsive KPI row: 4 cols (>=680), 2 cols (>=360), else 1 col
            let kpi_cols = if avail >= 680.0 { 4 } else if avail >= 360.0 { 2 } else { 1 };
            let card_w = (avail - gap * (kpi_cols - 1) as f32) / kpi_cols as f32;
            let kpis = [
                (
                    "Listening time",
                    format_total_duration(s.total_secs.round() as u64),
                    format!("{} active-day span", s.active_days_span),
                    true,
                ),
                (
                    "Total plays",
                    format!("{}", s.total_plays),
                    format!("{:.1} min average", s.avg_mins_per_play),
                    false,
                ),
                (
                    "Tracks discovered",
                    format!("{}", s.distinct_tracks),
                    format!("{} still unplayed", s.unplayed_count),
                    false,
                ),
                (
                    "Library coverage",
                    format!("{}%", s.coverage_pct),
                    format!("{} tracks in library", s.library_count),
                    false,
                ),
            ];
            for row_chunk in kpis.chunks(kpi_cols) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for (title, value, sub, highlight) in row_chunk {
                        kpi_card(ui, card_w, title, value, sub, *highlight, p);
                    }
                });
                ui.add_space(gap);
            }

            if s.total_plays == 0 {
                ui.add_space(36.0);
                ui.vertical_centered(|ui| {
                    ui.label(widgets::icon(icon::STATS, 32.0).color(p.tx3));
                    ui.add_space(6.0);
                    ui.label(RichText::new("Play a few tracks to build your listening profile.").size(13.5).color(p.tx2));
                });
                return;
            }

            // 2. Favorite spotlight banner
            if let Some(fav) = &s.favorite {
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(avail, 48.0), Sense::click());
                if resp.hovered() && fav.path.is_some() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                let cr = CornerRadius::same(11);
                ui.painter().rect_filled(rect, cr, if resp.hovered() { p.btn_bg_hover } else { p.card_fill() });
                ui.painter().rect_stroke(rect, cr, Stroke::new(1.0, with_alpha(p.accent2, 110)), StrokeKind::Inside);

                let tag = "Your current favorite";
                ui.painter().text(Pos2::new(rect.left() + 14.0, rect.center().y), Align2::LEFT_CENTER, tag, theme::bold(12.0), p.accent2);
                let meta = format!("{} · {}× · {} min", fav.sub, fav.plays, (fav.secs / 60.0).round() as u64);
                let meta_g = ui.painter().layout_no_wrap(meta.clone(), FontId::proportional(11.5), p.tx2);
                ui.painter().text(Pos2::new(rect.right() - 14.0, rect.center().y), Align2::RIGHT_CENTER, meta, FontId::proportional(11.5), p.tx2);
                let title_l = rect.left() + 152.0;
                let title_r = (rect.right() - meta_g.size().x - 24.0).max(title_l + 60.0);
                widgets::paint_text_elided(
                    ui,
                    Pos2::new(title_l, rect.center().y),
                    Align2::LEFT_CENTER,
                    &fav.label,
                    theme::bold(13.0),
                    p.tx1,
                    title_r - title_l,
                );
                if resp.clicked() {
                    if let Some(fp) = &fav.path {
                        play_path = Some(fp.clone());
                    }
                }
                ui.add_space(gap);
            }

            // 3. Responsive 2-column or 1-column leaderboard cards
            let two_col = avail >= 740.0;
            let lb_w = if two_col { (avail - gap) * 0.5 } else { avail };

            let render_pair = |ui: &mut egui::Ui,
                               title_a: &str,
                               rows_a: &[StatRow],
                               title_b: &str,
                               rows_b: &[StatRow],
                               play_out: &mut Option<String>,
                               filter_out: &mut Option<String>| {
                if two_col {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        leaderboard_card(ui, lb_w, title_a, rows_a, p, play_out, filter_out);
                        leaderboard_card(ui, lb_w, title_b, rows_b, p, play_out, filter_out);
                    });
                } else {
                    leaderboard_card(ui, lb_w, title_a, rows_a, p, play_out, filter_out);
                    ui.add_space(gap);
                    leaderboard_card(ui, lb_w, title_b, rows_b, p, play_out, filter_out);
                }
            };

            render_pair(
                ui,
                "Most played tracks",
                &s.most_tracks,
                "Least played tracks",
                &s.least_tracks,
                &mut play_path,
                &mut filter_text,
            );
            ui.add_space(gap);
            render_pair(
                ui,
                "Top artists",
                &s.top_artists,
                "Least played artists",
                &s.least_artists,
                &mut play_path,
                &mut filter_text,
            );
            ui.add_space(gap);
            leaderboard_card(ui, avail, "Top albums", &s.top_albums, p, &mut play_path, &mut filter_text);
            ui.add_space(12.0);
        });

    if let Some(path) = play_path {
        app.play_by_path(&ctx, &path);
    } else if let Some(q) = filter_text {
        app.search_query = q;
        app.view = MainView::Library;
        app.rebuild_visible_tracks();
    }
}

fn kpi_card(ui: &mut egui::Ui, w: f32, label: &str, value: &str, sub: &str, highlight: bool, p: &Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 102.0), Sense::hover());
    let cr = CornerRadius::same(12);
    let fill = if highlight {
        with_alpha(theme::blend(p.bg2, p.accent, 0.14), if p.has_backdrop { p.panel_alpha.max(150) } else { 255 })
    } else {
        p.card_fill()
    };
    let bd = if highlight { with_alpha(p.accent2, 130) } else { p.border };
    ui.painter().rect_filled(rect, cr, fill);
    ui.painter().rect_stroke(rect, cr, Stroke::new(1.0, bd), StrokeKind::Inside);

    ui.painter().text(Pos2::new(rect.left() + 14.0, rect.top() + 18.0), Align2::LEFT_CENTER, label, FontId::proportional(11.8), p.tx2);
    ui.painter().text(Pos2::new(rect.left() + 14.0, rect.center().y + 2.0), Align2::LEFT_CENTER, value, theme::bold(24.0), p.tx1);
    ui.painter().text(Pos2::new(rect.left() + 14.0, rect.bottom() - 16.0), Align2::LEFT_CENTER, sub, FontId::proportional(11.0), p.tx3);
}

fn leaderboard_card(
    ui: &mut egui::Ui,
    w: f32,
    title: &str,
    rows: &[StatRow],
    p: &Palette,
    play_out: &mut Option<String>,
    filter_out: &mut Option<String>,
) {
    let cr = CornerRadius::same(12);
    egui::Frame::new()
        .fill(p.card_fill())
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(cr)
        .inner_margin(egui::Margin::same(14))
        .show(ui, |ui| {
            let inner_w = (w - 28.0).max(120.0);
            ui.set_width(inner_w);
            ui.vertical(|ui| {
                ui.set_width(inner_w);
                ui.label(RichText::new(title).font(theme::bold(13.5)).color(p.tx1));
                ui.add_space(6.0);
                if rows.is_empty() {
                    ui.label(RichText::new("No data yet.").size(12.0).color(p.tx3));
                    return;
                }
                let max_plays = rows.iter().map(|r| r.plays).max().unwrap_or(1).max(1) as f32;
                let row_w = inner_w;
                let stacked = row_w < 380.0;
                for (i, row) in rows.iter().enumerate() {
                    let rh = if stacked { 38.0 } else { 30.0 };
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(row_w, rh), Sense::click());
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        ui.painter().rect_filled(rect, CornerRadius::same(6), with_alpha(p.bg3, 180));
                    }
                    let mins = (row.secs / 60.0).round() as u64;
                    let frac = (row.plays as f32 / max_plays).clamp(0.08, 1.0);
                    let plays_txt = format!("{}×", row.plays);
                    let mins_txt = format!("{mins} min");

                    if stacked {
                        let stats_txt = format!("{plays_txt} · {mins_txt}");
                        let sg = ui.painter().layout_no_wrap(stats_txt.clone(), FontId::proportional(10.5), p.tx2);
                        ui.painter().text(Pos2::new(rect.left() + 6.0, rect.top() + 12.0), Align2::LEFT_CENTER, format!("{}", i + 1), FontId::monospace(10.5), p.tx3);
                        ui.painter().text(Pos2::new(rect.right() - 6.0, rect.top() + 12.0), Align2::RIGHT_CENTER, stats_txt, FontId::proportional(10.5), p.tx2);
                        let lbl_w = (row_w - 36.0 - sg.size().x).max(40.0);
                        widgets::paint_text_elided(ui, Pos2::new(rect.left() + 26.0, rect.top() + 12.0), Align2::LEFT_CENTER, &row.label, FontId::proportional(12.0), p.tx1, lbl_w);
                        let bar_r = Rect::from_min_max(Pos2::new(rect.left() + 26.0, rect.bottom() - 10.0), Pos2::new(rect.right() - 6.0, rect.bottom() - 5.0));
                        ui.painter().rect_filled(bar_r, CornerRadius::same(3), with_alpha(p.tx1, 22));
                        let fill_r = Rect::from_min_max(bar_r.min, Pos2::new(bar_r.left() + bar_r.width() * frac, bar_r.max.y));
                        ui.painter().rect_filled(fill_r, CornerRadius::same(3), p.accent2);
                    } else {
                        let cy = rect.center().y;
                        ui.painter().text(Pos2::new(rect.left() + 6.0, cy), Align2::LEFT_CENTER, format!("{}", i + 1), FontId::monospace(10.5), p.tx3);
                        let stats_w = 102.0;
                        let bar_w = (row_w * 0.22).clamp(56.0, 120.0);
                        let lbl_x = rect.left() + 28.0;
                        let bar_x = rect.right() - stats_w - bar_w - 10.0;
                        let lbl_w = (bar_x - lbl_x - 10.0).max(60.0);
                        widgets::paint_text_elided(ui, Pos2::new(lbl_x, cy), Align2::LEFT_CENTER, &row.label, FontId::proportional(12.2), p.tx1, lbl_w);
                        let bar_r = Rect::from_min_size(Pos2::new(bar_x, cy - 2.5), Vec2::new(bar_w, 5.0));
                        ui.painter().rect_filled(bar_r, CornerRadius::same(3), with_alpha(p.tx1, 22));
                        let fill_r = Rect::from_min_size(bar_r.min, Vec2::new(bar_w * frac, 5.0));
                        ui.painter().rect_filled(fill_r, CornerRadius::same(3), p.accent2);
                        ui.painter().text(Pos2::new(rect.right() - 56.0, cy), Align2::RIGHT_CENTER, plays_txt, theme::bold(11.5), p.tx1);
                        ui.painter().text(Pos2::new(rect.right() - 6.0, cy), Align2::RIGHT_CENTER, mins_txt, FontId::proportional(11.0), p.tx3);
                    }

                    if resp.clicked() {
                        if let Some(p_str) = &row.path {
                            *play_out = Some(p_str.clone());
                        } else if row.label != "Unknown Album" && row.label != "Unknown artist" {
                            *filter_out = Some(row.label.clone());
                        }
                    }
                }
            });
            let _ = Color32::TRANSPARENT;
        });
}
