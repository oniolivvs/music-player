//! Right side drawers:
//! - Now Playing (`#npPanel`): resizable via left drag handle, hero artwork, metadata,
//!   Lyrics toggle (synced LRC highlight + click to seek), Alternative source button, Up next queue.
//! - Downloads (`#dlBar`): Retry, Retry blocked, Stop all, live progress bars per download item.

use crate::app::App;
use crate::models::{active_lyric_index, format_time, DlStatus};
use crate::textures::TexKind;
use crate::theme::{self, icon, Palette, with_alpha};
use crate::widgets;
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};

pub fn show_now_playing(app: &mut App, ui: &mut egui::Ui, p: &Palette) {
    if !app.settings.ui_np_open {
        return;
    }
    let ctx = ui.ctx().clone();
    let np_w = app.settings.np_w.clamp(240.0, 540.0);
    let cr = CornerRadius::same(p.radius.round() as u8);

    let mut card_rect = Rect::NOTHING;
    let _panel_resp = egui::Panel::right("mp-np-drawer")
        .resizable(false)
        .show_separator_line(false)
        .exact_size(np_w + 8.0)
        .frame(egui::Frame::new().fill(Color32::TRANSPARENT).inner_margin(egui::Margin {
            left: 4,
            right: 8,
            top: 8,
            bottom: 8,
        }))
        .show(ui, |ui| {
            let frame_resp = egui::Frame::new()
                .fill(p.panel_fill())
                .stroke(Stroke::new(1.0, p.border))
                .corner_radius(cr)
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    // Header: "Now playing" + Lyrics + Alternative + Close
                    let tight_hdr = np_w < 295.0;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Now playing").font(theme::bold(13.0)).color(p.tx1));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            if widgets::icon_btn(ui, icon::CLOSE, 26.0, 11.5, false, true, p)
                                .on_hover_text("Close panel")
                                .clicked()
                            {
                                app.settings.ui_np_open = false;
                                app.save_settings_debounced();
                            }
                            let has_cur = app.current_track().is_some();
                            ui.add_enabled_ui(has_cur, |ui| {
                                let alt_resp = if tight_hdr {
                                    widgets::icon_btn(ui, icon::SWAP_SOURCE, 26.0, 12.5, false, true, p)
                                } else {
                                    widgets::btn(ui, Some(icon::SWAP_SOURCE), "Alt", 26.0, p)
                                };
                                if alt_resp
                                    .on_hover_text("Find a matching public alternative source")
                                    .clicked()
                                {
                                    if let Some(cp) = app.current_track().map(|t| t.path.clone()) {
                                        app.open_alternative_picker(&ctx, &cp);
                                    }
                                }
                                let lyr_lbl = if np_w < 252.0 { "" } else { "Lyrics" };
                                if widgets::btn_active(ui, Some(icon::LYRICS), lyr_lbl, 26.0, app.lyrics_open, p)
                                    .on_hover_text("Toggle synchronized lyrics & captions")
                                    .clicked()
                                {
                                    app.lyrics_open = !app.lyrics_open;
                                    if app.lyrics_open {
                                        app.fetch_current_lyrics(&ctx, false);
                                    }
                                }
                            });
                        });
                    });
                    ui.add_space(10.0);

                    // Hero cover art (square, responsive to drawer width)
                    let inner_w = ui.available_width();
                    let cur_data = app.current_track().map(|t| {
                        let plays_n = app.plays.get(&t.path).map(|s| s.n).unwrap_or(0);
                        (
                            t.path.clone(),
                            t.display_title().to_string(),
                            t.display_artist().to_string(),
                            t.album.clone(),
                            t.is_online(),
                            t.duration_secs,
                            plays_n,
                            app.cover_source_for_track(t),
                        )
                    });

                    let art_sz = if app.lyrics_open {
                        inner_w.min(148.0)
                    } else {
                        inner_w.min(280.0)
                    };
                    if let Some((_, title, artist, album, online, dur, plays_n, cover_src)) = cur_data {
                        let tex = cover_src
                            .as_deref()
                            .and_then(|s| app.textures.get(&ctx, TexKind::HeroCover, s));
                        ui.vertical_centered(|ui| {
                            let (arect, _) = ui.allocate_exact_size(Vec2::splat(art_sz), Sense::hover());
                            widgets::paint_cover(ui, arect, tex, 11.0, icon::MUSIC, p);
                        });
                        ui.add_space(8.0);
                        let cur = ui.cursor().min;
                        let tc = widgets::backdrop_adapted_color(Pos2::new(cur.x, cur.y + 8.0), inner_w, Align2::LEFT_CENTER, p.tx1);
                        let ac = widgets::backdrop_adapted_color(Pos2::new(cur.x, cur.y + 26.0), inner_w, Align2::LEFT_CENTER, p.tx2);
                        let mc = widgets::backdrop_adapted_color(Pos2::new(cur.x, cur.y + 42.0), inner_w, Align2::LEFT_CENTER, p.tx2);
                        ui.label(RichText::new(title).font(theme::bold(15.0)).color(tc));
                        ui.label(RichText::new(artist).size(12.5).color(ac));
                        let mut parts = Vec::new();
                        if !album.trim().is_empty() && !album.trim().eq_ignore_ascii_case("youtube") {
                            parts.push(widgets::truncate(&album, 30));
                        }
                        parts.push(if online { "YouTube stream".into() } else { "Local audio".into() });
                        if dur > 0 { parts.push(format_time(dur as f64)); }
                        if plays_n > 0 { parts.push(format!("{plays_n} plays")); }
                        ui.label(RichText::new(parts.join(" · ")).size(11.0).color(mc));
                    } else {
                        ui.vertical_centered(|ui| {
                            let (arect, _) = ui.allocate_exact_size(Vec2::splat(art_sz.min(200.0)), Sense::hover());
                            widgets::paint_cover(ui, arect, None, 11.0, icon::MUSIC, p);
                            ui.add_space(10.0);
                            ui.label(RichText::new("Nothing playing").font(theme::bold(14.0)).color(p.tx2));
                        });
                    }

                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(6.0);

                    if app.lyrics_open {
                        show_lyrics_pane(app, ui, p);
                    } else {
                        show_up_next_pane(app, ui, p);
                    }
                });
            card_rect = frame_resp.response.rect;
        });

    // Left gutter drag-resize handle strictly aligned with the rounded panel card's top/bottom edges
    if card_rect.height() > 0.0 {
        let gutter_cx = card_rect.left() - 4.0;
        let gutter = Rect::from_min_max(
            Pos2::new(gutter_cx - 4.0, card_rect.top()),
            Pos2::new(gutter_cx + 4.0, card_rect.bottom()),
        );
        let (delta, dbl) = widgets::resize_handle(ui, "np-rs", gutter, p);
        if let Some(dx) = delta {
            app.settings.np_w = (app.settings.np_w - dx).clamp(240.0, 540.0);
            app.save_settings_debounced();
        }
        if dbl {
            app.settings.np_w = 330.0;
            app.save_settings_debounced();
        }
    }
}

