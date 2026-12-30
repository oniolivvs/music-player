//! YouTube Home Feed, Search Results (Videos + Playlists), and Artist/Channel views.
//! Powered natively by `rustypipe` (`ytnative.rs`) with optional `yt-dlp` fallback.

use crate::app::{App, MainView};
use crate::models::{format_time, format_views};
use crate::textures::TexKind;
use crate::theme::{self, icon, Palette, with_alpha};
use crate::widgets;
use crate::youtube::{OnlineTrack, PlaylistHit};
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};

pub fn show(app: &mut App, ui: &mut egui::Ui, p: &Palette) {
    let ctx = ui.ctx().clone();
    let is_grid = app.settings.yt_view != "list";

    // Header
    let gov = crate::yt_governor::snapshot();
    ui.horizontal(|ui| {
        let (ico, heading, sub) = match &app.view {
            MainView::YouTubeFeed => {
                let s = if gov.cooldown_secs > 0 {
                    format!("Anti-429 pacing ({}s) · {} cache hits", gov.cooldown_secs, gov.cache_hits)
                } else {
                    "Fast native Rust YouTube engine (cached · anti-429)".to_string()
                };
                (icon::GLOBE, "YouTube".to_string(), s)
            }
            MainView::YouTubeSearch => {
                let mut s = format!("{} videos · {} playlists", app.yt_videos.len(), app.yt_playlists.len());
                if !app.yt_loading && !app.yt_search_meta.is_empty() {
                    s.push_str(" · ");
                    s.push_str(&app.yt_search_meta);
                }
                if gov.cooldown_secs > 0 {
                    s.push_str(&format!(" · pacing {}s", gov.cooldown_secs));
                }
                (icon::SEARCH, format!("Results for \"{}\"", app.yt_last_query), s)
            }
            MainView::YouTubeChannel => {
                let name = app.yt_channel.as_ref().map(|c| c.title.clone()).unwrap_or_else(|| "Channel".into());
                (icon::USER, name, format!("{} tracks", app.yt_channel_videos.len()))
            }
            _ => (icon::GLOBE, "YouTube".into(), String::new()),
        };
        if matches!(app.view, MainView::YouTubeChannel) {
            if widgets::icon_btn(ui, icon::CHEVRON_LEFT, 32.0, 14.0, false, true, p)
                .on_hover_text("Back to search")
                .clicked()
            {
                app.view = if app.yt_last_query.is_empty() { MainView::YouTubeFeed } else { MainView::YouTubeSearch };
            }
        }
        let (ir, _) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
        widgets::paint_cover(ui, ir, None, 9.0, ico, p);
        ui.add_space(5.0);
        ui.vertical(|ui| {
            ui.label(RichText::new(widgets::truncate(&heading, 46)).font(theme::bold(19.0)).color(p.tx1));
            ui.label(RichText::new(sub).size(11.5).color(p.tx2));
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            if widgets::icon_btn(ui, icon::ROWS, 30.0, 13.5, !is_grid, true, p)
                .on_hover_text("List view")
                .clicked()
            {
                app.settings.yt_view = "list".into();
                app.save_settings_debounced();
            }
            if widgets::icon_btn(ui, icon::GRID, 30.0, 13.5, is_grid, true, p)
                .on_hover_text("Card grid view")
                .clicked()
            {
                app.settings.yt_view = "grid".into();
                app.save_settings_debounced();
            }
            if matches!(app.view, MainView::YouTubeFeed) {
                if widgets::btn(ui, Some(icon::REFRESH), "Refresh", 30.0, p).clicked() {
                    app.reload_yt_feed(&ctx);
                }
            }
        });
    });
    ui.add_space(10.0);

    if app.yt_loading {
        ui.add_space(40.0);
        ui.vertical_centered(|ui| {
            ui.add(egui::Spinner::new().size(22.0));
            ui.add_space(8.0);
            ui.label(RichText::new("Loading from YouTube…").size(13.0).color(p.tx2));
        });
        return;
    }

    if let Some(err) = app.yt_error.clone() {
        egui::Frame::new()
            .fill(with_alpha(p.bad, 24))
            .stroke(Stroke::new(1.0, with_alpha(p.bad, 130)))
            .corner_radius(CornerRadius::same(9))
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    widgets::paint_icon_box(ui, icon::WARNING, 15.0, 18.0, p.bad);
                    ui.label(RichText::new(err).size(12.5).color(p.tx1));
                });
            });
        ui.add_space(10.0);
    }

    let mut action: Option<YtAction> = None;

    egui::ScrollArea::vertical()
        .id_salt(("mp-yt-scroll", format!("{:?}", app.view)))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            match &app.view {
                MainView::YouTubeFeed => {
                    let sections = app.yt_feed_sections.clone();
                    if sections.is_empty() {
                        ui.add_space(36.0);
                        ui.vertical_centered(|ui| {
                            widgets::paint_icon_box(ui, icon::GLOBE, 32.0, 38.0, p.tx3);
                            ui.add_space(8.0);
                            ui.label(RichText::new("Type in the search bar and press Enter to search YouTube.").size(13.5).color(p.tx2));
                            ui.add_space(8.0);
                            if widgets::btn_primary(ui, Some(icon::REFRESH), "Load feed", 32.0, p).clicked() {
                                action = Some(YtAction::ReloadFeed);
                            }
                        });
                    } else {
                        for (sec_title, list) in sections {
                            if list.is_empty() { continue; }
                            ui.label(RichText::new(sec_title).font(theme::bold(14.5)).color(p.tx1));
                            ui.add_space(6.0);
                            render_tracks(app, ui, &list, is_grid, p, &mut action);
                            ui.add_space(14.0);
                        }
                    }
                }
                MainView::YouTubeSearch => {
                    if let Some(ch) = app.yt_channel_hit.clone() {
                        let avail = ui.available_width();
                        let (rect, resp) = ui.allocate_exact_size(Vec2::new(avail, 56.0), Sense::click());
                        if resp.hovered() { ctx.set_cursor_icon(egui::CursorIcon::PointingHand); }
                        ui.painter().rect_filled(rect, CornerRadius::same(10), if resp.hovered() { p.btn_bg_hover } else { p.card_fill() });
                        ui.painter().rect_stroke(rect, CornerRadius::same(10), Stroke::new(1.0, p.border), StrokeKind::Inside);
                        let ar = Rect::from_min_size(Pos2::new(rect.left() + 10.0, rect.center().y - 20.0), Vec2::splat(40.0));
                        let tex = if !ch.thumbnail.is_empty() { app.textures.get(&ctx, TexKind::RowThumb, &ch.thumbnail) } else { None };
                        widgets::paint_cover(ui, ar, tex, 20.0, icon::USER, p);
                        let ch_tx_x = ar.right() + 12.0;
                        let ch_tx_w = (rect.right() - ch_tx_x - 30.0).max(60.0);
                        widgets::paint_text_elided(ui, Pos2::new(ch_tx_x, rect.center().y - 7.5), Align2::LEFT_CENTER, &ch.title, theme::bold(14.0), p.tx1, ch_tx_w);
                        widgets::paint_text_elided(ui, Pos2::new(ch_tx_x, rect.center().y + 8.5), Align2::LEFT_CENTER, "Artist / Channel — click to browse", FontId::proportional(11.5), p.accent2, ch_tx_w);
                        widgets::paint_icon_centered(ui.painter(), Pos2::new(rect.right() - 16.0, rect.center().y), icon::CHEVRON_RIGHT, 14.0, p.tx3);
                        if resp.clicked() {
                            action = Some(YtAction::OpenChannel(ch));
                        }
                        ui.add_space(12.0);
                    }

                    let vids = app.yt_videos.clone();
                    if !vids.is_empty() {
                        ui.label(RichText::new("Videos & tracks").font(theme::bold(14.0)).color(p.tx1));
                        ui.add_space(6.0);
                        render_tracks(app, ui, &vids, is_grid, p, &mut action);
                        ui.add_space(14.0);
                    }

                    let pls = app.yt_playlists.clone();
                    if !pls.is_empty() {
                        ui.label(RichText::new("Playlists").font(theme::bold(14.0)).color(p.tx1));
                        ui.add_space(6.0);
                        render_playlists(app, ui, &pls, p, &mut action);
                    }

                    if vids.is_empty() && pls.is_empty() {
                        ui.add_space(36.0);
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new("No results found.").size(13.5).color(p.tx2));
                        });
                    }
                }
                MainView::YouTubeChannel => {
                    let vids = app.yt_channel_videos.clone();
                    render_tracks(app, ui, &vids, is_grid, p, &mut action);
                }
                _ => {}
            }
            ui.add_space(12.0);
        });

    if let Some(a) = action {
        match a {
            YtAction::ReloadFeed => app.reload_yt_feed(&ctx),
            YtAction::PlayOnline(t) => app.play_online_track(&ctx, t),
            YtAction::Download(t) => app.queue_download(&ctx, t.id, t.title, t.artist, None),
            YtAction::AddLib(t) => app.add_online_to_library(&t, true),
            YtAction::AddPl(t) => app.open_add_to_playlist_modal(t),
            YtAction::OpenPlaylist(pl) => app.open_yt_playlist_detail(&ctx, pl),
            YtAction::OpenChannel(ch) => app.open_yt_channel(&ctx, ch),
        }
    }
}

