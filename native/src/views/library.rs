//! Library, Source folder, Playlist, and Recent History tracklist views.
//! Uses strictly virtualized `ScrollArea::show_rows` so 2,000–50,000 tracks render
//! only the ~18 visible rows with zero idle GPU cost.

use crate::app::{App, FavScope, MainView, RailMode, TrackDragState};
use crate::models::{folder_display_name, format_time, format_total_duration, norm_path};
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
            let (cr, _) = ui.allocate_exact_size(Vec2::new(count_g.size().x + 4.0, 20.0), Sense::hover());
            widgets::paint_text_crisp(
                ui.painter(),
                Pos2::new(cr.right(), cr.center().y),
                Align2::RIGHT_CENTER,
                &count_text,
                FontId::proportional(11.5),
                p.tx2,
            );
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
    ui.add_space(10.0);

    // Quick Picks / Favorites horizontal rail on Library & Playlist views (when search is empty)
    let in_rail_view = matches!(app.view, MainView::Library | MainView::Playlist(_));
    let has_any_fav = app.favorites.total_unique_count() > 0;
    if in_rail_view
        && app.search_query.trim().is_empty()
        && ((app.settings.reco_enabled && !app.reco_tracks.is_empty()) || has_any_fav || app.rail_mode == RailMode::Favorites)
    {
        show_reco_strip(app, ui, p, is_playlist_id.as_deref());
        ui.add_space(10.0);
    }

    // List tools: Sort selector + show blocked info
    if app.settings.ui_sort_sel {
        ui.horizontal(|ui| {
            widgets::paint_icon_box(ui, icon::FILTER, 13.0, 16.0, p.tx3);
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
        ui.add_space(6.0);
    }

    // Empty state
    if app.visible_tracks.is_empty() {
        ui.add_space(42.0);
        ui.vertical_centered(|ui| {
            widgets::paint_icon_box(ui, icon::MUSIC, 34.0, 40.0, p.tx3);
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

    // Column header bar & rows share the EXACT same `row_w` (leaving a clean 14 px gutter for
    // the floating vertical scrollbar) so `#`, `Title`, `Album`, `⏱`, heart & `...` align to 0.0 px.
    let avail_w = ui.available_width();
    let scrollbar_gutter = 14.0f32;
    let row_w = (avail_w - scrollbar_gutter).max(160.0);
    let show_album = app.settings.col_album && row_w >= 560.0;
    let show_dur = app.settings.col_dur && row_w >= 360.0;
    let show_art = app.settings.show_art;
    let row_h = if app.settings.compact_rows || app.settings.ui_layout == "compact" { 38.0 } else { 52.0 };

    let (hdr_rect, _) = ui.allocate_exact_size(Vec2::new(avail_w, 26.0), Sense::hover());
    ui.painter().line_segment(
        [Pos2::new(hdr_rect.left(), hdr_rect.bottom()), Pos2::new(hdr_rect.right(), hdr_rect.bottom())],
        Stroke::new(1.0, p.border),
    );
    let hdr_inner = Rect::from_min_size(hdr_rect.min, Vec2::new(row_w, hdr_rect.height()));
    let cols = compute_columns(hdr_inner, row_h, show_art, show_album, show_dur);
    widgets::paint_text_crisp(ui.painter(), Pos2::new(cols.idx_x, hdr_rect.center().y), Align2::CENTER_CENTER, "#", FontId::proportional(11.0), p.tx3);
    widgets::paint_text_crisp(ui.painter(), Pos2::new(cols.title_x, hdr_rect.center().y), Align2::LEFT_CENTER, "Title", FontId::proportional(11.0), p.tx3);
    if show_album {
        widgets::paint_text_crisp(ui.painter(), Pos2::new(cols.album_x, hdr_rect.center().y), Align2::LEFT_CENTER, "Album", FontId::proportional(11.0), p.tx3);
    }
    if show_dur {
        widgets::paint_icon_centered(ui.painter(), Pos2::new(cols.dur_center_x, hdr_rect.center().y), icon::HISTORY, 12.0, p.tx3);
    }
    ui.add_space(2.0);

    // Virtualized track rows via `show_rows` (only paints visible rows!)
    let total_rows = app.visible_tracks.len();
    let cur_path = app.current_track().map(|t| t.path.clone());
    let double_click_mode = app.settings.track_click == "double";
    let mut act: Option<RowAction> = None;
    let playlists_snap: Vec<(String, String)> = app.playlists.iter().map(|pl| (pl.id.clone(), pl.name.clone())).collect();
    let allow_reorder = matches!(app.view, MainView::Library | MainView::Source(_) | MainView::Playlist(_))
        && app.settings.sort_mode == "default"
        && app.search_query.trim().is_empty();
    let cur_view_key = format!("{:?}", app.view);

    // Optional automated visual preview of drag-and-drop state (`MUSIC_PLAYER_DEBUG_DRAG=from,insert`)
    static DEBUG_DRAG: std::sync::OnceLock<Option<(usize, usize)>> = std::sync::OnceLock::new();
    let debug_drag = *DEBUG_DRAG.get_or_init(|| {
        std::env::var("MUSIC_PLAYER_DEBUG_DRAG").ok().and_then(|s| {
            let (a, b) = s.split_once(',')?;
            Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
        })
    });
    static DEBUG_DOTS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let debug_dots = *DEBUG_DOTS.get_or_init(|| std::env::var_os("MUSIC_PLAYER_DEBUG_DOTSMENU").is_some());

    // Drag-and-drop press-and-hold lifecycle (hold >= 180 ms OR move >= 7 px while pressed)
    let primary_down = ctx.input(|i| i.pointer.primary_down());
    let ptr_pos = ctx.input(|i| i.pointer.interact_pos().or(i.pointer.hover_pos()));
    let drag_cancel = ctx.input(|i| i.key_pressed(egui::Key::Escape) || i.pointer.secondary_pressed());
    if drag_cancel
        || app.modal.is_some()
        || app.track_drag.as_ref().is_some_and(|d| {
            d.view_key != cur_view_key
                || d.from_vis >= total_rows
                || app
                    .visible_tracks
                    .get(d.from_vis)
                    .and_then(|&ti| app.tracks.get(ti))
                    .is_none_or(|t| t.path != d.track_path)
        })
    {
        app.track_drag = None;
    }

    let mut suppress_row_click = false;
    if !primary_down {
        if let Some(finished) = app.track_drag.take() {
            if finished.active {
                suppress_row_click = true;
                if allow_reorder {
                    if let Some(to_vis) = drag_insert_to_target(finished.from_vis, finished.target_insert, total_rows) {
                        act = Some(RowAction::MoveVisible(finished.from_vis, to_vis));
                    }
                }
            }
        }
    } else if let Some(ref mut drag) = app.track_drag {
        if !drag.active {
            let held_ms = drag.pressed_at.elapsed().as_millis();
            let moved = ptr_pos.map(|p_pos| p_pos.distance(drag.press_pos)).unwrap_or(0.0);
            if held_ms >= 180 || moved >= 7.0 {
                if allow_reorder {
                    drag.active = true;
                } else if !drag.blocked_hint_shown {
                    drag.blocked_hint_shown = true;
                    let hint = if !app.search_query.trim().is_empty() {
                        "Clear search to reorder tracks"
                    } else {
                        "Switch Sort to 'default' to reorder tracks"
                    };
                    app.toast(hint, false);
                }
            } else {
                // Keep hold timer ticking ONLY while primary button is held (< 180 ms) -> 0% idle GPU
                ctx.request_repaint_after(std::time::Duration::from_millis(25));
            }
        }
    }

    let active_drag_from = app
        .track_drag
        .as_ref()
        .filter(|d| d.active)
        .map(|d| d.from_vis)
        .or_else(|| debug_drag.map(|(f, _)| f));
    let mut new_drag_candidate: Option<TrackDragState> = None;

    // Set `item_spacing.y = 0.0` BEFORE `show_rows` so egui computes total height &
    // visible row range with the exact same `row_h` stride painted inside the closure
    // (eliminates phantom bottom whitespace and lets edge rows clip smoothly pixel-by-pixel).
    let drag_scroll_y = app
        .track_drag
        .as_ref()
        .and_then(|d| if d.active { d.scroll_y } else { None });
    let scroll_out = ui
        .scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let mut sa = egui::ScrollArea::vertical()
                .id_salt(("mp-tracklist", &cur_view_key))
                .auto_shrink([false, false])
                .scroll_source(egui::scroll_area::ScrollSource {
                    scroll_bar: true,
                    drag: egui::scroll_area::DragScroll::Never,
                    mouse_wheel: true,
                });
            if let Some(sy) = drag_scroll_y {
                sa = sa.vertical_scroll_offset(sy);
            }
            sa.show_rows(ui, row_h, total_rows, |ui, range| {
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
                        let is_drag_source = active_drag_from == Some(vis_i);
                        let cover_src = if show_art { app.cover_source_for_track(track) } else { None };
                        let tex = cover_src
                            .as_deref()
                            .and_then(|s| app.textures.get(&ctx, TexKind::RowThumb, s));

                        let w = ui.available_width().min(row_w);
                        let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, row_h), Sense::click_and_drag());
                        let c = compute_columns(rect, row_h, show_art, show_album, show_dur);

                        // Register inline heart & 3-dots hitboxes unconditionally (while inside
                        // `ui.clip_rect()`) so hovering them never steals `resp.hovered()` and flickers.
                        let is_fav_global = app.favorites.is_global(&t_path);
                        let is_fav_local = is_playlist_id
                            .as_deref()
                            .is_some_and(|pid| app.favorites.is_in_playlist(pid, &t_path));
                        let is_fav_any = is_fav_global || is_fav_local;
                        let heart_rect = Rect::from_center_size(Pos2::new(c.fav_x, rect.center().y), Vec2::splat(26.0));
                        let heart_clip = heart_rect.intersect(ui.clip_rect());
                        let heart_visible = heart_clip.is_positive() && heart_clip.height() >= 4.0;
                        let hresp = if heart_visible {
                            Some(ui.interact(
                                heart_clip,
                                ui.scope_id().with(("row-fav", vis_i, t_path.as_str())),
                                Sense::click(),
                            ))
                        } else {
                            None
                        };
                        let heart_hov = hresp
                            .as_ref()
                            .is_some_and(|r| r.hovered() || r.is_pointer_button_down_on());

                        let dots_rect = Rect::from_center_size(Pos2::new(c.menu_x, rect.center().y), Vec2::splat(26.0));
                        let dots_clip = dots_rect.intersect(ui.clip_rect());
                        let dots_visible = dots_clip.is_positive() && dots_clip.height() >= 4.0;
                        let dots_id = ui.scope_id().with(("row-dots", vis_i, t_path.as_str()));
                        let dots_menu_id = dots_id.with("menu");
                        let dresp = if dots_visible {
                            Some(ui.interact(dots_clip, dots_id, Sense::click()))
                        } else {
                            None
                        };
                        if debug_dots && vis_i == 0 && !egui::Popup::is_id_open(&ctx, dots_menu_id) {
                            egui::Popup::open_id(&ctx, dots_menu_id);
                        }
                        let dots_popup_open = egui::Popup::is_id_open(&ctx, dots_menu_id);
                        let dots_hov = dresp
                            .as_ref()
                            .is_some_and(|r| r.hovered() || r.is_pointer_button_down_on());

                        // Arm press-and-hold drag candidate when primary button goes down on row body
                        if active_drag_from.is_none()
                            && app.track_drag.is_none()
                            && new_drag_candidate.is_none()
                            && resp.is_pointer_button_down_on()
                            && !heart_hov
                            && !dots_hov
                            && !dots_popup_open
                            && app.modal.is_none()
                        {
                            if let Some(pos) = ptr_pos {
                                new_drag_candidate = Some(TrackDragState {
                                    view_key: cur_view_key.clone(),
                                    from_vis: vis_i,
                                    track_path: t_path.clone(),
                                    title: t_title.clone(),
                                    artist: t_artist.clone(),
                                    press_pos: pos,
                                    pressed_at: std::time::Instant::now(),
                                    active: false,
                                    target_insert: vis_i,
                                    scroll_y: None,
                                    blocked_hint_shown: false,
                                });
                                ctx.request_repaint_after(std::time::Duration::from_millis(25));
                            }
                        }

                        let hovered = active_drag_from.is_none()
                            && (resp.hovered() || heart_hov || dots_hov || dots_popup_open);
                        let cr = CornerRadius::same(7);
                        let pill_rect = rect.shrink2(Vec2::new(0.0, 1.5));
                        if is_drag_source {
                            ui.painter().rect_filled(pill_rect, cr, with_alpha(p.accent, 22));
                            ui.painter().rect_stroke(
                                pill_rect,
                                cr,
                                Stroke::new(1.2, with_alpha(p.accent2, 130)),
                                StrokeKind::Inside,
                            );
                        } else if is_playing_row {
                            ui.painter().rect_filled(pill_rect, cr, with_alpha(p.accent, 34));
                            ui.painter().rect_stroke(pill_rect, cr, Stroke::new(1.0, with_alpha(p.accent2, 110)), StrokeKind::Inside);
                        } else if hovered {
                            ui.painter().rect_filled(pill_rect, cr, with_alpha(p.bg3, 185));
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
                    widgets::paint_icon_centered(ui.painter(), Pos2::new(c.idx_x, rect.center().y), glyph, 12.5, p.accent2);
                } else if hovered {
                    widgets::paint_icon_centered(ui.painter(), Pos2::new(c.idx_x, rect.center().y), icon::PLAY, 12.0, p.tx1);
                } else {
                    widgets::paint_text_crisp(ui.painter(), Pos2::new(c.idx_x, rect.center().y), Align2::CENTER_CENTER, &format!("{}", vis_i + 1), FontId::monospace(11.0), p.tx3);
                }

                // Cover thumbnail
                if show_art {
                    let arect = Rect::from_min_size(Pos2::new(c.art_x, rect.center().y - c.art_sz * 0.5), Vec2::splat(c.art_sz));
                    widgets::paint_cover(ui, arect, tex, 6.0, if t_online { icon::GLOBE } else { icon::MUSIC_NOTE }, p);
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
                        (c.album_w - 14.0).max(40.0),
                    );
                }

                // Favorite heart toggle (hitbox already registered above to prevent hover flicker)
                let mut heart_clicked = false;
                if (hovered || is_fav_any) && heart_visible {
                    if heart_hov {
                        ui.painter().rect_filled(
                            heart_rect,
                            CornerRadius::same(6),
                            with_alpha(if is_fav_any { p.accent } else { p.tx1 }, 24),
                        );
                    }
                    let h_col = if is_fav_any {
                        p.accent2
                    } else if heart_hov {
                        p.tx1
                    } else {
                        p.tx2
                    };
                    widgets::paint_icon_centered(
                        ui.painter(),
                        heart_rect.center(),
                        if is_fav_any { icon::HEART_FILL } else { icon::HEART },
                        12.5,
                        h_col,
                    );
                }
                if let Some(hr_resp) = hresp {
                    if hr_resp.clicked() {
                        act = Some(RowAction::OpenFavorite(t_path.clone()));
                        heart_clicked = true;
                    }
                    if hovered || is_fav_any {
                        hr_resp.on_hover_text(if is_fav_any {
                            "Manage favorite"
                        } else {
                            "Add to favorites"
                        });
                    }
                }

                // Duration
                if show_dur {
                    let dur_s = if t_dur > 0 { format_time(t_dur as f64) } else { "—".into() };
                    widgets::paint_text_crisp(
                        ui.painter(),
                        Pos2::new(c.dur_x, rect.center().y),
                        Align2::RIGHT_CENTER,
                        &dur_s,
                        FontId::monospace(11.5),
                        p.tx3,
                    );
                }

                // Row overflow `...` button — opens the exact same menu as right-click
                let mut dots_clicked = false;
                if (hovered || is_playing_row || dots_popup_open) && dots_visible {
                    if dots_hov || dots_popup_open {
                        ui.painter().rect_filled(
                            dots_rect,
                            CornerRadius::same(6),
                            with_alpha(
                                if dots_popup_open { p.accent } else { p.tx1 },
                                if dots_popup_open { 44 } else { 24 },
                            ),
                        );
                    }
                    let d_col = if dots_popup_open {
                        p.accent2
                    } else if dots_hov {
                        p.tx1
                    } else if hovered {
                        p.tx2
                    } else {
                        p.tx3
                    };
                    widgets::paint_icon_centered(
                        ui.painter(),
                        dots_rect.center(),
                        icon::DOTS,
                        12.5,
                        d_col,
                    );
                }

                let pl_id_opt = is_playlist_id.clone();
                if let Some(ref dr) = dresp {
                    let toggle_menu = dr.clicked() || dr.secondary_clicked();
                    if toggle_menu {
                        dots_clicked = true;
                        app.track_drag = None;
                    }
                    egui::Popup::menu(dr)
                        .id(dots_menu_id)
                        .open_memory(toggle_menu.then_some(egui::SetOpenCommand::Toggle))
                        .align(egui::RectAlign::BOTTOM_END)
                        .gap(4.0)
                        .show(|ui| {
                            render_track_context_menu(
                                ui,
                                p,
                                vis_i,
                                total_rows,
                                &t_path,
                                &t_title,
                                &t_artist,
                                t_online,
                                t_yt_id.as_deref(),
                                &t_bkey,
                                is_blocked,
                                is_fav_any,
                                pl_id_opt.as_deref(),
                                allow_reorder,
                                &playlists_snap,
                                &mut act,
                            );
                        });
                    if !dots_popup_open && active_drag_from.is_none() && (hovered || is_playing_row) {
                        dr.clone().on_hover_text("Track options");
                    }
                }

                // Click play (suppressed when clicking heart, 3-dots menu, or ending a hold/drag)
                let play_trigger = !heart_clicked
                    && !dots_clicked
                    && !suppress_row_click
                    && active_drag_from.is_none()
                    && if double_click_mode { resp.double_clicked() } else { resp.clicked() };
                if play_trigger {
                    if is_playing_row {
                        act = Some(RowAction::TogglePlay);
                    } else {
                        act = Some(RowAction::PlayVisible(vis_i));
                    }
                }

                // Context menu (right-click) — every icon uses `theme::ICONS` (`anime-icons.ttf`)
                resp.context_menu(|ui| {
                    render_track_context_menu(
                        ui,
                        p,
                        vis_i,
                        total_rows,
                        &t_path,
                        &t_title,
                        &t_artist,
                        t_online,
                        t_yt_id.as_deref(),
                        &t_bkey,
                        is_blocked,
                        is_fav_any,
                        pl_id_opt.as_deref(),
                        allow_reorder,
                        &playlists_snap,
                        &mut act,
                    );
                });
                    }
                })
        })
        .inner;

    if let Some(cand) = new_drag_candidate {
        app.track_drag = Some(cand);
    }

    // Active drag-and-drop overlay: edge auto-scroll, glowing insertion bar & floating rank pill
    let list_rect = scroll_out.inner_rect;
    let mut scroll_y = scroll_out.state.clamped_offset().y;
    let max_scroll_y = (scroll_out.content_size.y - list_rect.height()).max(0.0);

    let drag_visual: Option<(usize, usize, String, String, Pos2)> = if let Some(ref mut drag) = app.track_drag {
        if drag.active {
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            let pos = ptr_pos.unwrap_or(drag.press_pos);

            // Smooth auto-scroll when dragging near the top/bottom edge of the tracklist
            // (setting `drag.scroll_y = None` outside edge zones preserves normal wheel scrolling mid-drag!)
            let edge_zone = 44.0f32;
            let dt = ctx.input(|i| i.stable_dt).clamp(0.004, 0.05);
            let mut auto_dy = 0.0f32;
            if pos.y < list_rect.top() + edge_zone && scroll_y > 0.0 {
                let t = ((list_rect.top() + edge_zone - pos.y) / edge_zone).clamp(0.0, 1.5);
                auto_dy = -(220.0 + 480.0 * t * t) * dt;
            } else if pos.y > list_rect.bottom() - edge_zone && scroll_y < max_scroll_y {
                let t = ((pos.y - (list_rect.bottom() - edge_zone)) / edge_zone).clamp(0.0, 1.5);
                auto_dy = (220.0 + 480.0 * t * t) * dt;
            }
            if auto_dy.abs() > 0.01 {
                scroll_y = (scroll_y + auto_dy).clamp(0.0, max_scroll_y);
                drag.scroll_y = Some(scroll_y);
                ctx.request_repaint_after(std::time::Duration::from_millis(16));
            } else {
                drag.scroll_y = None;
            }

            let rel_y = (pos.y - list_rect.top() + scroll_y).max(0.0);
            drag.target_insert = ((rel_y / row_h).round() as isize).clamp(0, total_rows as isize) as usize;
            Some((drag.from_vis, drag.target_insert, drag.title.clone(), drag.artist.clone(), pos))
        } else {
            None
        }
    } else if let Some((dbg_from, dbg_ins)) = debug_drag {
        if dbg_from < total_rows {
            let ti = app.visible_tracks[dbg_from];
            let t = &app.tracks[ti];
            let ins = dbg_ins.min(total_rows);
            let ghost_y = (list_rect.top() + ins as f32 * row_h - scroll_y - 12.0)
                .clamp(list_rect.top() + 8.0, list_rect.bottom() - 48.0);
            Some((
                dbg_from,
                ins,
                t.display_title().to_string(),
                t.display_artist().to_string(),
                Pos2::new(list_rect.left() + 180.0, ghost_y),
            ))
        } else {
            None
        }
    } else {
        None
    };

    if let Some((from_vis, target_insert, d_title, d_artist, pos)) = drag_visual {
        let dest_vis = drag_insert_to_target(from_vis, target_insert, total_rows);
        // Insertion line clipped strictly inside the tracklist viewport
        if dest_vis.is_some() {
            let line_y = (list_rect.top() + target_insert as f32 * row_h - scroll_y)
                .clamp(list_rect.top() + 1.5, list_rect.bottom() - 1.5);
            let lp = ui.painter().with_clip_rect(list_rect);
            let x0 = list_rect.left() + 10.0;
            let x1 = (list_rect.right() - 14.0).max(x0 + 20.0);
            lp.line_segment([Pos2::new(x0, line_y), Pos2::new(x1, line_y)], Stroke::new(2.5, p.accent2));
            lp.circle_filled(Pos2::new(x0, line_y), 4.0, p.accent2);
            lp.circle_filled(Pos2::new(x1, line_y), 3.0, p.accent2);
        }

        // Sleek floating ghost card following the pointer (`Order::Tooltip`, non-interactive)
        let screen = ctx.content_rect();
        let card_w = 296.0f32.min((list_rect.width() - 24.0).max(180.0));
        let card_h = 44.0f32;
        let gx = (pos.x - 28.0).clamp(screen.left() + 10.0, (screen.right() - card_w - 10.0).max(screen.left() + 10.0));
        let gy = (pos.y - card_h * 0.5).clamp(screen.top() + 10.0, (screen.bottom() - card_h - 10.0).max(screen.top() + 10.0));
        egui::Area::new(egui::Id::unique("mp-track-drag-ghost"))
            .order(egui::Order::Tooltip)
            .interactable(false)
            .fixed_pos(Pos2::new(gx, gy))
            .show(&ctx, |ui| {
                let (gr, _) = ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::hover());
                let cr = CornerRadius::same(9);
                ui.painter().rect_filled(gr, cr, with_alpha(p.bg1, 242));
                ui.painter().rect_stroke(gr, cr, Stroke::new(1.5, p.accent2), StrokeKind::Inside);
                widgets::paint_icon_centered(
                    ui.painter(),
                    Pos2::new(gr.left() + 16.0, gr.center().y),
                    icon::MENU,
                    12.5,
                    p.accent2,
                );
                let rank_txt = match dest_vis {
                    Some(to) => format!("#{} → #{}", from_vis + 1, to + 1),
                    None => format!("#{}", from_vis + 1),
                };
                let rk_g = ui.painter().layout_no_wrap(rank_txt.clone(), FontId::monospace(11.0), p.accent2);
                let pill_w = rk_g.size().x + 14.0;
                let pill_r = Rect::from_min_size(
                    Pos2::new(gr.right() - pill_w - 8.0, gr.center().y - 11.0),
                    Vec2::new(pill_w, 22.0),
                );
                ui.painter().rect_filled(pill_r, CornerRadius::same(6), with_alpha(p.accent, 42));
                ui.painter().rect_stroke(pill_r, CornerRadius::same(6), Stroke::new(1.0, with_alpha(p.accent2, 130)), StrokeKind::Inside);
                ui.painter().text(pill_r.center(), Align2::CENTER_CENTER, rank_txt, FontId::monospace(11.0), p.accent2);

                let tx_x = gr.left() + 30.0;
                let tx_w = (pill_r.left() - tx_x - 8.0).max(50.0);
                widgets::paint_text_elided(ui, Pos2::new(tx_x, gr.center().y - 7.0), Align2::LEFT_CENTER, &d_title, theme::bold(12.2), p.tx1, tx_w);
                widgets::paint_text_elided(ui, Pos2::new(tx_x, gr.center().y + 7.5), Align2::LEFT_CENTER, &d_artist, FontId::proportional(10.8), p.tx2, tx_w);
            });
    }

    // Optional automated visual verification preview of the right-click context menu
    // (`MUSIC_PLAYER_DEBUG_CTXMENU=1` for left/center, `=right` near the right edge to verify submenu flip)
    static DEBUG_CTX: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    if let Some(mode) = DEBUG_CTX.get_or_init(|| std::env::var("MUSIC_PLAYER_DEBUG_CTXMENU").ok()) {
        if let Some(&first_i) = app.visible_tracks.first() {
            if let Some(t) = app.tracks.get(first_i) {
                let tp = t.path.clone();
                let tt = t.display_title().to_string();
                let ta = t.display_artist().to_string();
                let ton = t.is_online();
                let tyt = t.yt_id();
                let tbk = t.block_key();
                let is_blk = app.blocked.contains(&tbk);
                let is_fv = app.favorites.is_any(&tp, is_playlist_id.as_deref());
                let screen = ctx.content_rect();
                let pos = if mode.eq_ignore_ascii_case("right") {
                    Pos2::new((screen.right() - widgets::MENU_W - 24.0).max(20.0), 290.0)
                } else {
                    Pos2::new(380.0, 290.0)
                };
                egui::Area::new(egui::Id::unique("mp-debug-ctx-preview"))
                    .order(egui::Order::Foreground)
                    .fixed_pos(pos)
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
                                color: Color32::from_black_alpha(120),
                            })
                            .show(ui, |ui| {
                                render_track_context_menu(
                                    ui,
                                    p,
                                    0,
                                    total_rows,
                                    &tp,
                                    &tt,
                                    &ta,
                                    ton,
                                    tyt.as_deref(),
                                    &tbk,
                                    is_blk,
                                    is_fv,
                                    is_playlist_id.as_deref(),
                                    false,
                                    &playlists_snap,
                                    &mut act,
                                );
                            });
                    });
            }
        }
    }

    if let Some(action) = act {
        match action {
            RowAction::TogglePlay => app.toggle_play_pause(&ctx),
            RowAction::PlayVisible(vi) => app.play_visible_at(&ctx, vi),
            RowAction::PlayNext(path) => app.enqueue_play_next(path),
            RowAction::OpenFavorite(path) => app.open_favorite_modal(&path),
            RowAction::AddToPlaylist(pid, path) => app.add_track_to_playlist(&pid, &path),
            RowAction::RemoveFromPlaylist(pid, path) => app.remove_track_from_playlist(&pid, &path),
            RowAction::MoveVisible(from, to) => app.reorder_visible_track(from, to),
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
            widgets::paint_icon_box(ui, icon::HISTORY, 32.0, 38.0, p.tx3);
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
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::vertical()
            .id_salt("mp-history-scroll")
            .auto_shrink([false, false])
            .show_rows(ui, row_h, matching.len(), |ui, range| {
                ui.spacing_mut().item_spacing.y = 0.0;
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
        let cur = ui.cursor().min;
        let t_col = widgets::backdrop_adapted_color(Pos2::new(cur.x, cur.y + 12.0), 180.0, Align2::LEFT_CENTER, p.tx1);
        let sub_base = if is_followed { theme::blend(p.accent2, p.tx2, 0.35) } else { p.tx2 };
        let s_col = widgets::backdrop_adapted_color(Pos2::new(cur.x, cur.y + 30.0), 160.0, Align2::LEFT_CENTER, sub_base);
        ui.label(RichText::new(widgets::truncate(&title, 44)).font(theme::bold(20.0)).color(t_col));
        ui.label(RichText::new(widgets::truncate(&subtitle, 64)).size(11.5).color(s_col));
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

#[allow(clippy::too_many_arguments)]
fn render_track_context_menu(
    ui: &mut egui::Ui,
    p: &Palette,
    vis_i: usize,
    total_rows: usize,
    t_path: &str,
    t_title: &str,
    t_artist: &str,
    t_online: bool,
    t_yt_id: Option<&str>,
    t_bkey: &str,
    is_blocked: bool,
    is_fav: bool,
    pl_id_opt: Option<&str>,
    allow_reorder: bool,
    playlists_snap: &[(String, String)],
    act: &mut Option<RowAction>,
) {
    widgets::style_context_menu(ui, widgets::MENU_W);
    if widgets::menu_item(ui, icon::PLAY, "Play now", p.tx1, p).clicked() {
        *act = Some(RowAction::PlayVisible(vis_i));
        ui.close();
    }
    if widgets::menu_item(ui, icon::QUEUE, "Play next", p.tx1, p).clicked() {
        *act = Some(RowAction::PlayNext(t_path.to_string()));
        ui.close();
    }
    let (fav_ico, fav_lbl, fav_col) = if is_fav {
        (icon::HEART_FILL, "Manage favorite…", p.accent2)
    } else {
        (icon::HEART, "Add to favorites…", p.tx1)
    };
    if widgets::menu_item(ui, fav_ico, fav_lbl, fav_col, p).clicked() {
        *act = Some(RowAction::OpenFavorite(t_path.to_string()));
        ui.close();
    }
    widgets::menu_sub(ui, icon::PLAYLIST, "Add to playlist", p, widgets::SUBMENU_W, |ui| {
        let mut picked = false;
        for (pid, pname) in playlists_snap {
            if widgets::menu_item(ui, icon::PLAYLIST, pname, p.tx1, p).clicked() {
                *act = Some(RowAction::AddToPlaylist(pid.clone(), t_path.to_string()));
                picked = true;
            }
        }
        if playlists_snap.is_empty() {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                ui.label(RichText::new("No playlists yet").size(12.0).color(p.tx3));
            });
            ui.add_space(4.0);
        }
        picked
    });
    if allow_reorder && total_rows > 1 {
        widgets::menu_separator(ui, p);
        if vis_i > 0 && widgets::menu_item(ui, icon::CHEVRON_UP, "Move up", p.tx1, p).clicked() {
            *act = Some(RowAction::MoveVisible(vis_i, vis_i - 1));
            ui.close();
        }
        if vis_i + 1 < total_rows && widgets::menu_item(ui, icon::CHEVRON_DOWN, "Move down", p.tx1, p).clicked() {
            *act = Some(RowAction::MoveVisible(vis_i, vis_i + 1));
            ui.close();
        }
    }
    widgets::menu_separator(ui, p);
    if t_online {
        if let Some(ytid) = t_yt_id {
            if widgets::menu_item(ui, icon::DOWNLOAD, "Download locally", p.tx1, p).clicked() {
                *act = Some(RowAction::DownloadOnline(
                    ytid.to_string(),
                    t_title.to_string(),
                    t_artist.to_string(),
                    pl_id_opt.map(str::to_string),
                ));
                ui.close();
            }
        }
    } else if widgets::menu_item(
        ui,
        icon::FOLDER,
        if cfg!(target_os = "windows") { "Show in Explorer" } else { "Show in File Manager" },
        p.tx1,
        p,
    )
    .clicked()
    {
        *act = Some(RowAction::Reveal(t_path.to_string()));
        ui.close();
    }
    if widgets::menu_item(ui, icon::SWAP_SOURCE, "Find alternative source", p.tx1, p).clicked() {
        *act = Some(RowAction::FindAlt(t_path.to_string()));
        ui.close();
    }
    if widgets::menu_item(ui, icon::LYRICS, "Lyrics", p.tx1, p).clicked() {
        *act = Some(RowAction::ShowLyrics(vis_i));
        ui.close();
    }
    widgets::menu_separator(ui, p);
    let blk_lbl = if is_blocked { "Unblock track" } else { "Block / hide track" };
    if widgets::menu_item(ui, icon::BAN, blk_lbl, p.tx1, p).clicked() {
        *act = Some(RowAction::ToggleBlock(t_bkey.to_string()));
        ui.close();
    }
    if let Some(pid) = pl_id_opt {
        if widgets::menu_item(ui, icon::MINUS, "Remove from playlist", p.warn, p).clicked() {
            *act = Some(RowAction::RemoveFromPlaylist(pid.to_string(), t_path.to_string()));
            ui.close();
        }
    }
    if !t_online {
        if widgets::menu_item(ui, icon::TRASH, "Delete file from disk", p.bad, p).clicked() {
            *act = Some(RowAction::DeleteFile(t_path.to_string(), t_title.to_string()));
            ui.close();
        }
    }
}

fn show_reco_strip(app: &mut App, ui: &mut egui::Ui, p: &Palette, active_pl_id: Option<&str>) {
    let ctx = ui.ctx().clone();
    let global_fav_n = app.favorites.global.len();
    let local_fav_n = active_pl_id
        .map(|id| app.favorites.playlist_list(id).len())
        .unwrap_or(0);
    let shown_fav_n = match app.fav_scope {
        FavScope::Global => global_fav_n,
        FavScope::Local => local_fav_n,
    };

    // Header row: Quick picks <-> Favorites switch + Global/Local scope filter + scroll arrows
    let mut step_scroll: f32 = 0.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        if widgets::seg_pill(
            ui,
            Some(icon::SPARKLE),
            "Quick picks",
            app.rail_mode == RailMode::QuickPicks,
            24.0,
            p,
        )
        .clicked()
        {
            app.rail_mode = RailMode::QuickPicks;
            app.rail_scroll_x = 0.0;
            app.rail_scroll_target_x = None;
        }
        let fav_lbl = if shown_fav_n > 0 {
            format!("Favorites ({shown_fav_n})")
        } else {
            "Favorites".into()
        };
        if widgets::seg_pill(
            ui,
            Some(if app.rail_mode == RailMode::Favorites { icon::HEART_FILL } else { icon::HEART }),
            &fav_lbl,
            app.rail_mode == RailMode::Favorites,
            24.0,
            p,
        )
        .clicked()
        {
            app.rail_mode = RailMode::Favorites;
            app.rail_scroll_x = 0.0;
            app.rail_scroll_target_x = None;
        }

        // Global / Local filter (always visible in Favorites mode, and in Quick picks inside playlists)
        if app.rail_mode == RailMode::Favorites || active_pl_id.is_some() {
            ui.add_space(6.0);
            if widgets::seg_pill(ui, Some(icon::GLOBE), "Global", app.fav_scope == FavScope::Global, 22.0, p)
                .on_hover_text("All library scope")
                .clicked()
            {
                app.fav_scope = FavScope::Global;
                app.rail_scroll_x = 0.0;
                app.rail_scroll_target_x = None;
            }
            let local_tip = if let Some(pid) = active_pl_id {
                let pname = app.playlists.iter().find(|pl| pl.id == pid).map(|pl| pl.name.as_str()).unwrap_or("playlist");
                format!("Local to playlist \"{pname}\"")
            } else {
                "Open a playlist to filter local favorites".to_string()
            };
            let local_lbl = if active_pl_id.is_some() && app.rail_mode == RailMode::Favorites && local_fav_n > 0 {
                format!("Local ({local_fav_n})")
            } else {
                "Local".into()
            };
            if widgets::seg_pill(ui, Some(icon::PLAYLIST), &local_lbl, app.fav_scope == FavScope::Local, 22.0, p)
                .on_hover_text(local_tip)
                .clicked()
            {
                app.fav_scope = FavScope::Local;
                app.rail_scroll_x = 0.0;
                app.rail_scroll_target_x = None;
            }
        }

        // Right-aligned chevron arrows for crisp click-scrolling
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            if widgets::icon_btn(ui, icon::CHEVRON_RIGHT, 22.0, 10.0, false, true, p)
                .on_hover_text("Scroll right")
                .clicked()
            {
                step_scroll = 260.0;
            }
            if widgets::icon_btn(ui, icon::CHEVRON_LEFT, 22.0, 10.0, false, true, p)
                .on_hover_text("Scroll left")
                .clicked()
            {
                step_scroll = -260.0;
            }
        });
    });
    ui.add_space(7.0);

    // Build displayed items based on mode & Global/Local scope
    let items: Vec<(String, String, String, Option<String>, bool, bool)> = match app.rail_mode {
        RailMode::QuickPicks => {
            if app.fav_scope == FavScope::Local {
                if let Some(pid) = active_pl_id {
                    let pl_paths: std::collections::HashSet<String> = app
                        .playlists
                        .iter()
                        .find(|pl| pl.id == pid)
                        .map(|pl| pl.paths.iter().map(|s| norm_path(s)).collect())
                        .unwrap_or_default();
                    let mut scored: Vec<(usize, u64)> = app
                        .tracks
                        .iter()
                        .enumerate()
                        .filter(|(_, t)| pl_paths.contains(&norm_path(&t.path)) && !app.blocked.contains(&t.block_key()))
                        .map(|(i, t)| {
                            let sc = app.plays.get(&t.path).map(|s| s.n * 1000 + s.secs as u64).unwrap_or(0);
                            (i, sc)
                        })
                        .collect();
                    scored.sort_by(|a, b| b.1.cmp(&a.1));
                    scored
                        .into_iter()
                        .take(14)
                        .filter_map(|(idx, _)| app.tracks.get(idx))
                        .map(|t| {
                            let g = app.favorites.is_global(&t.path);
                            let l = app.favorites.is_in_playlist(pid, &t.path);
                            (t.path.clone(), t.display_title().to_string(), t.display_artist().to_string(), app.cover_source_for_track(t), g, l)
                        })
                        .collect()
                } else {
                    Vec::new()
                }
            } else {
                app.reco_tracks
                    .iter()
                    .take(14)
                    .filter_map(|&idx| app.tracks.get(idx))
                    .map(|t| {
                        let g = app.favorites.is_global(&t.path);
                        let l = active_pl_id.is_some_and(|id| app.favorites.is_in_playlist(id, &t.path));
                        (t.path.clone(), t.display_title().to_string(), t.display_artist().to_string(), app.cover_source_for_track(t), g, l)
                    })
                    .collect()
            }
        }
        RailMode::Favorites => {
            let paths: Vec<String> = match app.fav_scope {
                FavScope::Global => app.favorites.global.clone(),
                FavScope::Local => active_pl_id
                    .map(|id| app.favorites.playlist_list(id).to_vec())
                    .unwrap_or_default(),
            };
            paths
                .into_iter()
                .map(|path| {
                    let g = app.favorites.is_global(&path);
                    let l = active_pl_id.is_some_and(|id| app.favorites.is_in_playlist(id, &path));
                    if let Some(t) = app.track_by_path(&path) {
                        (t.path.clone(), t.display_title().to_string(), t.display_artist().to_string(), app.cover_source_for_track(t), g, l)
                    } else {
                        let fallback = path.rsplit(['\\', '/']).next().unwrap_or(&path).to_string();
                        (path, fallback, "Saved favorite".into(), None, g, l)
                    }
                })
                .collect()
        }
    };

    if items.is_empty() {
        let msg = match (app.rail_mode, app.fav_scope, active_pl_id) {
            (RailMode::Favorites, FavScope::Local, None) => {
                "Open a playlist on the left to view its local favorites, or switch to Global."
            }
            (RailMode::Favorites, FavScope::Local, Some(_)) => {
                "No local favorites in this playlist yet — click ♥ on any track to add one."
            }
            (RailMode::Favorites, FavScope::Global, _) => {
                "No global favorites yet — click ♥ on a track or right-click → Add to favorites."
            }
            _ => "No picks available for this view yet.",
        };
        let avail = ui.available_width();
        let (er, _) = ui.allocate_exact_size(Vec2::new(avail, 44.0), Sense::hover());
        ui.painter().rect_filled(er, CornerRadius::same(8), with_alpha(p.bg2, if p.has_backdrop { 76 } else { 150 }));
        ui.painter().rect_stroke(er, CornerRadius::same(8), Stroke::new(1.0, p.border), StrokeKind::Inside);
        ui.painter().text(er.center(), Align2::CENTER_CENTER, msg, FontId::proportional(11.8), p.tx3);
        return;
    }

    let card_w = 212.0f32;
    let card_h = 54.0f32;
    let card_gap = 10.0f32;
    let avail_w = ui.available_width();
    let total_content_w = items.len() as f32 * card_w + (items.len().saturating_sub(1) as f32) * card_gap;
    let max_scroll = (total_content_w - avail_w).max(0.0);

    // Apply click arrow step
    if step_scroll != 0.0 {
        let base = app.rail_scroll_target_x.unwrap_or(app.rail_scroll_x);
        app.rail_scroll_target_x = Some((base + step_scroll).clamp(0.0, max_scroll));
    }

    // Redirect vertical mouse wheel to smooth horizontal scroll when hovering the rail area
    let predicted_rect = Rect::from_min_size(ui.cursor().min, Vec2::new(avail_w, card_h));
    let ptr_in_rail = ctx.input(|i| i.pointer.hover_pos().is_some_and(|pos| predicted_rect.contains(pos)));
    if ptr_in_rail && max_scroll > 0.5 {
        let (dx, dy) = ctx.input_mut(|i| {
            let sd = i.smooth_scroll_delta;
            if sd.y.abs() > 0.1 || sd.x.abs() > 0.1 {
                // Consume vertical delta so the outer tracklist doesn't scroll at the same time
                let out = (sd.x, sd.y);
                i.smooth_scroll_delta = Vec2::ZERO;
                out
            } else {
                (0.0, 0.0)
            }
        });
        let delta = if dx.abs() > dy.abs() { -dx } else { -dy * 1.35 };
        if delta.abs() > 0.1 {
            let base = app.rail_scroll_target_x.unwrap_or(app.rail_scroll_x);
            app.rail_scroll_target_x = Some((base + delta).clamp(0.0, max_scroll));
        }
    }

    // Smooth ease toward scroll target (only schedules repaints while animating -> 0% idle GPU!)
    if let Some(target) = app.rail_scroll_target_x {
        let t_clamped = target.clamp(0.0, max_scroll);
        let diff = t_clamped - app.rail_scroll_x;
        if diff.abs() <= 0.75 || !app.settings.animations {
            app.rail_scroll_x = t_clamped;
            app.rail_scroll_target_x = None;
        } else {
            app.rail_scroll_x += diff * 0.28;
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
    } else {
        app.rail_scroll_x = app.rail_scroll_x.clamp(0.0, max_scroll);
    }

    let mut play_path: Option<String> = None;
    let mut play_next_path: Option<String> = None;
    let mut fav_modal_path: Option<String> = None;

    static DEBUG_SCROLL: std::sync::OnceLock<Option<f32>> = std::sync::OnceLock::new();
    if let Some(dbg_x) = *DEBUG_SCROLL.get_or_init(|| {
        std::env::var("MUSIC_PLAYER_DEBUG_RAIL_SCROLL").ok().and_then(|s| s.parse::<f32>().ok())
    }) {
        if app.rail_scroll_x == 0.0 && app.rail_scroll_target_x.is_none() && max_scroll > 0.0 {
            app.rail_scroll_x = dbg_x.clamp(0.0, max_scroll);
        }
    }

    // Lock the horizontal rail to EXACTLY `card_h` vertically and measure the real card
    // `[top, bottom]` bounds so edge fades sit 0.0 px flush with the cards (never above, never below).
    let rail_origin = ui.cursor().min;
    let mut cards_y: Option<(f32, f32)> = None;
    let scroll_out = ui
        .allocate_ui_with_layout(
            Vec2::new(avail_w, card_h),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                ui.set_min_size(Vec2::new(avail_w, card_h));
                ui.set_max_size(Vec2::new(avail_w, card_h));
                ui.spacing_mut().item_spacing.y = 0.0;
                egui::ScrollArea::horizontal()
                    .id_salt(("mp-reco-rail", app.rail_mode as u8, app.fav_scope as u8))
                    .auto_shrink([false, true])
                    .max_width(avail_w)
                    .max_height(card_h)
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .horizontal_scroll_offset(app.rail_scroll_x)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = card_gap;
                            for (idx, (path, title, artist, src, is_g, is_l)) in items.iter().enumerate() {
                                let tex = if app.settings.show_art {
                                    src.as_deref().and_then(|s| app.textures.get(&ctx, TexKind::RowThumb, s))
                                } else {
                                    None
                                };
                                let (rect, resp) = ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::click());
                                cards_y.get_or_insert((rect.top(), rect.bottom()));

                                let is_fav = *is_g || *is_l;
                                // Always register the heart hitbox while visible inside the horizontal
                                // clip rect so hovering it never steals `resp.hovered()` on alternating
                                // frames (fixes 60 FPS flicker & missed clicks).
                                let hr = Rect::from_center_size(
                                    Pos2::new(rect.right() - 17.0, rect.center().y),
                                    Vec2::splat(26.0),
                                );
                                let hr_visible = ui.clip_rect().contains(hr.center());
                                let hresp = if hr_visible {
                                    Some(ui.interact(
                                        hr.intersect(ui.clip_rect()),
                                        ui.scope_id().with(("rail-fav", idx, path.as_str())),
                                        Sense::click(),
                                    ))
                                } else {
                                    None
                                };
                                let heart_hov = hresp
                                    .as_ref()
                                    .is_some_and(|r| r.hovered() || r.is_pointer_button_down_on());
                                let card_hov = resp.hovered() || heart_hov;
                                if card_hov {
                                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                                let fill = if card_hov { p.btn_bg_hover } else { p.card_fill() };
                                let bd = if card_hov { p.btn_bd_hover } else { p.border };
                                ui.painter().rect_filled(rect, CornerRadius::same(9), fill);
                                ui.painter().rect_stroke(rect, CornerRadius::same(9), Stroke::new(1.0, bd), StrokeKind::Inside);
                                let arect = Rect::from_min_size(Pos2::new(rect.left() + 7.0, rect.center().y - 20.0), Vec2::splat(40.0));
                                widgets::paint_cover(ui, arect, tex, 6.0, icon::MUSIC_NOTE, p);

                                let show_heart = (is_fav || card_hov) && hr_visible;
                                let h_reserve = if is_fav || card_hov { 30.0 } else { 10.0 };
                                let tx_x = arect.right() + 10.0;
                                let tx_w = (rect.right() - tx_x - h_reserve).max(40.0);
                                widgets::paint_text_elided(ui, Pos2::new(tx_x, rect.center().y - 7.5), Align2::LEFT_CENTER, title, theme::bold(12.0), p.tx1, tx_w);
                                widgets::paint_text_elided(ui, Pos2::new(tx_x, rect.center().y + 8.0), Align2::LEFT_CENTER, artist, FontId::proportional(11.0), p.tx2, tx_w);

                                let mut h_clicked = false;
                                if show_heart {
                                    if heart_hov {
                                        ui.painter().rect_filled(
                                            hr,
                                            CornerRadius::same(6),
                                            with_alpha(if is_fav { p.accent } else { p.tx1 }, 26),
                                        );
                                    }
                                    let h_col = if is_fav {
                                        p.accent2
                                    } else if heart_hov {
                                        p.tx1
                                    } else {
                                        p.tx2
                                    };
                                    widgets::paint_icon_centered(
                                        ui.painter(),
                                        hr.center(),
                                        if is_fav { icon::HEART_FILL } else { icon::HEART },
                                        12.0,
                                        h_col,
                                    );
                                }
                                if let Some(ref hr_resp) = hresp {
                                    if hr_resp.clicked() {
                                        fav_modal_path = Some(path.clone());
                                        h_clicked = true;
                                    }
                                }

                                if resp.clicked() && !h_clicked {
                                    play_path = Some(path.clone());
                                }
                                resp.context_menu(|ui| {
                                    apply_rail_menu(ui, path, is_fav, p, &mut play_path, &mut play_next_path, &mut fav_modal_path);
                                });
                                if let Some(hr_resp) = hresp {
                                    let hr_resp = hr_resp.on_hover_text(if is_fav {
                                        "Manage favorite"
                                    } else {
                                        "Add to favorites"
                                    });
                                    hr_resp.context_menu(|ui| {
                                        apply_rail_menu(ui, path, is_fav, p, &mut play_path, &mut play_next_path, &mut fav_modal_path);
                                    });
                                }
                            }
                        });
                    })
            },
        )
        .inner;

    // Sync offset back if user dragged/swiped the scroll area directly
    if app.rail_scroll_target_x.is_none() {
        app.rail_scroll_x = scroll_out.state.clamped_offset().x.clamp(0.0, max_scroll);
    }

    // Soft left & right GPU edge fades STRICTLY on Quick Picks cards `[top, bottom]` strip
    if app.rail_mode == RailMode::QuickPicks {
        let (cy_top, cy_bot) = cards_y.unwrap_or((rail_origin.y, rail_origin.y + card_h));
        let fade_bounds = Rect::from_min_max(
            Pos2::new(scroll_out.inner_rect.left().max(rail_origin.x), cy_top),
            Pos2::new(scroll_out.inner_rect.right().min(rail_origin.x + avail_w), cy_bot),
        )
        .intersect(ui.clip_rect());
        let fade_painter = ui.painter().with_clip_rect(fade_bounds);
        let fade_w = 32.0f32.min(fade_bounds.width() * 0.14);
        let fade_alpha = if p.has_backdrop {
            (p.panel_fill().a() as f32 * 1.18).round().clamp(110.0, 195.0) as u8
        } else {
            255
        };
        if app.rail_scroll_x > 2.0 {
            let lr = Rect::from_min_max(fade_bounds.min, Pos2::new(fade_bounds.left() + fade_w, fade_bounds.bottom()));
            widgets::paint_horizontal_fade_on(&fade_painter, lr, p.bg1, fade_alpha, false);
        }
        if max_scroll > 2.0 && app.rail_scroll_x < max_scroll - 2.0 {
            let rr = Rect::from_min_max(Pos2::new(fade_bounds.right() - fade_w, fade_bounds.top()), fade_bounds.max);
            widgets::paint_horizontal_fade_on(&fade_painter, rr, p.bg1, fade_alpha, true);
        }
    }

    if let Some(p_str) = play_path {
        app.play_by_path(&ctx, &p_str);
    }
    if let Some(p_str) = play_next_path {
        app.enqueue_play_next(p_str);
    }
    if let Some(p_str) = fav_modal_path {
        app.open_favorite_modal(&p_str);
    }
}

