//! Library, Source folder, Playlist, and Recent History tracklist views.
//! Uses strictly virtualized `ScrollArea::show_rows` so 2,000–50,000 tracks render
//! only the ~18 visible rows with zero idle GPU cost.

use crate::app::{App, MainView};
use crate::models::{folder_display_name, format_time, format_total_duration};
use crate::textures::TexKind;
use crate::theme::{self, icon, Palette, with_alpha};
use crate::widgets;
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};

const SORT_OPTIONS: &[(&str, &str)] = &[
    ("default", "Sort: default"),
    ("title", "Sort: title A→Z"),
    ("title-desc", "Sort: title Z→A"),
    ("artist", "Sort: artist"),
    ("album", "Sort: album"),
    ("dur", "Sort: shortest first"),
    ("dur-desc", "Sort: longest first"),
];

pub fn show_search_bar(app: &mut App, ui: &mut egui::Ui, p: &Palette) {
    let ctx = ui.ctx().clone();
    ui.horizontal(|ui| {
        let count_text = match &app.view {
            MainView::History => format!("{} recent", app.history.len()),
            MainView::Stats => format!("{} plays", app.stats_cache.total_plays),
            MainView::YouTubeSearch => format!(
                "{} videos · {} playlists",
                app.yt_videos.len(),
                app.yt_playlists.len()
            ),
            MainView::YouTubeFeed => "YouTube Home".to_string(),
            MainView::YouTubeChannel => app
                .yt_channel
                .as_ref()
                .map(|c| c.title.clone())
                .unwrap_or_else(|| "Channel".into()),
            _ => {
                let n = app.visible_tracks.len();
                let secs: u64 = app
                    .visible_tracks
                    .iter()
                    .filter_map(|&i| app.tracks.get(i))
                    .map(|t| t.duration_secs)
                    .sum();
                format!("{n} tracks · {}", format_total_duration(secs))
            }
        };
        let count_g = ui.painter().layout_no_wrap(count_text.clone(), FontId::proportional(11.5), p.tx3);
        let right_reserve = count_g.size().x + 14.0;
        let input_w = (ui.available_width() - right_reserve).max(160.0);

        let (resp, cleared) = widgets::text_input(
            ui,
            "main-search",
            &mut app.search_query,
            "Search library — Enter to search YouTube (videos + playlists)",
            input_w,
            34.0,
            Some(icon::SEARCH),
            false,
            p,
        );
        if app.focus_search {
            resp.request_focus();
            app.focus_search = false;
        }
        if resp.changed() || cleared {
            app.rebuild_visible_tracks();
        }
        if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            let q = app.search_query.trim().to_string();
            if !q.is_empty() {
                app.search_youtube(&ctx, q);
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(count_text).size(11.5).color(p.tx3));
        });
    });
}

