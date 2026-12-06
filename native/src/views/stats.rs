//! Modern container-responsive Listening Stats dashboard:
//! - Header + Plays/Time metric switcher + Reset stats
//! - 4→2→1 KPI cards (Listening time, Total plays + 7d delta, Tracks discovered + favs, Library coverage w/ progress bar)
//! - 14-day listening trend bar chart (interactive hover tooltips) + time-of-day rhythm + streak badges
//! - Dual Spotlight cards (#1 Track w/ cover art thumbnail & #1 Top Artist w/ share %)
//! - Responsive 2→1 leaderboards: Most played tracks (mini cover art), Top artists, Top playlists (clickable), Top albums
//! - Collapsible Least played tracks & artists section for focused readability.

use crate::app::{App, MainView, SettingsTab, StatsMetric};
use crate::models::{format_relative_ts, format_total_duration, now_millis, DayPoint, PlaylistStatRow, StatRow};
use crate::sync::SyncMode;
use crate::textures::TexKind;
use crate::theme::{self, icon, Palette, with_alpha};
use crate::widgets;
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};

pub fn show(app: &mut App, ui: &mut egui::Ui, p: &Palette) {
    let ctx = ui.ctx().clone();
    let s = app.stats_cache.clone();
    let by_time = app.stats_metric == StatsMetric::Time;

    // Header
    ui.horizontal(|ui| {
        let (ico_r, _) = ui.allocate_exact_size(Vec2::splat(42.0), Sense::hover());
        widgets::paint_cover(ui, ico_r, None, 10.0, icon::STATS, p);
        ui.add_space(6.0);
        ui.vertical(|ui| {
            ui.label(RichText::new("Listening stats").font(theme::bold(20.0)).color(p.tx1));
            let mins = (s.total_secs / 60.0).round() as u64;
            ui.label(
                RichText::new(format!(
                    "{} plays · {} min · {} artists · {} favorites",
                    s.total_plays, mins, s.distinct_artists, s.favorites_count
                ))
                .size(12.0)
                .color(p.tx2),
            );
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if s.total_plays > 0 {
                if widgets::btn(ui, Some(icon::REFRESH), "Reset", 28.0, p)
                    .on_hover_text("Reset listening statistics")
                    .clicked()
                {
                    app.ask_reset_stats();
                }
            }
            if widgets::seg_pill(ui, Some(icon::HISTORY), "Time", by_time, 26.0, p)
                .on_hover_text("Rank by total listening time")
                .clicked()
            {
                app.stats_metric = StatsMetric::Time;
            }
            if widgets::seg_pill(ui, Some(icon::STATS), "Plays", !by_time, 26.0, p)
                .on_hover_text("Rank by play count")
                .clicked()
            {
                app.stats_metric = StatsMetric::Plays;
            }
            // Local / Cloud persistence indicator pill (click syncs or opens Cloud & GitHub settings)
            let cloud_ready = app.has_configured_sync_backend();
            let last_ts = app.settings.sync_last_at.max(app.sync_meta.last_sync_at);
            let (sync_ico, sync_lbl, sync_tip) = if app.sync_busy {
                (icon::CLOUD, "Syncing…".to_string(), "Synchronizing stats with configured cloud target…".to_string())
            } else if cloud_ready && app.sync_status_err {
                (icon::CLOUD, "Sync error".to_string(), format!("{}\nClick to retry sync.", app.sync_status_text))
            } else if cloud_ready && app.is_sync_dirty() {
                (
                    icon::CLOUD,
                    "Cloud · pending".to_string(),
                    "Saved locally — waiting for auto-sync to cloud. Click to sync now.".to_string(),
                )
            } else if cloud_ready && last_ts > 0 {
                (
                    icon::CLOUD,
                    format!("Cloud · {}", format_relative_ts(last_ts, now_millis())),
                    "Stats saved locally and synced to cloud. Click to sync now.".to_string(),
                )
            } else if cloud_ready {
                (
                    icon::CLOUD,
                    "Cloud ready".to_string(),
                    "Stats saved locally. Click to run first cloud sync.".to_string(),
                )
            } else {
                (
                    icon::SAVE,
                    "Local".to_string(),
                    "Stats saved automatically on this PC. Click to configure GitHub / Cloud folder sync.".to_string(),
                )
            };
            if widgets::btn(ui, Some(sync_ico), &sync_lbl, 26.0, p)
                .on_hover_text(sync_tip)
                .clicked()
            {
                if cloud_ready {
                    app.trigger_cloud_sync(&ctx, SyncMode::TwoWay);
                } else {
                    app.settings_tab = SettingsTab::CloudSync;
                    app.open_settings_modal(&ctx);
                }
            }
        });
    });
    ui.add_space(12.0);

    let mut play_path: Option<String> = None;
    let mut filter_text: Option<String> = None;
    let mut open_playlist_id: Option<String> = None;

    egui::ScrollArea::vertical()
        .id_salt("mp-stats-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let avail = ui.available_width();
            let gap = 10.0;

            // 1. Responsive KPI strip (4 -> 2 -> 1 cols)
            let kpi_cols = if avail >= 680.0 { 4 } else if avail >= 360.0 { 2 } else { 1 };
            let card_w = (avail - gap * (kpi_cols - 1) as f32) / kpi_cols as f32;
            let kpis = [
                (
                    icon::HEADPHONES,
                    "Listening time",
                    format_total_duration(s.total_secs.round() as u64),
                    format!("{:.0} min/active day · {}d span", s.avg_mins_per_active_day, s.active_days_span),
                    true,
                    None,
                ),
                (
                    icon::PLAY,
                    "Total plays",
                    format!("{}", s.total_plays),
                    if s.plays_last_7_days > 0 {
                        format!("{} last 7d · {:.1} min avg", s.plays_last_7_days, s.avg_mins_per_play)
                    } else {
                        format!("{:.1} min average / play", s.avg_mins_per_play)
                    },
                    false,
                    None,
                ),
                (
                    icon::DISC,
                    "Discovered",
                    format!("{}", s.distinct_tracks),
                    format!("{} unplayed · {} favs", s.unplayed_count, s.favorites_count),
                    false,
                    None,
                ),
                (
                    icon::SPARKLE,
                    "Library coverage",
                    format!("{}%", s.coverage_pct),
                    format!("{}/{} tracks · {} artists", s.played_in_lib_count, s.library_count, s.distinct_artists),
                    false,
                    Some((s.coverage_pct as f32 / 100.0).clamp(0.0, 1.0)),
                ),
            ];
            for row_chunk in kpis.chunks(kpi_cols) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for (ico, title, value, sub, highlight, bar_frac) in row_chunk {
                        kpi_card(ui, card_w, ico, title, value, sub, *highlight, *bar_frac, p);
                    }
                });
                ui.add_space(gap);
            }

            if s.total_plays == 0 {
                ui.add_space(36.0);
                ui.vertical_centered(|ui| {
                    widgets::paint_icon_box(ui, icon::STATS, 32.0, 38.0, p.tx3);
                    ui.add_space(6.0);
                    ui.label(RichText::new("Play a few tracks to build your listening profile.").size(13.5).color(p.tx2));
                });
                return;
            }

            // 2. Dual Spotlight cards: #1 Track (with cover art) + #1 Top Artist
            let two_col = avail >= 720.0;
            let half_w = if two_col { (avail - gap) * 0.5 } else { avail };
            let fav_tex = s.favorite.as_ref().and_then(|fav| {
                if !app.settings.show_art { return None; }
                let fp = fav.path.as_deref()?;
                let src = app.track_by_path(fp).and_then(|t| app.cover_source_for_track(t))?;
                app.textures.get(&ctx, TexKind::RowThumb, &src)
            });
            if s.favorite.is_some() || s.top_artist_spotlight.is_some() {
                let draw_track_spot = |ui: &mut egui::Ui, w: f32, play_out: &mut Option<String>| {
                    let Some(fav) = &s.favorite else { return };
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 68.0), Sense::click());
                    if resp.hovered() && fav.path.is_some() {
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    let cr = CornerRadius::same(12);
                    ui.painter().rect_filled(rect, cr, if resp.hovered() { p.btn_bg_hover } else { p.card_fill() });
                    ui.painter().rect_stroke(rect, cr, Stroke::new(1.0, with_alpha(p.accent2, 115)), StrokeKind::Inside);
                    let ar = Rect::from_min_size(Pos2::new(rect.left() + 12.0, rect.center().y - 23.0), Vec2::splat(46.0));
                    widgets::paint_cover(ui, ar, fav_tex, 7.0, icon::MUSIC, p);
                    let tx_x = ar.right() + 11.0;
                    let tx_w = (rect.right() - tx_x - 14.0).max(60.0);
                    ui.painter().text(Pos2::new(tx_x, rect.top() + 16.0), Align2::LEFT_CENTER, "TOP TRACK · #1", theme::bold(9.8), p.accent2);
                    widgets::paint_text_elided(ui, Pos2::new(tx_x, rect.center().y + 1.0), Align2::LEFT_CENTER, &fav.label, theme::bold(13.5), p.tx1, tx_w);
                    let meta = format!("{} · {}× · {}", fav.sub, fav.plays, format_total_duration(fav.secs.round() as u64));
                    widgets::paint_text_elided(ui, Pos2::new(tx_x, rect.bottom() - 15.0), Align2::LEFT_CENTER, &meta, FontId::proportional(11.0), p.tx2, tx_w);
                    if resp.clicked() {
                        if let Some(fp) = &fav.path {
                            *play_out = Some(fp.clone());
                        }
                    }
                };
                let draw_artist_spot = |ui: &mut egui::Ui, w: f32, filter_out: &mut Option<String>| {
                    let Some(art) = &s.top_artist_spotlight else { return };
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 68.0), Sense::click());
                    if resp.hovered() {
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    let cr = CornerRadius::same(12);
                    ui.painter().rect_filled(rect, cr, if resp.hovered() { p.btn_bg_hover } else { p.card_fill() });
                    ui.painter().rect_stroke(rect, cr, Stroke::new(1.0, p.border_strong), StrokeKind::Inside);
                    let ar = Rect::from_min_size(Pos2::new(rect.left() + 12.0, rect.center().y - 23.0), Vec2::splat(46.0));
                    widgets::paint_cover(ui, ar, None, 23.0, icon::USER, p);
                    let tx_x = ar.right() + 11.0;
                    let tx_w = (rect.right() - tx_x - 14.0).max(60.0);
                    ui.painter().text(
                        Pos2::new(tx_x, rect.top() + 16.0),
                        Align2::LEFT_CENTER,
                        format!("TOP ARTIST · {}% OF PLAYS", art.share_pct),
                        theme::bold(9.8),
                        p.accent2,
                    );
                    widgets::paint_text_elided(ui, Pos2::new(tx_x, rect.center().y + 1.0), Align2::LEFT_CENTER, &art.name, theme::bold(13.5), p.tx1, tx_w);
                    let meta = format!(
                        "{} plays · {} · {} tracks",
                        art.plays,
                        format_total_duration(art.secs.round() as u64),
                        art.distinct_tracks
                    );
                    widgets::paint_text_elided(ui, Pos2::new(tx_x, rect.bottom() - 15.0), Align2::LEFT_CENTER, &meta, FontId::proportional(11.0), p.tx2, tx_w);
                    if resp.clicked() {
                        *filter_out = Some(art.name.clone());
                    }
                };
                if two_col {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        draw_track_spot(ui, half_w, &mut play_path);
                        draw_artist_spot(ui, half_w, &mut filter_text);
                    });
                } else {
                    draw_track_spot(ui, avail, &mut play_path);
                    ui.add_space(gap);
                    draw_artist_spot(ui, avail, &mut filter_text);
                }
                ui.add_space(gap);
            }

            // 3. Activity trends (14-day bar chart) + Time-of-day rhythm
            if avail >= 740.0 {
                let chart_w = ((avail - gap) * 0.65).floor();
                let rhythm_w = avail - gap - chart_w;
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    trend_chart_card(ui, chart_w, &s.trend_14d, by_time, s.current_streak_days, s.active_days_count, &s.peak_day_label, s.peak_day_plays, p);
                    dayparts_card(ui, rhythm_w, s.dayparts, s.plays_last_7_days, s.secs_last_7_days, p);
                });
            } else {
                trend_chart_card(ui, avail, &s.trend_14d, by_time, s.current_streak_days, s.active_days_count, &s.peak_day_label, s.peak_day_plays, p);
                ui.add_space(gap);
                dayparts_card(ui, avail, s.dayparts, s.plays_last_7_days, s.secs_last_7_days, p);
            }
            ui.add_space(gap);

            // 4. Most played tracks (with cover thumbs!) + Top artists
            let tracks_rows = if by_time { &s.most_tracks_by_time } else { &s.most_tracks };
            let artist_rows = if by_time { &s.top_artists_by_time } else { &s.top_artists };
            let album_rows = if by_time { &s.top_albums_by_time } else { &s.top_albums };

            // Pre-resolve mini thumbnails for Most played tracks
            let track_thumbs: Vec<Option<egui::TextureId>> = tracks_rows
                .iter()
                .map(|r| {
                    if !app.settings.show_art { return None; }
                    let fp = r.path.as_deref()?;
                    let src = app.track_by_path(fp).and_then(|t| app.cover_source_for_track(t))?;
                    app.textures.get(&ctx, TexKind::RowThumb, &src)
                })
                .collect();

            if two_col {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    leaderboard_card(ui, half_w, icon::MUSIC_NOTE, "Most played tracks", tracks_rows, Some(&track_thumbs), by_time, p, &mut play_path, &mut filter_text);
                    leaderboard_card(ui, half_w, icon::USER, "Top artists", artist_rows, None, by_time, p, &mut play_path, &mut filter_text);
                });
            } else {
                leaderboard_card(ui, avail, icon::MUSIC_NOTE, "Most played tracks", tracks_rows, Some(&track_thumbs), by_time, p, &mut play_path, &mut filter_text);
                ui.add_space(gap);
                leaderboard_card(ui, avail, icon::USER, "Top artists", artist_rows, None, by_time, p, &mut play_path, &mut filter_text);
            }
            ui.add_space(gap);

            // 5. Top playlists + Top albums
            if two_col {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    playlists_card(ui, half_w, &s.top_playlists, by_time, p, &mut open_playlist_id);
                    leaderboard_card(ui, half_w, icon::DISC, "Top albums", album_rows, None, by_time, p, &mut play_path, &mut filter_text);
                });
            } else {
                playlists_card(ui, avail, &s.top_playlists, by_time, p, &mut open_playlist_id);
                ui.add_space(gap);
                leaderboard_card(ui, avail, icon::DISC, "Top albums", album_rows, None, by_time, p, &mut play_path, &mut filter_text);
            }
            ui.add_space(gap);

            // 6. Collapsible "Least played" discovery section
            ui.horizontal(|ui| {
                let caret = if app.stats_show_least { icon::CHEVRON_DOWN } else { icon::CHEVRON_RIGHT };
                let lbl = if app.stats_show_least { "Hide least played" } else { "Show least played tracks & artists" };
                if widgets::btn(ui, Some(caret), lbl, 28.0, p).clicked() {
                    app.stats_show_least = !app.stats_show_least;
                }
            });
            if app.stats_show_least {
                ui.add_space(gap);
                if two_col {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        leaderboard_card(ui, half_w, icon::MUSIC, "Least played tracks", &s.least_tracks, None, by_time, p, &mut play_path, &mut filter_text);
                        leaderboard_card(ui, half_w, icon::USER, "Least played artists", &s.least_artists, None, by_time, p, &mut play_path, &mut filter_text);
                    });
                } else {
                    leaderboard_card(ui, avail, icon::MUSIC, "Least played tracks", &s.least_tracks, None, by_time, p, &mut play_path, &mut filter_text);
                    ui.add_space(gap);
                    leaderboard_card(ui, avail, icon::USER, "Least played artists", &s.least_artists, None, by_time, p, &mut play_path, &mut filter_text);
                }
            }
            ui.add_space(14.0);
        });

    if let Some(path) = play_path {
        app.play_by_path(&ctx, &path);
    } else if let Some(pid) = open_playlist_id {
        app.view = MainView::Playlist(pid);
        app.rebuild_visible_tracks();
    } else if let Some(q) = filter_text {
        app.search_query = q;
        app.view = MainView::Library;
        app.rebuild_visible_tracks();
    }
}