fn apply_rail_menu(
    ui: &mut egui::Ui,
    path: &str,
    is_fav: bool,
    p: &Palette,
    play_path: &mut Option<String>,
    play_next_path: &mut Option<String>,
    fav_modal_path: &mut Option<String>,
) {
    widgets::style_context_menu(ui, 198.0);
    if widgets::menu_item(ui, icon::PLAY, "Play now", p.tx1, p).clicked() {
        *play_path = Some(path.to_string());
        ui.close();
    }
    if widgets::menu_item(ui, icon::QUEUE, "Play next", p.tx1, p).clicked() {
        *play_next_path = Some(path.to_string());
        ui.close();
    }
    let (fi, fl) = if is_fav {
        (icon::HEART_FILL, "Manage favorite…")
    } else {
        (icon::HEART, "Add to favorites…")
    };
    if widgets::menu_item(ui, fi, fl, if is_fav { p.accent2 } else { p.tx1 }, p).clicked() {
        *fav_modal_path = Some(path.to_string());
        ui.close();
    }
}

struct Cols {
    idx_x: f32,
    art_x: f32,
    art_sz: f32,
    title_x: f32,
    title_w: f32,
    album_x: f32,
    album_w: f32,
    fav_x: f32,
    dur_x: f32,
    dur_center_x: f32,
    menu_x: f32,
}