fn show_lyrics_pane(app: &mut App, ui: &mut egui::Ui, p: &Palette) {
    let ctx = ui.ctx().clone();
    ui.horizontal(|ui| {
        ui.label(RichText::new("Lyrics").font(theme::bold(12.5)).color(p.tx2));
        if !app.lyrics_source.is_empty() {
            widgets::badge(ui, &app.lyrics_source, p.accent2, p);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if widgets::icon_btn(ui, icon::REFRESH, 24.0, 11.5, false, true, p)
                .on_hover_text("Reload lyrics")
                .clicked()
            {
                app.fetch_current_lyrics(&ctx, true);
            }
        });
    });
    ui.add_space(4.0);
    if app.lyrics_loading {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(RichText::new("Searching LRCLIB & captions…").size(12.0).color(p.tx2));
        });
        return;
    }
    if app.lyrics_lines.is_empty() {
        let msg = if app.lyrics_status.trim().is_empty() {
            "No lyrics available for this track.".to_string()
        } else {
            app.lyrics_status.clone()
        };
        let has_track = app.current_track().is_some();
        let mut retry = false;
        ui.add_space(18.0);
        ui.vertical_centered(|ui| {
            let cur = ui.cursor().min;
            let ico_col = widgets::backdrop_adapted_color(Pos2::new(cur.x, cur.y + 12.0), 40.0, Align2::CENTER_CENTER, p.tx3);
            let txt_col = widgets::backdrop_adapted_color(Pos2::new(cur.x, cur.y + 38.0), ui.available_width(), Align2::CENTER_CENTER, p.tx2);
            widgets::paint_icon_box(ui, icon::LYRICS, 22.0, 28.0, ico_col);
            ui.add_space(6.0);
            ui.add(egui::Label::new(RichText::new(&msg).size(12.2).color(txt_col)).wrap());
            if has_track {
                ui.add_space(10.0);
                if widgets::btn(ui, Some(icon::REFRESH), "Try again", 26.0, p).clicked() {
                    retry = true;
                }
            }
        });
        if retry {
            app.fetch_current_lyrics(&ctx, true);
        }
        return;
    }
    let pos = app.display_position_secs();
    let active_idx = active_lyric_index(&app.lyrics_lines, pos);
    let mut seek_to: Option<f64> = None;
    egui::ScrollArea::vertical()
        .id_salt("mp-lyrics-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            for (i, line) in app.lyrics_lines.iter().enumerate() {
                if line.text.is_empty() { continue; }
                let is_cur = active_idx == Some(i);
                let col = if is_cur { p.accent2 } else { p.tx2 };
                let rt = if is_cur {
                    RichText::new(&line.text).font(theme::bold(13.5)).color(col)
                } else {
                    RichText::new(&line.text).size(12.5).color(col)
                };
                let resp = ui.add(egui::Label::new(rt).wrap().sense(if line.time_secs.is_some() { Sense::click() } else { Sense::hover() }));
                if is_cur && app.last_scrolled_lyric != Some(i) {
                    resp.scroll_to_me(Some(egui::Align::Center));
                    app.last_scrolled_lyric = Some(i);
                }
                if let Some(t) = line.time_secs {
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if resp.clicked() {
                        seek_to = Some(t);
                    }
                }
            }
        });
    if let Some(t) = seek_to {
        app.seek_to(t);
    }
}