#[allow(clippy::too_many_arguments)]
fn kpi_card(
    ui: &mut egui::Ui,
    w: f32,
    ico: &str,
    label: &str,
    value: &str,
    sub: &str,
    highlight: bool,
    bar_frac: Option<f32>,
    p: &Palette,
) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 102.0), Sense::hover());
    let cr = CornerRadius::same(12);
    let fill = if highlight {
        with_alpha(
            theme::blend(p.bg2, p.accent, if p.light_surface { 0.16 } else { 0.22 }),
            if p.has_backdrop { p.card_fill().a().max(118) } else { 255 },
        )
    } else {
        p.card_fill()
    };
    let bd = if highlight { with_alpha(p.accent2, 145) } else { p.border };
    ui.painter().rect_filled(rect, cr, fill);
    ui.painter().rect_stroke(rect, cr, Stroke::new(1.0, bd), StrokeKind::Inside);

    ui.painter().text(
        Pos2::new(rect.left() + 14.0, rect.top() + 18.0),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(11.6),
        p.tx2,
    );
    widgets::paint_icon_centered(
        ui.painter(),
        Pos2::new(rect.right() - 20.5, rect.top() + 18.0),
        ico,
        13.0,
        if highlight { p.accent2 } else { p.tx3 },
    );
    widgets::paint_text_elided(
        ui,
        Pos2::new(rect.left() + 14.0, rect.center().y - if bar_frac.is_some() { 2.0 } else { 0.0 }),
        Align2::LEFT_CENTER,
        value,
        theme::bold(23.5),
        p.tx1,
        (w - 28.0).max(40.0),
    );
    if let Some(frac) = bar_frac {
        let track_r = Rect::from_min_size(
            Pos2::new(rect.left() + 14.0, rect.bottom() - 29.0),
            Vec2::new((w - 28.0).max(30.0), 4.5),
        );
        ui.painter().rect_filled(track_r, CornerRadius::same(3), with_alpha(p.tx3, 55));
        if frac > 0.0 {
            let fw = (track_r.width() * frac).max(5.0);
            let fill_r = Rect::from_min_size(track_r.min, Vec2::new(fw, track_r.height()));
            ui.painter().rect_filled(fill_r, CornerRadius::same(3), p.accent2);
        }
    }
    widgets::paint_text_elided(
        ui,
        Pos2::new(rect.left() + 14.0, rect.bottom() - 14.0),
        Align2::LEFT_CENTER,
        sub,
        FontId::proportional(10.6),
        p.tx3,
        (w - 28.0).max(40.0),
    );
}