fn compute_columns(rect: Rect, row_h: f32, show_art: bool, show_album: bool, show_dur: bool) -> Cols {
    let idx_w = 36.0;
    let art_sz = (row_h - 14.0).clamp(26.0, 38.0);
    let art_gap = if show_art { art_sz + 12.0 } else { 4.0 };
    // Keep a generous 10 px inner right padding so the `...` button never hugs the row edge
    let right_pad = 10.0;
    let menu_w = 26.0;
    let dur_gap = 12.0;
    let dur_w = if show_dur { 48.0 } else { 0.0 };
    let fav_w = 32.0;
    let menu_x = rect.right() - right_pad - menu_w * 0.5;
    let dur_x = rect.right() - right_pad - menu_w - dur_gap;
    let dur_center_x = dur_x - 16.0;
    let fav_x = if show_dur {
        dur_x - dur_w - fav_w * 0.5
    } else {
        rect.right() - right_pad - menu_w - 8.0 - fav_w * 0.5
    };
    let title_x = rect.left() + idx_w + art_gap;
    let right_end = fav_x - fav_w * 0.5 - 8.0;
    let body_w = (right_end - title_x).max(80.0);
    let col_gap = 18.0;
    let (title_w, album_w, album_x) = if show_album {
        let aw = (body_w * 0.30).clamp(112.0, 260.0);
        let tw = (body_w - aw - col_gap).max(80.0);
        (tw, aw, title_x + tw + col_gap)
    } else {
        (body_w, 0.0, right_end)
    };
    Cols {
        idx_x: rect.left() + idx_w * 0.5,
        art_x: rect.left() + idx_w,
        art_sz,
        title_x,
        title_w,
        album_x,
        album_w,
        fav_x,
        dur_x,
        dur_center_x,
        menu_x,
    }
}