pub fn show_library(app: &mut App, ui: &mut egui::Ui, p: &Palette) {
    let ctx = ui.ctx().clone();
    let is_playlist_id = match &app.view {
        MainView::Playlist(id) => Some(id.clone()),
        _ => None,
    };

    // View header banner (title, cover, metadata, Play / Shuffle / Playlist actions)
    show_view_header(app, ui, p, is_playlist_id.as_deref());
    ui.add_space(6.0);

    // Optional "For you" recommendation rail on Library home (when search is empty)
    if matches!(app.view, MainView::Library)
        && app.settings.reco_enabled
        && app.search_query.trim().is_empty()
        && !app.reco_tracks.is_empty()
    {
        show_reco_strip(app, ui, p);
        ui.add_space(6.0);
    }

    // List tools: Sort selector + show blocked info
    if app.settings.ui_sort_sel {
        ui.horizontal(|ui| {
            ui.label(widgets::icon(icon::FILTER, 13.0).color(p.tx3));
            let cur_lbl = SORT_OPTIONS
                .iter()
                .find(|(k, _)| *k == app.settings.sort_mode)
                .map(|(_, l)| *l)
                .unwrap_or("Sort: default");
            let mut changed = false;
            egui::ComboBox::from_id_salt("mp-sort-sel")
                .selected_text(RichText::new(cur_lbl).size(12.5).color(p.tx1))
                .width(178.0)
                .height(260.0)
                .show_ui(ui, |ui| {
                    for &(key, label) in SORT_OPTIONS {
                        if ui.selectable_label(app.settings.sort_mode == key, label).clicked() {
                            app.settings.sort_mode = key.into();
                            changed = true;
                        }
                    }
                });
            if changed {
                app.rebuild_visible_tracks();
                app.save_settings_debounced();
            }

            if !app.search_query.trim().is_empty() {
                if widgets::btn(ui, Some(icon::GLOBE), "Search on YouTube", 28.0, p).clicked() {
                    let q = app.search_query.trim().to_string();
                    app.search_youtube(&ctx, q);
                }
            }

            if let Some(pid) = &is_playlist_id {
                let online_missing = app.playlist_online_count(pid);
                if online_missing > 0 {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if widgets::btn(ui, Some(icon::DOWNLOAD), &format!("Download {online_missing} online"), 28.0, p).clicked() {
                            app.download_playlist_missing(&ctx, pid);
                        }
                    });
                }
            }
        });
        ui.add_space(4.0);
    }

    // Empty state
    if app.visible_tracks.is_empty() {
        ui.add_space(42.0);
        ui.vertical_centered(|ui| {
            ui.label(widgets::icon(icon::MUSIC, 34.0).color(p.tx3));
            ui.add_space(8.0);
            let msg = if !app.search_query.trim().is_empty() {
                format!("No local matches for \"{}\". Press Enter to search YouTube.", app.search_query.trim())
            } else if is_playlist_id.is_some() {
                "This playlist is empty. Add tracks from Library or Import a link.".to_string()
            } else {
                "Add a folder from Sources to start listening.".to_string()
            };
            ui.label(RichText::new(msg).size(13.5).color(p.tx2));
            ui.add_space(10.0);
            if app.tracks.is_empty() {
                if widgets::btn_primary(ui, Some(icon::FOLDER), "Add music folder…", 34.0, p).clicked() {
                    app.pick_and_add_source_folder(&ctx);
                }
            } else if !app.search_query.trim().is_empty() {
                if widgets::btn_primary(ui, Some(icon::GLOBE), "Search YouTube", 32.0, p).clicked() {
                    let q = app.search_query.trim().to_string();
                    app.search_youtube(&ctx, q);
                }
            }
        });
        return;
    }

    // Column header bar
    let avail_w = ui.available_width();
    let show_album = app.settings.col_album && avail_w >= 580.0;
    let show_dur = app.settings.col_dur && avail_w >= 380.0;
    let show_art = app.settings.show_art;
    let row_h = if app.settings.compact_rows || app.settings.ui_layout == "compact" { 38.0 } else { 50.0 };

    let (hdr_rect, _) = ui.allocate_exact_size(Vec2::new(avail_w, 24.0), Sense::hover());
    ui.painter().line_segment(
        [Pos2::new(hdr_rect.left(), hdr_rect.bottom()), Pos2::new(hdr_rect.right(), hdr_rect.bottom())],
        Stroke::new(1.0, p.border),
    );
    let cols = compute_columns(hdr_rect, show_art, show_album, show_dur);
    ui.painter().text(Pos2::new(cols.idx_x, hdr_rect.center().y), Align2::CENTER_CENTER, "#", FontId::proportional(11.0), p.tx3);
    ui.painter().text(Pos2::new(cols.title_x, hdr_rect.center().y), Align2::LEFT_CENTER, "Title", FontId::proportional(11.0), p.tx3);
    if show_album {
        ui.painter().text(Pos2::new(cols.album_x, hdr_rect.center().y), Align2::LEFT_CENTER, "Album", FontId::proportional(11.0), p.tx3);
    }
    if show_dur {
        ui.painter().text(Pos2::new(cols.dur_x, hdr_rect.center().y), Align2::RIGHT_CENTER, icon::HISTORY, theme::icon_font(12.0), p.tx3);
    }

    // Virtualized track rows via `show_rows` (only paints visible rows!)
    let total_rows = app.visible_tracks.len();
    let cur_path = app.current_track().map(|t| t.path.clone());
    let double_click_mode = app.settings.track_click == "double";
    let mut act: Option<RowAction> = None;
    let playlists_snap: Vec<(String, String)> = app.playlists.iter().map(|pl| (pl.id.clone(), pl.name.clone())).collect();

    egui::ScrollArea::vertical()
        .id_salt(("mp-tracklist", format!("{:?}", app.view)))
        .auto_shrink([false, false])
        .show_rows(ui, row_h, total_rows, |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for vis_i in range {
                let Some(&track_idx) = app.visible_tracks.get(vis_i) else { continue };
                let Some(track) = app.tracks.get(track_idx) else { continue };
                let t_path = track.path.clone();
                let t_title = track.display_title().to_string();
                let t_artist = track.display_artist().to_string();
                let t_album = track.display_album().to_string();
                let t_dur = track.duration_secs;
                let t_online = track.is_online();
                let t_yt_id = track.yt_id();
                let t_bkey = track.block_key();
                let is_blocked = app.blocked.contains(&t_bkey);
                let is_playing_row = cur_path.as_deref() == Some(t_path.as_str());
                let cover_src = if show_art { app.cover_source_for_track(track) } else { None };
                let tex = cover_src
                    .as_deref()
                    .and_then(|s| app.textures.get(&ctx, TexKind::RowThumb, s));

                let w = ui.available_width();
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, row_h), Sense::click());
                let c = compute_columns(rect, show_art, show_album, show_dur);

                let hovered = resp.hovered();
                let cr = CornerRadius::same(7);
                if is_playing_row {
                    ui.painter().rect_filled(rect.shrink2(Vec2::new(0.0, 1.0)), cr, with_alpha(p.accent, 34));
                    ui.painter().rect_stroke(rect.shrink2(Vec2::new(0.0, 1.0)), cr, Stroke::new(1.0, with_alpha(p.accent2, 110)), StrokeKind::Inside);
                } else if hovered {
                    ui.painter().rect_filled(rect.shrink2(Vec2::new(0.0, 1.0)), cr, with_alpha(p.bg3, 185));
                }
                if hovered {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }

                // Index or Play/Pause icon on hover/active
                if is_playing_row {
                    let glyph = if app.playing {
                        if hovered { icon::PAUSE } else { icon::VOLUME }
                    } else {
                        icon::PLAY
                    };
                    ui.painter().text(Pos2::new(c.idx_x, rect.center().y), Align2::CENTER_CENTER, glyph, theme::icon_font(12.5), p.accent2);
                } else if hovered {
                    ui.painter().text(Pos2::new(c.idx_x, rect.center().y), Align2::CENTER_CENTER, icon::PLAY, theme::icon_font(12.0), p.tx1);
                } else {
                    ui.painter().text(Pos2::new(c.idx_x, rect.center().y), Align2::CENTER_CENTER, format!("{}", vis_i + 1), FontId::monospace(11.0), p.tx3);
                }

                // Cover thumbnail
                if show_art {
                    let asz = (row_h - 12.0).clamp(26.0, 38.0);
                    let arect = Rect::from_min_size(Pos2::new(c.art_x, rect.center().y - asz * 0.5), Vec2::splat(asz));
                    widgets::paint_cover(ui, arect, tex, 5.0, if t_online { icon::GLOBE } else { icon::MUSIC_NOTE }, p);
                }

                // Title + Artist
                let title_col = if is_blocked {
                    p.tx3
                } else if is_playing_row {
                    p.accent2
                } else {
                    p.tx1
                };
                let compact_row = row_h <= 40.0;
                if compact_row {
                    let combined = format!("{t_title}  ·  {t_artist}");
                    widgets::paint_text_elided(
                        ui,
                        Pos2::new(c.title_x, rect.center().y),
                        Align2::LEFT_CENTER,
                        &combined,
                        if is_playing_row { theme::bold(12.5) } else { FontId::proportional(12.5) },
                        title_col,
                        c.title_w,
                    );
                } else {
                    widgets::paint_text_elided(
                        ui,
                        Pos2::new(c.title_x, rect.center().y - 8.0),
                        Align2::LEFT_CENTER,
                        &t_title,
                        if is_playing_row { theme::bold(13.0) } else { FontId::proportional(13.0) },
                        title_col,
                        c.title_w,
                    );
                    let sub = if is_blocked {
                        format!("{t_artist} · Blocked")
                    } else if t_online {
                        format!("{t_artist} · YouTube")
                    } else {
                        t_artist.clone()
                    };
                    widgets::paint_text_elided(
                        ui,
                        Pos2::new(c.title_x, rect.center().y + 8.5),
                        Align2::LEFT_CENTER,
                        &sub,
                        FontId::proportional(11.5),
                        if is_blocked { p.warn } else { p.tx2 },
                        c.title_w,
                    );
                }

                // Album column
                if show_album {
                    widgets::paint_text_elided(
                        ui,
                        Pos2::new(c.album_x, rect.center().y),
                        Align2::LEFT_CENTER,
                        &t_album,
                        FontId::proportional(12.0),
                        p.tx3,
                        c.album_w - 8.0,
                    );
                }

                // Duration
                if show_dur {
                    ui.painter().text(
                        Pos2::new(c.dur_x, rect.center().y),
                        Align2::RIGHT_CENTER,
                        if t_dur > 0 { format_time(t_dur as f64) } else { "—".into() },
                        FontId::monospace(11.5),
                        p.tx3,
                    );
                }

                // Row overflow indicator on hover
                let dots_rect = Rect::from_center_size(Pos2::new(rect.right() - 16.0, rect.center().y), Vec2::splat(24.0));
                if hovered || is_playing_row {
                    ui.painter().text(
                        dots_rect.center(),
                        Align2::CENTER_CENTER,
                        icon::DOTS,
                        theme::icon_font(12.5),
                        if hovered { p.tx2 } else { p.tx3 },
                    );
                }

                // Click play
                let play_trigger = if double_click_mode { resp.double_clicked() } else { resp.clicked() };
                if play_trigger {
                    if is_playing_row {
                        act = Some(RowAction::TogglePlay);
                    } else {
                        act = Some(RowAction::PlayVisible(vis_i));
                    }
                }

                // Context menu (right-click)
                let pl_id_opt = is_playlist_id.clone();
                resp.context_menu(|ui| {
                    ui.set_min_width(195.0);
                    if ui.button(format!("{}  Play now", icon::PLAY)).clicked() {
                        act = Some(RowAction::PlayVisible(vis_i));
                        ui.close();
                    }
                    if ui.button(format!("{}  Play next", icon::QUEUE)).clicked() {
                        act = Some(RowAction::PlayNext(t_path.clone()));
                        ui.close();
                    }
                    ui.menu_button(format!("{}  Add to playlist", icon::PLAYLIST), |ui| {
                        ui.set_min_width(160.0);
                        for (pid, pname) in &playlists_snap {
                            if ui.button(pname).clicked() {
                                act = Some(RowAction::AddToPlaylist(pid.clone(), t_path.clone()));
                                ui.close();
                            }
                        }
                        if playlists_snap.is_empty() {
                            ui.label(RichText::new("No playlists yet").size(11.5).color(p.tx3));
                        }
                    });
                    if let Some(pid) = &pl_id_opt {
                        if app.settings.sort_mode == "default" && app.search_query.trim().is_empty() {
                            ui.separator();
                            if vis_i > 0 && ui.button(format!("{}  Move up", icon::CHEVRON_UP)).clicked() {
                                act = Some(RowAction::MoveInPlaylist(pid.clone(), vis_i, vis_i - 1));
                                ui.close();
                            }
                            if vis_i + 1 < total_rows && ui.button(format!("{}  Move down", icon::CHEVRON_DOWN)).clicked() {
                                act = Some(RowAction::MoveInPlaylist(pid.clone(), vis_i, vis_i + 1));
                                ui.close();
                            }
                        }
                    }
                    ui.separator();
                    if t_online {
                        if let Some(ytid) = &t_yt_id {
                            if ui.button(format!("{}  Download locally", icon::DOWNLOAD)).clicked() {
                                act = Some(RowAction::DownloadOnline(ytid.clone(), t_title.clone(), t_artist.clone(), pl_id_opt.clone()));
                                ui.close();
                            }
                        }
                    } else if ui.button(format!("{}  Show in Explorer", icon::FOLDER)).clicked() {
                        act = Some(RowAction::Reveal(t_path.clone()));
                        ui.close();
                    }
                    if ui.button(format!("{}  Find alternative source", icon::SWAP_SOURCE)).clicked() {
                        act = Some(RowAction::FindAlt(t_path.clone()));
                        ui.close();
                    }
                    if ui.button(format!("{}  Lyrics", icon::LYRICS)).clicked() {
                        act = Some(RowAction::ShowLyrics(vis_i));
                        ui.close();
                    }
                    ui.separator();
                    let blk_lbl = if is_blocked { "Unblock track" } else { "Block / hide track" };
                    if ui.button(format!("{}  {blk_lbl}", icon::BAN)).clicked() {
                        act = Some(RowAction::ToggleBlock(t_bkey.clone()));
                        ui.close();
                    }
                    if let Some(pid) = &pl_id_opt {
                        if ui.button(RichText::new(format!("{}  Remove from playlist", icon::MINUS)).color(p.warn)).clicked() {
                            act = Some(RowAction::RemoveFromPlaylist(pid.clone(), t_path.clone()));
                            ui.close();
                        }
                    }
                    if !t_online {
                        if ui.button(RichText::new(format!("{}  Delete file from disk", icon::TRASH)).color(p.bad)).clicked() {
                            act = Some(RowAction::DeleteFile(t_path.clone(), t_title.clone()));
                            ui.close();
                        }
                    }
                });
            }
        });

    if let Some(action) = act {
        match action {
            RowAction::TogglePlay => app.toggle_play_pause(&ctx),
            RowAction::PlayVisible(vi) => app.play_visible_at(&ctx, vi),
            RowAction::PlayNext(path) => app.enqueue_play_next(path),
            RowAction::AddToPlaylist(pid, path) => app.add_track_to_playlist(&pid, &path),
            RowAction::RemoveFromPlaylist(pid, path) => app.remove_track_from_playlist(&pid, &path),
            RowAction::MoveInPlaylist(pid, from, to) => app.reorder_playlist(&pid, from, to),
            RowAction::DownloadOnline(id, title, artist, pid) => app.queue_download(&ctx, id, title, artist, pid),
            RowAction::Reveal(path) => {
                crate::runtime::fire(async move {
                    let _ = crate::library::open_path(path).await;
                });
            }
            RowAction::FindAlt(path) => app.open_alternative_picker(&ctx, &path),
            RowAction::ShowLyrics(vi) => {
                app.play_visible_at(&ctx, vi);
                app.settings.ui_np_open = true;
                app.lyrics_open = true;
                app.fetch_current_lyrics(&ctx, false);
            }
            RowAction::ToggleBlock(key) => app.toggle_block_key(key),
            RowAction::DeleteFile(path, title) => app.ask_delete_file(path, title),
        }
    }
}