fn render_tracks(
    app: &mut App,
    ui: &mut egui::Ui,
    tracks: &[OnlineTrack],
    is_grid: bool,
    p: &Palette,
    action: &mut Option<YtAction>,
) {
    let ctx = ui.ctx().clone();
    let avail = ui.available_width();
    if is_grid {
        let gap = 10.0;
        let cols = ((avail + gap) / 220.0).floor().max(1.0) as usize;
        let card_w = (avail - gap * (cols - 1) as f32) / cols as f32;
        let img_h = (card_w * 9.0 / 16.0).round();
        let card_h = img_h + 76.0;

        for row in tracks.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for t in row {
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::click());
                    if resp.hovered() { ctx.set_cursor_icon(egui::CursorIcon::PointingHand); }
                    let cr = CornerRadius::same(10);
                    let fill = if resp.hovered() { p.btn_bg_hover } else { p.card_fill() };
                    let bd = if resp.hovered() { p.btn_bd_hover } else { p.border };
                    ui.painter().rect_filled(rect, cr, fill);
                    ui.painter().rect_stroke(rect, cr, Stroke::new(1.0, bd), StrokeKind::Inside);

                    let img_rect = Rect::from_min_size(rect.min, Vec2::new(card_w, img_h));
                    let thumb = if t.thumbnail.is_empty() {
                        format!("https://i.ytimg.com/vi/{}/mqdefault.jpg", t.id)
                    } else {
                        t.thumbnail.clone()
                    };
                    let tex = if app.settings.show_art {
                        app.textures.get(&ctx, TexKind::CardThumb, &thumb)
                    } else {
                        None
                    };
                    widgets::paint_cover(ui, img_rect.shrink(1.0), tex, 9.0, icon::GLOBE, p);

                    if t.duration_secs > 0 {
                        let dtxt = format_time(t.duration_secs as f64);
                        let dfont = FontId::monospace(10.0);
                        let dg = ui.painter().layout_no_wrap(dtxt.clone(), dfont.clone(), Color32::WHITE);
                        let pw = (dg.size().x + 10.0).max(34.0);
                        let pill = Rect::from_min_size(Pos2::new(img_rect.right() - pw - 6.0, img_rect.bottom() - 22.0), Vec2::new(pw, 17.0));
                        ui.painter().rect_filled(pill, CornerRadius::same(4), Color32::from_black_alpha(195));
                        widgets::paint_text_crisp(ui.painter(), pill.center(), Align2::CENTER_CENTER, &dtxt, dfont, Color32::WHITE);
                    }

                    let tx_w = (card_w - 18.0).max(40.0);
                    widgets::paint_text_elided(
                        ui,
                        Pos2::new(rect.left() + 9.0, img_rect.bottom() + 16.0),
                        Align2::LEFT_CENTER,
                        &t.title,
                        theme::bold(12.2),
                        p.tx1,
                        tx_w,
                    );
                    let meta = match t.views {
                        Some(v) if v > 0 => format!("{} · {}", t.artist, format_views(v)),
                        _ => t.artist.clone(),
                    };
                    widgets::paint_text_elided(
                        ui,
                        Pos2::new(rect.left() + 9.0, img_rect.bottom() + 34.0),
                        Align2::LEFT_CENTER,
                        &meta,
                        FontId::proportional(11.0),
                        p.tx2,
                        tx_w,
                    );

                    // Action strip inside card footer
                    let foot = Rect::from_min_max(
                        Pos2::new(rect.left() + 8.0, rect.bottom() - 28.0),
                        Pos2::new(rect.right() - 8.0, rect.bottom() - 6.0),
                    );
                    let mut fui = ui.new_child(egui::UiBuilder::new().max_rect(foot).layout(egui::Layout::left_to_right(egui::Align::Center)));
                    fui.spacing_mut().item_spacing.x = 5.0;
                    let mut sub_clicked = false;
                    if widgets::btn(&mut fui, Some(icon::DOWNLOAD), "Save", 22.0, p).on_hover_text("Download locally").clicked() {
                        *action = Some(YtAction::Download(t.clone()));
                        sub_clicked = true;
                    }
                    if widgets::btn(&mut fui, Some(icon::PLUS), "Playlist", 22.0, p).on_hover_text("Add to playlist").clicked() {
                        *action = Some(YtAction::AddPl(t.clone()));
                        sub_clicked = true;
                    }
                    if resp.clicked() && !sub_clicked {
                        *action = Some(YtAction::PlayOnline(t.clone()));
                    }
                    resp.context_menu(|ui| {
                        widgets::style_context_menu(ui, 196.0);
                        if widgets::menu_item(ui, icon::PLAY, "Stream now", p.tx1, p).clicked() { *action = Some(YtAction::PlayOnline(t.clone())); ui.close(); }
                        if widgets::menu_item(ui, icon::PLUS, "Add to library", p.tx1, p).clicked() { *action = Some(YtAction::AddLib(t.clone())); ui.close(); }
                        if widgets::menu_item(ui, icon::PLAYLIST, "Add to playlist…", p.tx1, p).clicked() { *action = Some(YtAction::AddPl(t.clone())); ui.close(); }
                        if widgets::menu_item(ui, icon::DOWNLOAD, "Download locally", p.tx1, p).clicked() { *action = Some(YtAction::Download(t.clone())); ui.close(); }
                    });
                }
            });
            ui.add_space(gap);
        }
    } else {
        for t in tracks {
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(avail, 54.0), Sense::click());
            if resp.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                ui.painter().rect_filled(rect, CornerRadius::same(8), with_alpha(p.bg3, 185));
            }
            let thumb = if t.thumbnail.is_empty() { format!("https://i.ytimg.com/vi/{}/mqdefault.jpg", t.id) } else { t.thumbnail.clone() };
            let tex = if app.settings.show_art { app.textures.get(&ctx, TexKind::CardThumb, &thumb) } else { None };
            let ar = Rect::from_min_size(Pos2::new(rect.left() + 6.0, rect.center().y - 19.0), Vec2::new(66.0, 38.0));
            widgets::paint_cover(ui, ar, tex, 5.0, icon::GLOBE, p);

            let tx_x = ar.right() + 12.0;
            let tx_w = (rect.right() - tx_x - 84.0).max(60.0);
            widgets::paint_text_elided(ui, Pos2::new(tx_x, rect.center().y - 8.0), Align2::LEFT_CENTER, &t.title, FontId::proportional(13.0), p.tx1, tx_w);
            let sub = format!("{} · {}", t.artist, if t.duration_secs > 0 { format_time(t.duration_secs as f64) } else { "live".into() });
            widgets::paint_text_elided(ui, Pos2::new(tx_x, rect.center().y + 8.5), Align2::LEFT_CENTER, &sub, FontId::proportional(11.5), p.tx2, tx_w);

            let act_r = Rect::from_min_max(Pos2::new(rect.right() - 120.0, rect.top()), Pos2::new(rect.right() - 6.0, rect.bottom()));
            let mut aui = ui.new_child(egui::UiBuilder::new().max_rect(act_r).layout(egui::Layout::right_to_left(egui::Align::Center)));
            let mut sub_clicked = false;
            if widgets::icon_btn(&mut aui, icon::DOWNLOAD, 28.0, 13.0, false, true, p).on_hover_text("Download").clicked() {
                *action = Some(YtAction::Download(t.clone()));
                sub_clicked = true;
            }
            if widgets::icon_btn(&mut aui, icon::PLUS, 28.0, 13.0, false, true, p).on_hover_text("Add to playlist").clicked() {
                *action = Some(YtAction::AddPl(t.clone()));
                sub_clicked = true;
            }
            if resp.clicked() && !sub_clicked {
                *action = Some(YtAction::PlayOnline(t.clone()));
            }
            resp.context_menu(|ui| {
                widgets::style_context_menu(ui, 196.0);
                if widgets::menu_item(ui, icon::PLAY, "Stream now", p.tx1, p).clicked() { *action = Some(YtAction::PlayOnline(t.clone())); ui.close(); }
                if widgets::menu_item(ui, icon::PLUS, "Add to library", p.tx1, p).clicked() { *action = Some(YtAction::AddLib(t.clone())); ui.close(); }
                if widgets::menu_item(ui, icon::PLAYLIST, "Add to playlist…", p.tx1, p).clicked() { *action = Some(YtAction::AddPl(t.clone())); ui.close(); }
                if widgets::menu_item(ui, icon::DOWNLOAD, "Download locally", p.tx1, p).clicked() { *action = Some(YtAction::Download(t.clone())); ui.close(); }
            });
        }
    }
}