/// Convert a visual insertion gap (`0..=total_rows`) into the destination index after
/// removing `from_vis` from the list. Returns `None` when the drop leaves order unchanged.
pub(crate) fn drag_insert_to_target(
    from_vis: usize,
    target_insert: usize,
    total_rows: usize,
) -> Option<usize> {
    if total_rows < 2 || from_vis >= total_rows {
        return None;
    }
    let ins = target_insert.min(total_rows);
    if ins == from_vis || ins == from_vis + 1 {
        return None;
    }
    if ins < from_vis {
        Some(ins)
    } else {
        Some(ins - 1)
    }
}

enum RowAction {
    TogglePlay,
    PlayVisible(usize),
    PlayNext(String),
    OpenFavorite(String),
    AddToPlaylist(String, String),
    RemoveFromPlaylist(String, String),
    MoveVisible(usize, usize),
    DownloadOnline(String, String, String, Option<String>),
    Reveal(String),
    FindAlt(String),
    ShowLyrics(usize),
    ToggleBlock(String),
    DeleteFile(String, String),
}

#[cfg(test)]
mod tests {
    use super::{drag_insert_to_target, Pos2, Rect, Vec2};

    #[test]
    fn drag_insert_to_target_maps_up_down_and_noop_slots() {
        // [A, B, C, D] (len 4)
        // Moving A (0) below C (gap 3) -> target index 2 ([B, C, A, D])
        assert_eq!(drag_insert_to_target(0, 3, 4), Some(2));
        // Moving A (0) to very end (gap 4) -> target index 3 ([B, C, D, A])
        assert_eq!(drag_insert_to_target(0, 4, 4), Some(3));
        // Moving D (3) above B (gap 1) -> target index 1 ([A, D, B, C])
        assert_eq!(drag_insert_to_target(3, 1, 4), Some(1));
        // Moving D (3) to very top (gap 0) -> target index 0 ([D, A, B, C])
        assert_eq!(drag_insert_to_target(3, 0, 4), Some(0));
        // Dropping on own top or bottom edge is a no-op
        assert_eq!(drag_insert_to_target(1, 1, 4), None);
        assert_eq!(drag_insert_to_target(1, 2, 4), None);
        // Bounds / tiny list guards
        assert_eq!(drag_insert_to_target(0, 0, 1), None);
        assert_eq!(drag_insert_to_target(5, 2, 4), None);
    }

    #[test]
    fn tracklist_columns_keep_dots_inset_and_align_header_with_rows() {
        let hdr = Rect::from_min_size(Pos2::new(220.0, 350.0), Vec2::new(760.0, 26.0));
        let row = Rect::from_min_size(Pos2::new(220.0, 378.0), Vec2::new(760.0, 52.0));
        let hc = super::compute_columns(hdr, 52.0, true, true, true);
        let rc = super::compute_columns(row, 52.0, true, true, true);
        assert_eq!(hc.idx_x, rc.idx_x);
        assert_eq!(hc.title_x, rc.title_x);
        assert_eq!(hc.album_x, rc.album_x);
        assert_eq!(hc.dur_center_x, rc.dur_center_x);
        // 26px `...` button right edge must stay >= 10 px inside the row pill right border
        assert!(rc.menu_x + 13.0 <= row.right() - 10.0);
        // Header clock sits squarely inside the duration text span `[dur_x - 32 .. dur_x]`
        assert!(hc.dur_center_x > rc.dur_x - 32.0 && hc.dur_center_x < rc.dur_x - 4.0);
        assert!(rc.fav_x + 13.0 < rc.dur_x - 32.0);
    }
}