fn show_up_next_pane(app: &mut App, ui: &mut egui::Ui, p: &Palette) {
    let ctx = ui.ctx().clone();
    let upcoming = app.upcoming_queue_entries(80);
    let cur = ui.cursor().min;
    let un_col = widgets::backdrop_adapted_color(Pos2::new(cur.x, cur.y + 8.0), 80.0, Align2::LEFT_CENTER, p.tx2);
    let q_col = widgets::backdrop_adapted_color(Pos2::new(cur.x + ui.available_width(), cur.y + 8.0), 80.0, Align2::RIGHT_CENTER, p.tx2);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Up next").font(theme::bold(12.5)).color(un_col));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(format!("{} queued", app.queue.len())).size(11.0).color(q_col));
        });
    });
    ui.add_space(4.0);
    if upcoming.is_empty() {
        let ec = widgets::backdrop_adapted_color(Pos2::new(cur.x, cur.y + 28.0), 90.0, Align2::LEFT_CENTER, p.tx2);
        ui.label(RichText::new("End of queue.").size(12.0).color(ec));
        return;
    }

    let mut jump_to: Option<usize> = None;
    let row_h = 44.0;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        egui::ScrollArea::vertical()
            .id_salt("mp-upnext-scroll")
            .auto_shrink([false, false])
            .show_rows(ui, row_h, upcoming.len(), |ui, range| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for r in range {
                let (ord_pos, ref path) = upcoming[r];
                let (title, artist, src) = if let Some(t) = app.track_by_path(path) {
                    (t.display_title().to_string(), t.display_artist().to_string(), app.cover_source_for_track(t))
                } else {
                    (path.rsplit(['\\', '/']).next().unwrap_or(path).to_string(), String::new(), None)
                };
                let tex = if app.settings.show_art {
                    src.as_deref().and_then(|s| app.textures.get(&ctx, TexKind::RowThumb, s))
                } else {
                    None
                };
                let w = ui.available_width();
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, row_h), Sense::click());
                if resp.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    ui.painter().rect_filled(rect, CornerRadius::same(6), with_alpha(p.bg3, 180));
                }
                let arect = Rect::from_min_size(Pos2::new(rect.left() + 4.0, rect.center().y - 16.0), Vec2::splat(32.0));
                widgets::paint_cover(ui, arect, tex, 5.0, icon::MUSIC_NOTE, p);
                let tx_x = arect.right() + 8.0;
                let tx_w = (rect.right() - tx_x - 10.0).max(40.0);
                widgets::paint_text_elided(ui, Pos2::new(tx_x, rect.center().y - 7.0), Align2::LEFT_CENTER, &title, FontId::proportional(12.2), p.tx1, tx_w);
                widgets::paint_text_elided(ui, Pos2::new(tx_x, rect.center().y + 7.5), Align2::LEFT_CENTER, &artist, FontId::proportional(10.8), p.tx3, tx_w);
                if resp.clicked() {
                    jump_to = Some(ord_pos);
                }
            }
        });
    });

    if let Some(op) = jump_to {
        app.play_order_pos(&ctx, op);
    }
}

