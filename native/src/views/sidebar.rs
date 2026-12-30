//! Resizable left sidebar displaying user Playlists (cover tile, name, track count,
//! follow indicator, create button, collapse toggle, context menu).

use crate::app::{App, MainView};
use crate::textures::TexKind;
use crate::theme::{self, icon, Palette, with_alpha};
use crate::widgets;
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};

pub fn show(app: &mut App, ui: &mut egui::Ui, p: &Palette) {
    if !app.settings.ui_playlists || app.settings.ui_layout == "focus" {
        return;
    }

    let side_w = if app.settings.hide_pl_names {
        80.0
    } else {
        app.settings.side_w.clamp(170.0, 440.0)
    };
    let cr = CornerRadius::same(p.radius.round() as u8);

    let mut card_rect = Rect::NOTHING;
    let _panel_resp = egui::Panel::left("mp-sidebar")
        .resizable(false)
        .show_separator_line(false)
        .exact_size(side_w + 8.0)
        .frame(egui::Frame::new().fill(Color32::TRANSPARENT).inner_margin(egui::Margin {
            left: 8,
            right: 4,
            top: 8,
            bottom: 8,
        }))
        .show(ui, |ui| {
            let frame_resp = egui::Frame::new()
                .fill(p.panel_fill())
                .stroke(Stroke::new(1.0, p.border))
                .corner_radius(cr)
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    // Header row: collapse caret + "Playlists" + "+" button
                    ui.horizontal(|ui| {
                        let caret = if app.settings.coll_playlists { icon::CHEVRON_RIGHT } else { icon::CHEVRON_DOWN };
                        if app.settings.hide_pl_names {
                            if widgets::icon_btn(ui, icon::PLUS, 28.0, 13.0, false, true, p)
                                .on_hover_text("Create new playlist")
                                .clicked()
                            {
                                app.open_new_playlist_modal();
                            }
                        } else {
                            let hresp = ui
                                .horizontal(|ui| {
                                    widgets::paint_icon_box(ui, caret, 11.0, 14.0, p.tx3);
                                    ui.label(RichText::new("Playlists").font(theme::bold(13.0)).color(p.tx2));
                                })
                                .response
                                .interact(Sense::click());
                            if hresp.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if hresp.clicked() {
                                app.settings.coll_playlists = !app.settings.coll_playlists;
                                app.save_settings_debounced();
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if widgets::icon_btn(ui, icon::PLUS, 26.0, 12.5, false, true, p)
                                    .on_hover_text("Create new playlist")
                                    .clicked()
                                {
                                    app.open_new_playlist_modal();
                                }
                                if app.playlists.len() >= 2
                                    && widgets::icon_btn(ui, icon::LIST, 26.0, 12.5, false, true, p)
                                        .on_hover_text("Combine playlists into a new playlist")
                                        .clicked()
                                {
                                    app.open_merge_playlists_modal();
                                }
                            });
                        }
                    });

                    if app.settings.coll_playlists {
                        return;
                    }
                    ui.add_space(6.0);

                    let mut select_pl: Option<String> = None;
                    let mut play_pl: Option<(String, bool)> = None;
                    let mut rename_pl: Option<String> = None;
                    let mut visual_pl: Option<String> = None;
                    let mut delete_pl: Option<String> = None;
                    let mut check_follow_pl: Option<String> = None;

                    let ctx = ui.ctx().clone();
                    let pl_count = app.playlists.len();
                    if pl_count == 0 {
                        ui.add_space(12.0);
                        ui.label(RichText::new("No playlists yet.").size(12.0).color(p.tx3));
                        ui.add_space(4.0);
                        if widgets::btn(ui, Some(icon::PLUS), "New playlist", 28.0, p).clicked() {
                            app.open_new_playlist_modal();
                        }
                    } else {
                        egui::ScrollArea::vertical()
                            .id_salt("mp-pl-scroll")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 4.0;
                                for idx in 0..pl_count {
                                    let pl_id = app.playlists[idx].id.clone();
                                    let pl_name = app.playlists[idx].name.clone();
                                    let track_n = app.playlists[idx].paths.len();
                                    let is_followed = app.follows.iter().any(|f| f.playlist_id == pl_id && f.enabled);
                                    let cover_src = app.playlist_cover_source(idx);
                                    let tex = if app.settings.show_art {
                                        cover_src.as_deref().and_then(|s| app.textures.get(&ctx, TexKind::RowThumb, s))
                                    } else {
                                        None
                                    };
                                    let active = matches!(&app.view, MainView::Playlist(id) if id == &pl_id);
                                    let row_h = if app.settings.hide_pl_names { 50.0 } else { 52.0 };
                                    let w = ui.available_width();
                                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, row_h), Sense::click());
                                    if resp.hovered() {
                                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                    }
                                    let r_cr = CornerRadius::same(8);
                                    let fill = if active {
                                        with_alpha(p.accent, 38)
                                    } else if resp.hovered() {
                                        p.btn_bg_hover
                                    } else {
                                        Color32::TRANSPARENT
                                    };
                                    if fill != Color32::TRANSPARENT {
                                        ui.painter().rect_filled(rect, r_cr, fill);
                                    }
                                    if active {
                                        ui.painter().rect_stroke(rect, r_cr, Stroke::new(1.0, p.btn_bd_active), StrokeKind::Inside);
                                    }

                                    let art_sz = 38.0;
                                    let art_rect = if app.settings.hide_pl_names {
                                        Rect::from_center_size(rect.center(), Vec2::splat(art_sz))
                                    } else {
                                        Rect::from_min_size(
                                            Pos2::new(rect.left() + 8.0, rect.center().y - art_sz * 0.5),
                                            Vec2::splat(art_sz),
                                        )
                                    };
                                    widgets::paint_cover(ui, art_rect, tex, 6.0, icon::PLAYLIST, p);

                                    if !app.settings.hide_pl_names {
                                        let tx_x = art_rect.right() + 10.0;
                                        let tx_w = (rect.right() - tx_x - 8.0).max(30.0);
                                        widgets::paint_text_elided(
                                            ui,
                                            Pos2::new(tx_x, rect.center().y - 7.5),
                                            Align2::LEFT_CENTER,
                                            &pl_name,
                                            if active { theme::bold(13.0) } else { FontId::proportional(13.0) },
                                            p.tx1,
                                            tx_w,
                                        );
                                        let sub = if is_followed {
                                            format!("{track_n} tracks · Followed")
                                        } else {
                                            format!("{track_n} tracks")
                                        };
                                        widgets::paint_text_elided(
                                            ui,
                                            Pos2::new(tx_x, rect.center().y + 8.5),
                                            Align2::LEFT_CENTER,
                                            &sub,
                                            FontId::proportional(11.0),
                                            if is_followed { theme::blend(p.accent2, p.tx2, 0.35) } else { p.tx2 },
                                            tx_w,
                                        );
                                    }

                                    if resp.clicked() {
                                        select_pl = Some(pl_id.clone());
                                    }
                                    if resp.double_clicked() {
                                        play_pl = Some((pl_id.clone(), false));
                                    }
                                    let tip = format!("{pl_name} ({track_n} tracks)");
                                    let resp = if app.settings.hide_pl_names { resp.on_hover_text(tip) } else { resp };
                                    resp.context_menu(|ui| {
                                        widgets::style_context_menu(ui, 200.0);
                                        if widgets::menu_item(ui, icon::PLAY, "Play", p.tx1, p).clicked() {
                                            play_pl = Some((pl_id.clone(), false));
                                            ui.close();
                                        }
                                        if widgets::menu_item(ui, icon::SHUFFLE, "Shuffle", p.tx1, p).clicked() {
                                            play_pl = Some((pl_id.clone(), true));
                                            ui.close();
                                        }
                                        widgets::menu_separator(ui, p);
                                        if widgets::menu_item(ui, icon::PENCIL, "Rename…", p.tx1, p).clicked() {
                                            rename_pl = Some(pl_id.clone());
                                            ui.close();
                                        }
                                        if widgets::menu_item(ui, icon::PICTURE, "Appearance…", p.tx1, p).clicked() {
                                            visual_pl = Some(pl_id.clone());
                                            ui.close();
                                        }
                                        if is_followed {
                                            if widgets::menu_item(ui, icon::REFRESH, "Check for new tracks", p.tx1, p).clicked() {
                                                check_follow_pl = Some(pl_id.clone());
                                                ui.close();
                                            }
                                        }
                                        widgets::menu_separator(ui, p);
                                        if widgets::menu_item(ui, icon::TRASH, "Delete playlist", p.bad, p).clicked() {
                                            delete_pl = Some(pl_id.clone());
                                            ui.close();
                                        }
                                    });
                                }
                            });
                    }

                    if let Some(id) = select_pl {
                        app.view = MainView::Playlist(id);
                        app.rebuild_visible_tracks();
                    }
                    if let Some((id, shuf)) = play_pl {
                        app.play_playlist(&ctx, &id, shuf);
                    }
                    if let Some(id) = rename_pl {
                        app.open_rename_playlist_modal(&id);
                    }
                    if let Some(id) = visual_pl {
                        app.open_playlist_visual_modal(&id);
                    }
                    if let Some(id) = check_follow_pl {
                        app.check_follow_for_playlist(&ctx, &id);
                    }
                    if let Some(id) = delete_pl {
                        app.ask_delete_playlist(&id);
                    }
                });
            card_rect = frame_resp.response.rect;
        });

    // Drag-resize handle strictly aligned with the rounded panel card's top/bottom edges
    if !app.settings.hide_pl_names && card_rect.height() > 0.0 {
        let gutter_cx = card_rect.right() + 4.0;
        let gutter = Rect::from_min_max(
            Pos2::new(gutter_cx - 4.0, card_rect.top()),
            Pos2::new(gutter_cx + 4.0, card_rect.bottom()),
        );
        let (delta, dbl) = widgets::resize_handle(ui, "side-rs", gutter, p);
        if let Some(dx) = delta {
            app.settings.side_w = (app.settings.side_w + dx).clamp(170.0, 440.0);
            app.save_settings_debounced();
        }
        if dbl {
            app.settings.side_w = 268.0;
            app.save_settings_debounced();
        }
    }
}