#[allow(clippy::too_many_arguments)]
fn trend_chart_card(
    ui: &mut egui::Ui,
    w: f32,
    points: &[DayPoint],
    by_time: bool,
    streak: u32,
    active_days: usize,
    peak_label: &str,
    peak_plays: u64,
    p: &Palette,
) {
    let cr = CornerRadius::same(12);
    egui::Frame::new()
        .fill(p.card_fill())
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(cr)
        .inner_margin(egui::Margin::same(14))
        .show(ui, |ui| {
            let inner_w = (w - 28.0).max(160.0);
            ui.set_width(inner_w);
            ui.vertical(|ui| {
                ui.set_width(inner_w);
                ui.horizontal(|ui| {
                    widgets::paint_icon_box(ui, icon::STATS, 13.0, 16.0, p.accent2);
                    ui.label(RichText::new("14-day listening trend").font(theme::bold(13.0)).color(p.tx1));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        if peak_plays > 0 {
                            widgets::badge(ui, &format!("Peak {peak_plays}× ({peak_label})"), p.tx2, p);
                        }
                        if streak > 0 {
                            widgets::badge(ui, &format!("{streak}d streak"), p.good, p);
                        } else if active_days > 0 {
                            widgets::badge(ui, &format!("{active_days} active d"), p.tx2, p);
                        }
                    });
                });
                ui.add_space(10.0);

                let chart_h = 104.0;
                let label_h = 18.0;
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(inner_w, chart_h + label_h), Sense::hover());
                let plot = Rect::from_min_max(rect.min, Pos2::new(rect.right(), rect.top() + chart_h));

                // Subtle horizontal baseline & 50% grid line
                ui.painter().line_segment(
                    [Pos2::new(plot.left(), plot.bottom()), Pos2::new(plot.right(), plot.bottom())],
                    Stroke::new(1.0, with_alpha(p.tx3, 60)),
                );
                let mid_y = plot.top() + plot.height() * 0.5;
                ui.painter().line_segment(
                    [Pos2::new(plot.left(), mid_y), Pos2::new(plot.right(), mid_y)],
                    Stroke::new(0.75, with_alpha(p.tx3, 30)),
                );

                let n = points.len().max(1);
                let max_val = points
                    .iter()
                    .map(|pt| if by_time { pt.secs / 60.0 } else { pt.plays as f64 })
                    .fold(0.0f64, f64::max)
                    .max(1.0);
                let slot_w = plot.width() / n as f32;
                let bar_w = (slot_w * 0.62).clamp(6.0, 26.0);
                let hover_pos = resp.hover_pos();
                let mut hovered_pt: Option<(&DayPoint, Pos2)> = None;

                for (i, pt) in points.iter().enumerate() {
                    let val = if by_time { pt.secs / 60.0 } else { pt.plays as f64 };
                    let cx = plot.left() + slot_w * (i as f32 + 0.5);
                    let slot_r = Rect::from_min_max(
                        Pos2::new(plot.left() + slot_w * i as f32, plot.top()),
                        Pos2::new(plot.left() + slot_w * (i as f32 + 1.0), plot.bottom()),
                    );
                    let is_hov = hover_pos.is_some_and(|hp| slot_r.contains(hp));
                    let is_today = i + 1 == n;
                    let bh = if val > 0.0 {
                        ((val / max_val) as f32 * (plot.height() - 8.0)).max(5.0)
                    } else {
                        2.5
                    };
                    let bar_r = Rect::from_min_max(
                        Pos2::new(cx - bar_w * 0.5, plot.bottom() - bh),
                        Pos2::new(cx + bar_w * 0.5, plot.bottom()),
                    );
                    let col = if val <= 0.0 {
                        with_alpha(p.tx3, if is_hov { 95 } else { 42 })
                    } else if is_hov {
                        p.accent2
                    } else if is_today {
                        p.accent
                    } else {
                        with_alpha(p.accent2, 185)
                    };
                    ui.painter().rect_filled(bar_r, CornerRadius { nw: 4, ne: 4, sw: 1, se: 1 }, col);
                    if is_hov {
                        hovered_pt = Some((pt, Pos2::new(cx, bar_r.top())));
                    }

                    // Sparse evenly spaced date ticks (first, ~every 4th, today — never adjacent to day 0)
                    if i == 0 || i == n - 1 || (n >= 10 && i > 1 && i % 4 == 0 && i < n - 2) {
                        let lbl = if is_today { "Today" } else { pt.short_label.as_str() };
                        widgets::paint_text_crisp(
                            ui.painter(),
                            Pos2::new(cx, plot.bottom() + 10.0),
                            Align2::CENTER_CENTER,
                            &lbl,
                            FontId::proportional(10.8),
                            if is_today { p.tx1 } else { p.tx2 },
                        );
                    }
                }

                // Floating tooltip on hovered bar
                if let Some((pt, anchor)) = hovered_pt {
                    let mins = (pt.secs / 60.0).round() as u64;
                    let tip = format!("{} · {}× · {} min", pt.key, pt.plays, mins);
                    let g = ui.painter().layout_no_wrap(tip.clone(), FontId::proportional(11.2), p.tx1);
                    let tw = g.size().x + 16.0;
                    let tx = anchor.x.clamp(plot.left() + tw * 0.5, plot.right() - tw * 0.5);
                    let ty = (anchor.y - 16.0).max(plot.top() + 10.0);
                    let tr = Rect::from_center_size(Pos2::new(tx, ty), Vec2::new(tw, 22.0));
                    ui.painter().rect_filled(tr, CornerRadius::same(5), p.bg1);
                    ui.painter().rect_stroke(tr, CornerRadius::same(5), Stroke::new(1.0, p.border_strong), StrokeKind::Inside);
                    ui.painter().text(tr.center(), Align2::CENTER_CENTER, tip, FontId::proportional(11.2), p.tx1);
                }
            });
        });
}