pub fn show_history(app: &mut App, ui: &mut egui::Ui, p: &Palette) {
    let ctx = ui.ctx().clone();
    ui.horizontal(|ui| {
        let (ico_r, _) = ui.allocate_exact_size(Vec2::splat(42.0), Sense::hover());
        widgets::paint_cover(ui, ico_r, None, 10.0, icon::HISTORY, p);
        ui.add_space(6.0);
        ui.vertical(|ui| {
            ui.label(RichText::new("Recently played").font(theme::bold(20.0)).color(p.tx1));
            ui.label(RichText::new(format!("{} entries (limit {})", app.history.len(), app.settings.history_limit)).size(12.0).color(p.tx2));
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if !app.history.is_empty() {
                if widgets::btn(ui, Some(icon::TRASH), "Clear history", 30.0, p).clicked() {
                    app.ask_clear_history();
                }
            }
        });
    });
    ui.add_space(10.0);

    if app.history.is_empty() {
        ui.add_space(40.0);
        ui.vertical_centered(|ui| {
            ui.label(widgets::icon(icon::HISTORY, 32.0).color(p.tx3));
            ui.add_space(6.0);
            ui.label(RichText::new("No listening history yet.").size(13.5).color(p.tx2));
        });
        return;
    }

    let q = app.search_query.trim().to_lowercase();
    let matching: Vec<usize> = app
        .history
        .iter()
        .enumerate()
        .filter(|(_, h)| {
            q.is_empty()
                || h.title.to_lowercase().contains(&q)
                || h.artist.to_lowercase().contains(&q)
                || h.album.to_lowercase().contains(&q)
        })
        .map(|(i, _)| i)
        .collect();

    let mut play_path: Option<String> = None;
    let row_h = 50.0;
    egui::ScrollArea::vertical()
        .id_salt("mp-history-scroll")
        .auto_shrink([false, false])
        .show_rows(ui, row_h, matching.len(), |ui, range| {
            for pos in range {
                let hi = matching[pos];
                let entry = &app.history[hi];
                let path = entry.path.clone();
                let title = if entry.title.is_empty() { path.clone() } else { entry.title.clone() };
                let artist = if entry.artist.is_empty() { "Unknown artist".into() } else { entry.artist.clone() };
                let dur = entry.duration_secs;
                let src = if path.starts_with("yt:") {
                    entry.thumbnail.clone()
                } else {
                    Some(path.clone())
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
                    ui.painter().rect_filled(rect.shrink2(Vec2::new(0.0, 1.0)), CornerRadius::same(7), with_alpha(p.bg3, 185));
                }
                let arect = Rect::from_min_size(Pos2::new(rect.left() + 8.0, rect.center().y - 18.0), Vec2::splat(36.0));
                widgets::paint_cover(ui, arect, tex, 5.0, icon::MUSIC_NOTE, p);
                let tx_x = arect.right() + 10.0;
                let max_w = (rect.right() - tx_x - 66.0).max(40.0);
                widgets::paint_text_elided(ui, Pos2::new(tx_x, rect.center().y - 8.0), Align2::LEFT_CENTER, &title, FontId::proportional(13.0), p.tx1, max_w);
                widgets::paint_text_elided(ui, Pos2::new(tx_x, rect.center().y + 8.5), Align2::LEFT_CENTER, &artist, FontId::proportional(11.5), p.tx2, max_w);
                ui.painter().text(Pos2::new(rect.right() - 12.0, rect.center().y), Align2::RIGHT_CENTER, if dur > 0 { format_time(dur as f64) } else { "—".into() }, FontId::monospace(11.5), p.tx3);
                if resp.clicked() {
                    play_path = Some(path);
                }
            }
        });

    if let Some(p_str) = play_path {
        app.play_by_path(&ctx, &p_str);
    }
}