fn render_playlists(
    app: &mut App,
    ui: &mut egui::Ui,
    pls: &[PlaylistHit],
    p: &Palette,
    action: &mut Option<YtAction>,
) {
    let ctx = ui.ctx().clone();
    let avail = ui.available_width();
    let gap = 10.0;
    let cols = ((avail + gap) / 230.0).floor().max(1.0) as usize;
    let cw = (avail - gap * (cols - 1) as f32) / cols as f32;
    for row in pls.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for pl in row {
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(cw, 66.0), Sense::click());
                if resp.hovered() { ctx.set_cursor_icon(egui::CursorIcon::PointingHand); }
                ui.painter().rect_filled(rect, CornerRadius::same(9), if resp.hovered() { p.btn_bg_hover } else { p.card_fill() });
                ui.painter().rect_stroke(rect, CornerRadius::same(9), Stroke::new(1.0, if resp.hovered() { p.btn_bd_hover } else { p.border }), StrokeKind::Inside);
                let ar = Rect::from_min_size(Pos2::new(rect.left() + 8.0, rect.center().y - 24.0), Vec2::splat(48.0));
                let tex = if !pl.thumbnail.is_empty() && app.settings.show_art {
                    app.textures.get(&ctx, TexKind::RowThumb, &pl.thumbnail)
                } else {
                    None
                };
                widgets::paint_cover(ui, ar, tex, 6.0, icon::PLAYLIST, p);
                let tx_x = ar.right() + 10.0;
                let tx_w = (rect.right() - tx_x - 10.0).max(40.0);
                widgets::paint_text_elided(ui, Pos2::new(tx_x, rect.center().y - 8.5), Align2::LEFT_CENTER, &pl.title, theme::bold(12.5), p.tx1, tx_w);
                let sub = if pl.count > 0 { format!("{} · {} tracks", pl.author, pl.count) } else { pl.author.clone() };
                widgets::paint_text_elided(ui, Pos2::new(tx_x, rect.center().y + 8.5), Align2::LEFT_CENTER, &sub, FontId::proportional(11.0), p.tx2, tx_w);
                if resp.clicked() {
                    *action = Some(YtAction::OpenPlaylist(pl.clone()));
                }
            }
        });
        ui.add_space(gap);
    }
}

enum YtAction {
    ReloadFeed,
    PlayOnline(OnlineTrack),
    Download(OnlineTrack),
    AddLib(OnlineTrack),
    AddPl(OnlineTrack),
    OpenPlaylist(PlaylistHit),
    OpenChannel(crate::youtube::Channel),
}
