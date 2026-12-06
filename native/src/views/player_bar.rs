//! Docked full-width bottom player bar:
//! - Left: 48×48 rounded cover + title + artist (click toggles Now Playing drawer)
//! - Center: Shuffle, Previous, circular Play/Pause, Next, Repeat (off / all / one)
//! - Right: Downloads toggle, Mute/Volume icon, sleek volume slider + editable `%` input
//! - Bottom row: current time, sleek seek bar with hover timestamp preview, total duration.

use crate::app::App;
use crate::models::{format_time, RepeatMode};
use crate::textures::TexKind;
use crate::theme::{self, icon, Palette};
use crate::widgets;
use eframe::egui::{self, Align2, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};

pub fn show(app: &mut App, ui: &mut egui::Ui, p: &Palette) {
    let show_prog = app.settings.ui_player_progress;
    let bar_h = if show_prog { 88.0 } else { 64.0 };
    let ico_sz = (app.settings.pb_pad as f32).clamp(13.0, 22.0);
    let thumb_sz = (app.settings.thumb_size as f32).clamp(8.0, 18.0);
    let ctx = ui.ctx().clone();

    egui::Panel::bottom("mp-player-bar")
        .resizable(false)
        .show_separator_line(false)
        .exact_size(bar_h)
        .frame(
            egui::Frame::new()
                .fill(p.chrome_fill())
                .stroke(Stroke::new(1.0, p.border))
                .inner_margin(egui::Margin::symmetric(14, 7)),
        )
        .show(ui, |ui| {
            let full = ui.available_rect_before_wrap();
            let main_h = 48.0;
            let main_rect = Rect::from_min_size(full.min, Vec2::new(full.width(), main_h));
            let side_w = ((full.width() - 260.0) * 0.5).clamp(140.0, 360.0);

            // 1. LEFT: Now Playing thumbnail + title/artist + favorite heart button
            if app.settings.ui_player_now {
                let cur_info = app.current_track().map(|t| {
                    (
                        t.path.clone(),
                        t.display_title().to_string(),
                        t.display_artist().to_string(),
                        t.is_online(),
                        app.cover_source_for_track(t),
                    )
                });
                let fav_reserve = if cur_info.is_some() { 34.0 } else { 0.0 };
                let left_rect = Rect::from_min_size(main_rect.min, Vec2::new((side_w - fav_reserve).max(90.0), main_h));
                let click_resp = ui.interact(left_rect, egui::Id::unique("pb-now-click"), Sense::click());
                if click_resp.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                let art_rect = Rect::from_min_size(
                    Pos2::new(left_rect.left(), left_rect.center().y - 23.0),
                    Vec2::splat(46.0),
                );
                let tex = if app.settings.show_art {
                    cur_info
                        .as_ref()
                        .and_then(|(_, _, _, _, src)| src.as_deref())
                        .and_then(|s| app.textures.get(&ctx, TexKind::RowThumb, s))
                } else {
                    None
                };
                widgets::paint_cover(ui, art_rect, tex, 7.0, icon::MUSIC, p);

                let tx_x = art_rect.right() + 12.0;
                let tx_w = (left_rect.right() - tx_x - 8.0).max(40.0);
                let mut open_fav_for: Option<String> = None;
                if let Some((path, title, artist, online, _)) = cur_info {
                    let is_buf = app.playing && app.pos_tracker.buffering && !app.loading_stream;
                    let sub = if app.loading_stream {
                        "Resolving YouTube stream…".to_string()
                    } else if is_buf {
                        format!("{artist} · Buffering…")
                    } else if online {
                        format!("{artist} · YouTube")
                    } else {
                        artist
                    };
                    let title_font = theme::bold(13.5);
                    let sub_font = FontId::proportional(11.5);
                    let title_w = ui.painter().layout_no_wrap(title.clone(), title_font.clone(), p.tx1).size().x;
                    let sub_w = ui.painter().layout_no_wrap(sub.clone(), sub_font.clone(), p.tx2).size().x;
                    let used_w = title_w.max(sub_w).min(tx_w);

                    widgets::paint_text_elided(
                        ui,
                        Pos2::new(tx_x, left_rect.center().y - 8.5),
                        Align2::LEFT_CENTER,
                        &title,
                        title_font,
                        p.tx1,
                        tx_w,
                    );
                    widgets::paint_text_elided(
                        ui,
                        Pos2::new(tx_x, left_rect.center().y + 9.0),
                        Align2::LEFT_CENTER,
                        &sub,
                        sub_font,
                        if app.loading_stream || is_buf { p.accent2 } else { p.tx2 },
                        tx_w,
                    );
                    let active_pl = app.active_playlist_id();
                    let is_fav = app.favorites.is_any(&path, active_pl);
                    // Anchor heart right beside the track metadata (never stranded in empty space)
                    let heart_cx = (tx_x + used_w + 22.0).min(main_rect.left() + side_w - 16.0);
                    let heart_rect = Rect::from_center_size(
                        Pos2::new(heart_cx, left_rect.center().y),
                        Vec2::splat(28.0),
                    );
                    let mut hui = ui.new_child(egui::UiBuilder::new().max_rect(heart_rect));
                    let h_ico = if is_fav { icon::HEART_FILL } else { icon::HEART };
                    if widgets::icon_btn(&mut hui, h_ico, 28.0, 13.5, is_fav, false, p)
                        .on_hover_text(if is_fav { "Manage favorite (Global / Playlist)" } else { "Add to favorites…" })
                        .clicked()
                    {
                        open_fav_for = Some(path);
                    }
                } else {
                    ui.painter().text(
                        Pos2::new(tx_x, left_rect.center().y - 6.0),
                        Align2::LEFT_CENTER,
                        "Nothing playing",
                        theme::bold(13.0),
                        p.tx2,
                    );
                    ui.painter().text(
                        Pos2::new(tx_x, left_rect.center().y + 9.5),
                        Align2::LEFT_CENTER,
                        "Pick any track to start",
                        FontId::proportional(11.0),
                        p.tx3,
                    );
                }
                if let Some(fp) = open_fav_for {
                    app.open_favorite_modal(&fp);
                } else if click_resp.on_hover_text("Toggle Now Playing panel").clicked() {
                    app.settings.ui_np_open = !app.settings.ui_np_open;
                    app.save_settings_debounced();
                }
            }

            // 2. CENTER: Transport controls
            let center_w = 240.0;
            let center_rect = Rect::from_center_size(main_rect.center(), Vec2::new(center_w, main_h));
            let mut c_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(center_rect)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            c_ui.spacing_mut().item_spacing.x = 8.0;
            // Center horizontally
            let item_count = 3
                + usize::from(app.settings.ui_player_shuffle)
                + usize::from(app.settings.ui_player_repeat);
            let inner_w = 40.0 + (item_count.saturating_sub(1) as f32) * 34.0 + (item_count.saturating_sub(1) as f32) * 8.0;
            let pad_l = ((center_w - inner_w) * 0.5).max(0.0);
            c_ui.add_space(pad_l);

            if app.settings.ui_player_shuffle {
                let sh_tip = if app.shuffle { "Shuffle: on" } else { "Shuffle: off" };
                if widgets::icon_btn(&mut c_ui, icon::SHUFFLE, 34.0, ico_sz * 0.92, app.shuffle, false, p)
                    .on_hover_text(sh_tip)
                    .clicked()
                {
                    app.toggle_shuffle();
                }
            }

            if widgets::icon_btn(&mut c_ui, icon::PREVIOUS, 34.0, ico_sz, false, false, p)
                .on_hover_text("Previous track")
                .clicked()
            {
                app.play_prev(&ctx);
            }

            if widgets::play_circle_btn(&mut c_ui, app.playing, 40.0, ico_sz * 0.95, p)
                .on_hover_text(if app.playing { "Pause (Space)" } else { "Play (Space)" })
                .clicked()
            {
                app.toggle_play_pause(&ctx);
            }

            if widgets::icon_btn(&mut c_ui, icon::NEXT, 34.0, ico_sz, false, false, p)
                .on_hover_text("Next track")
                .clicked()
            {
                app.play_next(&ctx, true);
            }

            if app.settings.ui_player_repeat {
                let rmode = app.settings.repeat_mode();
                let r_ico = if rmode == RepeatMode::One { icon::REPEAT_ONE } else { icon::REPEAT };
                if widgets::icon_btn(&mut c_ui, r_ico, 34.0, ico_sz * 0.95, rmode != RepeatMode::Off, false, p)
                    .on_hover_text(rmode.label())
                    .clicked()
                {
                    let next = rmode.next();
                    app.settings.set_repeat_mode(next);
                    app.save_settings_debounced();
                    app.toast(next.label(), false);
                }
            }

            // 3. RIGHT: Volume icon + sleek slider + % input
            if app.settings.ui_player_volume {
                let right_rect = Rect::from_min_max(
                    Pos2::new(main_rect.right() - side_w, main_rect.top()),
                    main_rect.max,
                );
                let mut r_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(right_rect)
                        .layout(egui::Layout::right_to_left(egui::Align::Center)),
                );
                r_ui.spacing_mut().item_spacing.x = 6.0;

                // Editable volume percentage pill
                let (pct_rect, _) = r_ui.allocate_exact_size(Vec2::new(48.0, 26.0), Sense::hover());
                r_ui.painter().rect_filled(pct_rect, CornerRadius::same(6), p.btn_bg);
                r_ui.painter().rect_stroke(pct_rect, CornerRadius::same(6), Stroke::new(1.0, p.btn_bd_subtle), StrokeKind::Inside);
                let te_rect = Rect::from_min_max(
                    Pos2::new(pct_rect.left() + 4.0, pct_rect.top() + 2.0),
                    Pos2::new(pct_rect.right() - 15.0, pct_rect.bottom() - 2.0),
                );
                let mut te_ui = r_ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(te_rect)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                );
                te_ui.spacing_mut().interact_size.y = 0.0;
                let te_resp = te_ui.add(
                    egui::TextEdit::singleline(&mut app.volume_pct_text)
                        .frame(egui::Frame::new())
                        .desired_width(te_rect.width())
                        .align(egui::Align2::RIGHT_CENTER)
                        .font(FontId::proportional(11.5))
                        .text_color(p.tx1),
                );
                r_ui.painter().text(
                    Pos2::new(pct_rect.right() - 8.0, pct_rect.center().y),
                    Align2::CENTER_CENTER,
                    "%",
                    FontId::proportional(11.0),
                    p.tx2,
                );
                if te_resp.changed() {
                    let digits: String = app.volume_pct_text.chars().filter(|c| c.is_ascii_digit()).take(3).collect();
                    if digits != app.volume_pct_text {
                        app.volume_pct_text = digits;
                    }
                    if let Ok(v) = app.volume_pct_text.parse::<u16>() {
                        app.set_volume(v.min(100) as f32, false);
                    }
                }
                if te_resp.lost_focus() {
                    app.volume_pct_text = format!("{}", app.volume.round() as u8);
                    app.save_settings_debounced();
                }

                // Volume slider
                let slider_w = (side_w - 102.0).clamp(64.0, 128.0);
                let mut vol = app.volume;
                let (v_chg, v_rel, _) = widgets::sleek_slider(&mut r_ui, "vol", &mut vol, 0.0, 100.0, slider_w, thumb_sz.min(12.0), p);
                if v_chg {
                    app.set_volume(vol, true);
                }
                if v_rel {
                    app.save_settings_debounced();
                }

                // Dynamic volume icon (MUTE / VOLUME_LOW / VOLUME)
                let v_ico = if app.volume <= 0.1 {
                    icon::MUTE
                } else if app.volume < 50.0 {
                    icon::VOLUME_LOW
                } else {
                    icon::VOLUME
                };
                if widgets::icon_btn(&mut r_ui, v_ico, 28.0, 14.5, app.volume <= 0.1, false, p)
                    .on_hover_text(if app.volume <= 0.1 { "Unmute (M)" } else { "Mute (M)" })
                    .clicked()
                {
                    app.toggle_mute();
                }
            }

            // 4. PROGRESS ROW
            if show_prog {
                let prog_rect = Rect::from_min_max(
                    Pos2::new(full.left(), main_rect.bottom() + 4.0),
                    Pos2::new(full.right(), full.bottom()),
                );
                let cur_dur = app.current_duration_secs().max(0.0);
                let shown_pos = app.seek_preview.unwrap_or_else(|| app.display_position_secs());
                let cur_str = format_time(shown_pos);
                let tot_str = format_time(cur_dur);

                let time_w = 48.0;
                widgets::paint_text_crisp(
                    ui.painter(),
                    Pos2::new(prog_rect.left() + time_w - 6.0, prog_rect.center().y),
                    Align2::RIGHT_CENTER,
                    &cur_str,
                    FontId::monospace(11.5),
                    p.tx1,
                );
                widgets::paint_text_crisp(
                    ui.painter(),
                    Pos2::new(prog_rect.right() - time_w + 6.0, prog_rect.center().y),
                    Align2::LEFT_CENTER,
                    &tot_str,
                    FontId::monospace(11.5),
                    p.tx2,
                );

                let sb_rect = Rect::from_min_max(
                    Pos2::new(prog_rect.left() + time_w, prog_rect.top()),
                    Pos2::new(prog_rect.right() - time_w, prog_rect.bottom()),
                );
                let mut sb_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(sb_rect)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                );
                let mut pos_f = shown_pos as f32;
                let max_f = (cur_dur as f32).max(1.0);
                let (s_chg, s_rel, hover_frac) = widgets::sleek_slider(
                    &mut sb_ui,
                    "seek",
                    &mut pos_f,
                    0.0,
                    max_f,
                    sb_rect.width(),
                    thumb_sz,
                    p,
                );
                if s_chg && cur_dur > 0.0 {
                    app.seek_preview = Some(pos_f as f64);
                }
                if s_rel || (app.seek_preview.is_some() && !ctx.input(|i| i.pointer.primary_down())) {
                    if let Some(target) = app.seek_preview.take() {
                        app.seek_to(target);
                    }
                }
                if let Some(hf) = hover_frac.filter(|_| cur_dur > 0.0) {
                    let hx = sb_rect.left() + sb_rect.width() * hf;
                    let tip = format_time(hf as f64 * cur_dur);
                    let pill = Rect::from_center_size(Pos2::new(hx.clamp(sb_rect.left() + 20.0, sb_rect.right() - 20.0), sb_rect.top() - 10.0), Vec2::new(42.0, 18.0));
                    ui.painter().rect_filled(pill, CornerRadius::same(5), p.bg1);
                    ui.painter().rect_stroke(pill, CornerRadius::same(5), Stroke::new(1.0, p.border_strong), StrokeKind::Inside);
                    ui.painter().text(pill.center(), Align2::CENTER_CENTER, tip, FontId::monospace(10.0), p.tx1);
                }
            }
            // Silence unused RichText warning if needed
            let _ = RichText::new("");
        });
}