fn show_view_header(app: &mut App, ui: &mut egui::Ui, p: &Palette, pl_id: Option<&str>) {
    let ctx = ui.ctx().clone();
    let (title, subtitle, fallback_ico, cover_src, is_followed, pl_banner) = match &app.view {
        MainView::Library => (
            "Library".to_string(),
            format!("{} folders · {} tracks", app.folders.len(), app.tracks.len()),
            icon::DISC,
            None,
            false,
            None,
        ),
        MainView::Source(folder) => {
            if folder == "yt:" {
                (
                    "Online streams".to_string(),
                    "YouTube tracks saved in library".to_string(),
                    icon::GLOBE,
                    None,
                    false,
                    None,
                )
            } else {
                (
                    folder_display_name(folder),
                    folder.clone(),
                    icon::FOLDER,
                    None,
                    false,
                    None,
                )
            }
        }
        MainView::Playlist(id) => {
            if let Some(pi) = app.playlists.iter().position(|pl| pl.id == *id) {
                let pl = &app.playlists[pi];
                let fol = app.follows.iter().any(|f| f.playlist_id == *id && f.enabled);
                let sub = if fol {
                    format!("{} tracks · Followed playlist", pl.paths.len())
                } else {
                    format!("{} tracks", pl.paths.len())
                };
                (pl.name.clone(), sub, icon::PLAYLIST, app.playlist_cover_source(pi), fol, pl.banner_image.clone())
            } else {
                ("Playlist".into(), String::new(), icon::PLAYLIST, None, false, None)
            }
        }
        _ => return,
    };

    let banner_tex = pl_banner
        .as_deref()
        .and_then(|b| app.textures.get(&ctx, TexKind::CardThumb, b));
    let h = if banner_tex.is_some() { 92.0 } else { 54.0 };
    let w = ui.available_width();
    let (hrect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());

    if let Some(btex) = banner_tex {
        let cr = CornerRadius::same(10);
        ui.painter().image(btex, hrect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::from_white_alpha(150));
        ui.painter().rect_filled(hrect, cr, with_alpha(p.bg1, 155));
        ui.painter().rect_stroke(hrect, cr, Stroke::new(1.0, p.border), StrokeKind::Inside);
    }

    let inner = if banner_tex.is_some() { hrect.shrink2(Vec2::new(12.0, 10.0)) } else { hrect };
    let mut hui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let art_sz = if banner_tex.is_some() { 64.0 } else { 44.0 };
    let (arect, _) = hui.allocate_exact_size(Vec2::splat(art_sz), Sense::hover());
    let tex = cover_src.as_deref().and_then(|s| app.textures.get(&ctx, TexKind::RowThumb, s));
    widgets::paint_cover(&hui, arect, tex, 9.0, fallback_ico, p);
    hui.add_space(6.0);

    hui.vertical(|ui| {
        ui.add_space(if banner_tex.is_some() { 10.0 } else { 3.0 });
        ui.label(RichText::new(widgets::truncate(&title, 44)).font(theme::bold(20.0)).color(p.tx1));
        ui.label(RichText::new(widgets::truncate(&subtitle, 64)).size(11.5).color(if is_followed { p.accent2 } else { p.tx2 }));
    });

    hui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if let Some(pid) = pl_id {
            if widgets::icon_btn(ui, icon::PICTURE, 30.0, 13.5, false, true, p)
                .on_hover_text("Playlist appearance")
                .clicked()
            {
                app.open_playlist_visual_modal(pid);
            }
            if widgets::icon_btn(ui, icon::PENCIL, 30.0, 13.0, false, true, p)
                .on_hover_text("Rename playlist")
                .clicked()
            {
                app.open_rename_playlist_modal(pid);
            }
            if is_followed {
                if widgets::icon_btn(ui, icon::REFRESH, 30.0, 13.0, false, true, p)
                    .on_hover_text("Check followed playlist for new tracks")
                    .clicked()
                {
                    app.check_follow_for_playlist(&ctx, pid);
                }
            }
        } else if matches!(app.view, MainView::Library) {
            if widgets::btn(ui, Some(icon::REFRESH), "Rescan", 30.0, p).clicked() {
                app.rescan_all_sources(&ctx);
            }
        }
        if !app.visible_tracks.is_empty() {
            if widgets::btn(ui, Some(icon::SHUFFLE), "Shuffle", 30.0, p).clicked() {
                app.play_visible_shuffled(&ctx);
            }
            if widgets::btn_primary(ui, Some(icon::PLAY), "Play", 30.0, p).clicked() {
                app.play_visible_at(&ctx, 0);
            }
        }
    });
}