fn dayparts_card(
    ui: &mut egui::Ui,
    w: f32,
    dayparts: [u64; 4],
    plays_7d: u64,
    secs_7d: f64,
    p: &Palette,
) {
    let cr = CornerRadius::same(12);
    egui::Frame::new()
        .fill(p.card_fill())
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(cr)
        .inner_margin(egui::Margin::same(14))
        .show(ui, |ui| {
            let inner_w = (w - 28.0).max(140.0);
            ui.set_width(inner_w);
            ui.vertical(|ui| {
                ui.set_width(inner_w);
                ui.horizontal(|ui| {
                    widgets::paint_icon_box(ui, icon::HISTORY, 13.0, 16.0, p.accent2);
                    ui.label(RichText::new("Listening rhythm").font(theme::bold(13.0)).color(p.tx1));
                });
                ui.add_space(10.0);

                let total: u64 = dayparts.iter().sum::<u64>().max(1);
                let labels = [
                    ("Night", "00–06", dayparts[0]),
                    ("Morning", "06–12", dayparts[1]),
                    ("Afternoon", "12–18", dayparts[2]),
                    ("Evening", "18–24", dayparts[3]),
                ];
                let peak = dayparts.iter().copied().max().unwrap_or(0);
                for (name, hours, count) in labels {
                    let frac = (count as f32 / total as f32).clamp(0.0, 1.0);
                    let pct = (frac * 100.0).round() as u32;
                    let (r, _) = ui.allocate_exact_size(Vec2::new(inner_w, 22.0), Sense::hover());
                    ui.painter().text(Pos2::new(r.left(), r.center().y), Align2::LEFT_CENTER, name, FontId::proportional(11.3), p.tx1);
                    let bar_l = r.left() + 66.0;
                    let bar_r = (r.right() - 36.0).max(bar_l + 24.0);
                    let track = Rect::from_min_max(Pos2::new(bar_l, r.center().y - 3.5), Pos2::new(bar_r, r.center().y + 3.5));
                    ui.painter().rect_filled(track, CornerRadius::same(3), with_alpha(p.tx3, 45));
                    if count > 0 {
                        let fw = (track.width() * frac).max(5.0);
                        let fill = Rect::from_min_size(track.min, Vec2::new(fw, track.height()));
                        let col = if count == peak { p.accent } else { with_alpha(p.accent2, 185) };
                        ui.painter().rect_filled(fill, CornerRadius::same(3), col);
                    }
                    ui.painter().text(
                        Pos2::new(r.right(), r.center().y),
                        Align2::RIGHT_CENTER,
                        format!("{pct}%"),
                        FontId::monospace(10.3),
                        if count == peak && count > 0 { p.accent2 } else { p.tx3 },
                    );
                    let _ = hours;
                    ui.add_space(2.0);
                }
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!(
                        "Last 7 days: {} plays · {}",
                        plays_7d,
                        format_total_duration(secs_7d.round() as u64)
                    ))
                    .size(10.8)
                    .color(p.tx3),
                );
            });
        });
}