pub fn show_downloads(app: &mut App, ui: &mut egui::Ui, p: &Palette) {
    if !app.dl_drawer_open {
        return;
    }
    let ctx = ui.ctx().clone();
    let cr = CornerRadius::same(p.radius.round() as u8);
    egui::Panel::right("mp-dl-drawer")
        .resizable(false)
        .show_separator_line(false)
        .exact_size(316.0)
        .frame(egui::Frame::new().fill(Color32::TRANSPARENT).inner_margin(egui::Margin {
            left: 4,
            right: 8,
            top: 8,
            bottom: 8,
        }))
        .show(ui, |ui| {
            egui::Frame::new()
                .fill(p.panel_fill())
                .stroke(Stroke::new(1.0, p.border))
                .corner_radius(cr)
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    let (active, total) = app.download_counts();
                    let gov = crate::yt_governor::snapshot();
                    ui.horizontal(|ui| {
                        widgets::paint_icon_box(ui, icon::DOWNLOAD, 14.0, 18.0, p.accent2);
                        ui.label(RichText::new(format!("Downloads ({active}/{total})")).font(theme::bold(13.5)).color(p.tx1));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if widgets::icon_btn(ui, icon::CLOSE, 26.0, 11.5, false, true, p)
                                .on_hover_text("Hide (downloads continue)")
                                .clicked()
                            {
                                app.dl_drawer_open = false;
                            }
                            if gov.cooldown_secs > 0 {
                                widgets::badge(ui, &format!("Anti-429 · {}s", gov.cooldown_secs), p.warn, p);
                            } else if gov.last_dl_bps > 0 && active > 0 {
                                widgets::badge(ui, &crate::yt_governor::format_bps(gov.last_dl_bps), p.good, p);
                            }
                        });
                    });
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
                        let has_failed = app.dl_items.iter().any(|d| matches!(d.status, DlStatus::Failed(_) | DlStatus::Cancelled));
                        let has_blocked = app.dl_items.iter().any(|d| matches!(d.status, DlStatus::Blocked(_)));
                        if has_failed && widgets::btn(ui, Some(icon::REFRESH), "Retry", 26.0, p).clicked() {
                            app.retry_failed_downloads(&ctx, false);
                        }
                        if has_blocked && widgets::btn(ui, Some(icon::BAN), "Retry blocked", 26.0, p).clicked() {
                            app.retry_failed_downloads(&ctx, true);
                        }
                        if active > 0 && widgets::btn_danger(ui, Some(icon::MEDIA_STOP), "Stop all", 26.0, p).clicked() {
                            app.stop_all_downloads();
                        }
                        if total > active && widgets::btn(ui, Some(icon::BROOM), "Clear done", 26.0, p).clicked() {
                            app.dl_items.retain(|d| matches!(d.status, DlStatus::Queued | DlStatus::Running { .. }));
                        }
                    });
                    ui.add_space(6.0);
                    ui.separator();
                    ui.add_space(6.0);

                    if app.dl_items.is_empty() {
                        ui.label(RichText::new("No active downloads.").size(12.0).color(p.tx3));
                        return;
                    }

                    let mut cancel_id: Option<String> = None;
                    egui::ScrollArea::vertical().id_salt("mp-dl-scroll").auto_shrink([false, false]).show(ui, |ui| {
                        for item in &app.dl_items {
                            let w = ui.available_width();
                            let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 54.0), Sense::hover());
                            ui.painter().rect_filled(rect, CornerRadius::same(8), p.card_fill());
                            ui.painter().rect_stroke(rect, CornerRadius::same(8), Stroke::new(1.0, p.border), StrokeKind::Inside);

                            let has_cancel = matches!(item.status, DlStatus::Queued | DlStatus::Running { .. });
                            let title_max_w = (rect.width() - if has_cancel { 44.0 } else { 20.0 }).max(60.0);
                            widgets::paint_text_elided(
                                ui,
                                Pos2::new(rect.left() + 10.0, rect.top() + 15.0),
                                Align2::LEFT_CENTER,
                                &item.title,
                                theme::bold(12.0),
                                p.tx1,
                                title_max_w,
                            );

                            let (status_txt, status_col, frac) = match &item.status {
                                DlStatus::Queued => {
                                    if let Some(note) = &item.status_note {
                                        (note.clone(), p.warn, 0.0)
                                    } else {
                                        ("Queued…".to_string(), p.tx3, 0.0)
                                    }
                                }
                                DlStatus::Running { pct } => {
                                    if let Some(note) = &item.status_note {
                                        (note.clone(), p.warn, *pct as f32 / 100.0)
                                    } else {
                                        let spd = crate::yt_governor::format_bps(item.bps);
                                        let label = if spd.is_empty() {
                                            format!("Downloading {pct}%")
                                        } else {
                                            format!("Downloading {pct}% · {spd}")
                                        };
                                        (label, p.accent2, *pct as f32 / 100.0)
                                    }
                                }
                                DlStatus::Done => ("Saved locally".to_string(), p.good, 1.0),
                                DlStatus::Failed(e) => (e.clone(), p.bad, 0.0),
                                DlStatus::Blocked(e) => (format!("Blocked: {e}"), p.warn, 0.0),
                                DlStatus::Cancelled => ("Cancelled".to_string(), p.tx3, 0.0),
                            };
                            let status_max_w = (rect.width() - 20.0).max(60.0);
                            widgets::paint_text_elided(
                                ui,
                                Pos2::new(rect.left() + 10.0, rect.top() + 31.0),
                                Align2::LEFT_CENTER,
                                &status_txt,
                                FontId::proportional(10.8),
                                status_col,
                                status_max_w,
                            );

                            let bar = Rect::from_min_max(Pos2::new(rect.left() + 10.0, rect.bottom() - 9.0), Pos2::new(rect.right() - 10.0, rect.bottom() - 5.0));
                            ui.painter().rect_filled(bar, CornerRadius::same(2), with_alpha(p.tx1, 20));
                            if frac > 0.0 {
                                ui.painter().rect_filled(Rect::from_min_max(bar.min, Pos2::new(bar.left() + bar.width() * frac, bar.max.y)), CornerRadius::same(2), status_col);
                            }

                            if matches!(item.status, DlStatus::Queued | DlStatus::Running { .. }) {
                                let xr = Rect::from_center_size(Pos2::new(rect.right() - 18.0, rect.top() + 18.0), Vec2::splat(22.0));
                                let mut xui = ui.new_child(egui::UiBuilder::new().max_rect(xr));
                                if widgets::icon_btn(&mut xui, icon::CLOSE, 22.0, 10.0, false, false, p).clicked() {
                                    cancel_id = Some(item.id.clone());
                                }
                            }
                            ui.add_space(4.0);
                        }
                    });
                    if let Some(id) = cancel_id {
                        app.cancel_download(&id);
                    }
                });
        });
}