fn show_reco_strip(app: &mut App, ui: &mut egui::Ui, p: &Palette) {
    let ctx = ui.ctx().clone();
    ui.horizontal(|ui| {
        ui.label(widgets::icon(icon::SPARKLE, 12.5).color(p.accent2));
        ui.label(RichText::new("Quick picks").font(theme::bold(12.5)).color(p.tx2));
    });
    ui.add_space(3.0);
    let mut play_path: Option<String> = None;
    let items: Vec<(String, String, String, Option<String>)> = app
        .reco_tracks
        .iter()
        .take(10)
        .filter_map(|&idx| app.tracks.get(idx))
        .map(|t| (t.path.clone(), t.display_title().to_string(), t.display_artist().to_string(), app.cover_source_for_track(t)))
        .collect();
    egui::ScrollArea::horizontal()
        .id_salt("mp-reco-rail")
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                for (path, title, artist, src) in items {
                    let tex = if app.settings.show_art {
                        src.as_deref().and_then(|s| app.textures.get(&ctx, TexKind::RowThumb, s))
                    } else {
                        None
                    };
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(196.0, 50.0), Sense::click());
                    if resp.hovered() {
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    let fill = if resp.hovered() { p.btn_bg_hover } else { p.card_fill() };
                    let bd = if resp.hovered() { p.btn_bd_hover } else { p.border };
                    ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
                    ui.painter().rect_stroke(rect, CornerRadius::same(8), Stroke::new(1.0, bd), StrokeKind::Inside);
                    let arect = Rect::from_min_size(Pos2::new(rect.left() + 6.0, rect.center().y - 19.0), Vec2::splat(38.0));
                    widgets::paint_cover(ui, arect, tex, 5.0, icon::MUSIC_NOTE, p);
                    let tx_w = (rect.right() - arect.right() - 16.0).max(40.0);
                    widgets::paint_text_elided(ui, Pos2::new(arect.right() + 8.0, rect.center().y - 7.5), Align2::LEFT_CENTER, &title, theme::bold(11.8), p.tx1, tx_w);
                    widgets::paint_text_elided(ui, Pos2::new(arect.right() + 8.0, rect.center().y + 7.5), Align2::LEFT_CENTER, &artist, FontId::proportional(10.5), p.tx3, tx_w);
                    if resp.clicked() {
                        play_path = Some(path);
                    }
                }
            });
        });
    if let Some(p_str) = play_path {
        app.play_by_path(&ctx, &p_str);
    }
}