fn playlists_card(
    ui: &mut egui::Ui,
    w: f32,
    rows: &[PlaylistStatRow],
    by_time: bool,
    p: &Palette,
    open_playlist_out: &mut Option<String>,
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
                ui.horizontal(|ui| {
                    widgets::paint_icon_box(ui, icon::PLAYLIST, 13.0, 16.0, p.accent2);
                    ui.label(RichText::new("Top playlists").font(theme::bold(13.5)).color(p.tx1));
                });
                ui.add_space(6.0);
                if rows.is_empty() {
                    ui.label(RichText::new("No playlists yet.").size(12.0).color(p.tx3));
                    return;
                }
                let max_val = rows
                    .iter()
                    .map(|r| if by_time { r.secs } else { r.plays as f64 })
                    .fold(0.0f64, f64::max)
                    .max(1.0);
                for (i, pl) in rows.iter().enumerate() {
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(inner_w, 36.0), Sense::click());
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        ui.painter().rect_filled(rect, CornerRadius::same(6), with_alpha(p.bg3, 175));
                    }
                    let rank_col = rank_color(i, p);
                    ui.painter().text(Pos2::new(rect.left() + 10.0, rect.center().y), Align2::CENTER_CENTER, format!("{}", i + 1), theme::bold(11.0), rank_col);
                    let metric_txt = if by_time {
                        format_total_duration(pl.secs.round() as u64)
                    } else {
                        format!("{}×", pl.plays)
                    };
                    let heard_pct = if pl.total_tracks > 0 {
                        ((pl.heard_tracks as f64 / pl.total_tracks as f64) * 100.0).round() as u32
                    } else {
                        0
                    };
                    let sub_txt = if pl.fav_count > 0 {
                        format!("{}/{} heard ({heard_pct}%) · {} favs", pl.heard_tracks, pl.total_tracks, pl.fav_count)
                    } else {
                        format!("{}/{} heard ({heard_pct}%)", pl.heard_tracks, pl.total_tracks)
                    };
                    let tx_x = rect.left() + 26.0;
                    let tx_w = (rect.right() - tx_x - 86.0).max(50.0);
                    widgets::paint_text_elided(ui, Pos2::new(tx_x, rect.center().y - 6.5), Align2::LEFT_CENTER, &pl.name, theme::bold(12.0), p.tx1, tx_w);
                    widgets::paint_text_elided(ui, Pos2::new(tx_x, rect.center().y + 7.5), Align2::LEFT_CENTER, &sub_txt, FontId::proportional(10.2), p.tx3, tx_w);
                    ui.painter().text(Pos2::new(rect.right() - 8.0, rect.center().y - 5.0), Align2::RIGHT_CENTER, metric_txt, theme::bold(11.0), p.tx1);

                    let val = if by_time { pl.secs } else { pl.plays as f64 };
                    let frac = (val / max_val) as f32;
                    let bar_w = 56.0f32;
                    let br = Rect::from_min_size(Pos2::new(rect.right() - 8.0 - bar_w, rect.center().y + 5.0), Vec2::new(bar_w, 4.0));
                    ui.painter().rect_filled(br, CornerRadius::same(2), with_alpha(p.tx3, 45));
                    if val > 0.0 {
                        ui.painter().rect_filled(
                            Rect::from_min_size(br.min, Vec2::new((bar_w * frac).max(4.0), 4.0)),
                            CornerRadius::same(2),
                            if i == 0 { p.accent } else { p.accent2 },
                        );
                    }
                    if resp.clicked() {
                        *open_playlist_out = Some(pl.id.clone());
                    }
                }
            });
        });
}

#[allow(clippy::too_many_arguments)]
fn leaderboard_card(
    ui: &mut egui::Ui,
    w: f32,
    ico: &str,
    title: &str,
    rows: &[StatRow],
    thumbs: Option<&[Option<egui::TextureId>]>,
    by_time: bool,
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
                ui.horizontal(|ui| {
                    widgets::paint_icon_box(ui, ico, 13.0, 16.0, p.accent2);
                    ui.label(RichText::new(title).font(theme::bold(13.5)).color(p.tx1));
                });
                ui.add_space(6.0);
                if rows.is_empty() {
                    ui.label(RichText::new("No data yet.").size(12.0).color(p.tx3));
                    return;
                }
                let max_val = rows
                    .iter()
                    .map(|r| if by_time { r.secs } else { r.plays as f64 })
                    .fold(0.0f64, f64::max)
                    .max(1.0);
                let has_thumbs = thumbs.is_some();
                for (i, row) in rows.iter().enumerate() {
                    let rh = if has_thumbs { 36.0 } else { 32.0 };
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(inner_w, rh), Sense::click());
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        ui.painter().rect_filled(rect, CornerRadius::same(6), with_alpha(p.bg3, 175));
                    }
                    let val = if by_time { row.secs } else { row.plays as f64 };
                    let frac = (val / max_val).clamp(0.06, 1.0) as f32;
                    let mins_txt = format_total_duration(row.secs.round() as u64);
                    let plays_txt = format!("{}×", row.plays);
                    let (primary_stat, secondary_stat) = if by_time {
                        (mins_txt, plays_txt)
                    } else {
                        (plays_txt, mins_txt)
                    };

                    // Rank badge
                    ui.painter().text(
                        Pos2::new(rect.left() + 10.0, rect.center().y),
                        Align2::CENTER_CENTER,
                        format!("{}", i + 1),
                        if i < 3 { theme::bold(11.2) } else { FontId::monospace(10.6) },
                        rank_color(i, p),
                    );

                    let mut tx_x = rect.left() + 24.0;
                    if let Some(th_slice) = thumbs {
                        let tex = th_slice.get(i).copied().flatten();
                        let ar = Rect::from_min_size(Pos2::new(tx_x, rect.center().y - 13.0), Vec2::splat(26.0));
                        widgets::paint_cover(ui, ar, tex, 4.0, icon::MUSIC_NOTE, p);
                        tx_x = ar.right() + 8.0;
                    }

                    let show_bar = inner_w >= 340.0;
                    let bar_w = if show_bar { (inner_w * 0.16).clamp(38.0, 74.0) } else { 0.0 };
                    let stat_reserve = 82.0 + if show_bar { bar_w + 10.0 } else { 0.0 };
                    let tx_w = (rect.right() - tx_x - stat_reserve).max(46.0);

                    if !row.sub.is_empty() && has_thumbs {
                        widgets::paint_text_elided(ui, Pos2::new(tx_x, rect.center().y - 6.0), Align2::LEFT_CENTER, &row.label, FontId::proportional(12.0), p.tx1, tx_w);
                        widgets::paint_text_elided(ui, Pos2::new(tx_x, rect.center().y + 7.0), Align2::LEFT_CENTER, &row.sub, FontId::proportional(10.0), p.tx3, tx_w);
                    } else if !row.sub.is_empty() {
                        widgets::paint_text_elided(ui, Pos2::new(tx_x, rect.center().y - 5.5), Align2::LEFT_CENTER, &row.label, FontId::proportional(11.8), p.tx1, tx_w);
                        widgets::paint_text_elided(ui, Pos2::new(tx_x, rect.center().y + 6.8), Align2::LEFT_CENTER, &row.sub, FontId::proportional(9.8), p.tx3, tx_w);
                    } else {
                        widgets::paint_text_elided(ui, Pos2::new(tx_x, rect.center().y), Align2::LEFT_CENTER, &row.label, FontId::proportional(12.0), p.tx1, tx_w);
                    }

                    if show_bar {
                        let br_x = rect.right() - 82.0 - bar_w;
                        let track_r = Rect::from_min_size(Pos2::new(br_x, rect.center().y - 2.5), Vec2::new(bar_w, 5.0));
                        ui.painter().rect_filled(track_r, CornerRadius::same(3), with_alpha(p.tx3, 42));
                        let fill_r = Rect::from_min_size(track_r.min, Vec2::new((bar_w * frac).max(4.0), 5.0));
                        ui.painter().rect_filled(fill_r, CornerRadius::same(3), if i == 0 { p.accent } else { with_alpha(p.accent2, 200) });
                    }

                    ui.painter().text(
                        Pos2::new(rect.right() - 6.0, rect.center().y - 5.2),
                        Align2::RIGHT_CENTER,
                        primary_stat,
                        theme::bold(10.8),
                        p.tx1,
                    );
                    ui.painter().text(
                        Pos2::new(rect.right() - 6.0, rect.center().y + 6.8),
                        Align2::RIGHT_CENTER,
                        secondary_stat,
                        FontId::proportional(9.7),
                        p.tx3,
                    );

                    if resp.clicked() {
                        if let Some(fp) = &row.path {
                            *play_out = Some(fp.clone());
                        } else {
                            *filter_out = Some(row.label.clone());
                        }
                    }
                }
            });
        });
}

fn rank_color(i: usize, p: &Palette) -> Color32 {
    match i {
        0 => if p.light_surface { Color32::from_rgb(161, 98, 7) } else { Color32::from_rgb(251, 191, 36) },
        1 => p.accent2,
        2 => if p.light_surface { Color32::from_rgb(154, 52, 18) } else { Color32::from_rgb(251, 146, 60) },
        _ => p.tx3,
    }
}