struct Cols {
    idx_x: f32,
    art_x: f32,
    title_x: f32,
    title_w: f32,
    album_x: f32,
    album_w: f32,
    dur_x: f32,
}

fn compute_columns(rect: Rect, show_art: bool, show_album: bool, show_dur: bool) -> Cols {
    let idx_w = 34.0;
    let art_w = if show_art { 46.0 } else { 0.0 };
    let menu_w = 30.0;
    let dur_w = if show_dur { 52.0 } else { 0.0 };
    let title_x = rect.left() + idx_w + art_w + 4.0;
    let right_end = rect.right() - menu_w - dur_w;
    let body_w = (right_end - title_x).max(80.0);
    let (title_w, album_w, album_x) = if show_album {
        let aw = (body_w * 0.32).clamp(110.0, 260.0);
        let tw = (body_w - aw - 14.0).max(80.0);
        (tw, aw, title_x + tw + 14.0)
    } else {
        (body_w, 0.0, right_end)
    };
    Cols {
        idx_x: rect.left() + idx_w * 0.5,
        art_x: rect.left() + idx_w,
        title_x,
        title_w,
        album_x,
        album_w,
        dur_x: rect.right() - menu_w - 6.0,
    }
}

enum RowAction {
    TogglePlay,
    PlayVisible(usize),
    PlayNext(String),
    AddToPlaylist(String, String),
    RemoveFromPlaylist(String, String),
    MoveInPlaylist(String, usize, usize),
    DownloadOnline(String, String, String, Option<String>),
    Reveal(String),
    FindAlt(String),
    ShowLyrics(usize),
    ToggleBlock(String),
    DeleteFile(String, String),
}
