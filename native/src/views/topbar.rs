//! Full-width top navigation bar (`Library`, `Recent`, `Stats`, `YouTube`,
//! `Import`, `Sources` dropdown, right-side `Now Playing` / `Downloads` / `Settings`).
//! Always spans 100% of the window width even when the Now Playing drawer is open.

use crate::app::{App, MainView, Modal};
use crate::models::{folder_display_name, in_folder};
use crate::theme::{self, icon, Palette, with_alpha};
use crate::widgets;
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};

pub fn show(app: &mut App, ui: &mut egui::Ui, p: &Palette) {
    let compact = app.settings.compact_topbar || app.settings.ui_layout == "compact";
    let bar_h = if compact { 40.0 } else { 46.0 };
    let btn_h = if compact { 28.0 } else { 32.0 };
    let show_labels = match app.settings.icon_only.as_str() {
        "always" => false,
        "never" => true,
        _ => ui.available_width() >= 760.0,
    };

    let mut sources_anchor: Option<Rect> = None;

    egui::Panel::top("mp-top-nav")
        .resizable(false)
        .show_separator_line(false)
        .exact_size(bar_h)
        .frame(
            egui::Frame::new()
                .fill(p.chrome_fill())
                .stroke(Stroke::new(1.0, p.border))
                .inner_margin(egui::Margin::symmetric(10, ((bar_h - btn_h) * 0.5).round() as i8)),
        )
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;

                // Subtle brand mark
                let is_lib = matches!(app.view, MainView::Library | MainView::Source(_) | MainView::Playlist(_));
                if widgets::nav_item(ui, icon::DISC, "Library", is_lib && matches!(app.view, MainView::Library), show_labels, btn_h, p)
                    .on_hover_text("All library tracks")
                    .clicked()
                {
                    app.view = MainView::Library;
                    app.sources_open = false;
                    app.rebuild_visible_tracks();
                }

                if app.settings.ui_nav_history {
                    if widgets::nav_item(ui, icon::HISTORY, "Recent", matches!(app.view, MainView::History), show_labels, btn_h, p)
                        .on_hover_text("Recently played tracks")
                        .clicked()
                    {
                        app.view = MainView::History;
                        app.sources_open = false;
                    }
                }

                if app.settings.ui_nav_stats {
                    if widgets::nav_item(ui, icon::STATS, "Stats", matches!(app.view, MainView::Stats), show_labels, btn_h, p)
                        .on_hover_text("Listening statistics")
                        .clicked()
                    {
                        app.view = MainView::Stats;
                        app.sources_open = false;
                        app.refresh_stats_cache();
                    }
                }

                if app.settings.ui_nav_yt_feed && app.settings.yt_feed_enabled {
                    let active_yt = matches!(app.view, MainView::YouTubeFeed | MainView::YouTubeSearch | MainView::YouTubeChannel);
                    if widgets::nav_item(ui, icon::GLOBE, "YouTube", active_yt, show_labels, btn_h, p)
                        .on_hover_text("YouTube feed & search")
                        .clicked()
                    {
                        app.view = MainView::YouTubeFeed;
                        app.sources_open = false;
                        app.ensure_yt_feed_loaded(ui.ctx());
                    }
                }

                if app.settings.ui_import_btn {
                    let active_imp = matches!(app.modal, Some(Modal::Import(_)));
                    if widgets::nav_item(ui, icon::UPLOAD, "Import", active_imp, show_labels, btn_h, p)
                        .on_hover_text("Import a song or playlist (YouTube / Spotify / URL)")
                        .clicked()
                    {
                        app.sources_open = false;
                        app.open_import_modal("");
                    }
                }

                if app.settings.ui_sources {
                    let active_src = app.sources_open || matches!(app.view, MainView::Source(_));
                    let resp = widgets::nav_item(ui, icon::FOLDER, "Sources", active_src, show_labels, btn_h, p)
                        .on_hover_text("Music source folders");
                    sources_anchor = Some(resp.rect);
                    if resp.clicked() {
                        app.sources_open = !app.sources_open;
                    }
                }

                // Right-aligned utilities: Settings, Now Playing drawer toggle, Downloads indicator
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;

                    let set_open = matches!(app.modal, Some(Modal::Settings));
                    if widgets::nav_item(ui, icon::SETTINGS, "Settings", set_open, show_labels, btn_h, p)
                        .on_hover_text("Settings")
                        .clicked()
                    {
                        app.sources_open = false;
                        app.open_settings_modal(ui.ctx());
                    }

                    if widgets::icon_btn(ui, icon::QUEUE, btn_h, 14.5, app.settings.ui_np_open, false, p)
                        .on_hover_text("Toggle Now Playing & Up next panel")
                        .clicked()
                    {
                        app.settings.ui_np_open = !app.settings.ui_np_open;
                        app.save_settings_debounced();
                    }

                    let (dl_active, dl_total) = app.download_counts();
                    if dl_total > 0 || app.dl_drawer_open {
                        let lbl = if dl_active > 0 { format!("{dl_active}") } else { format!("{dl_total}") };
                        if widgets::btn_active(ui, Some(icon::DOWNLOAD), &lbl, btn_h, app.dl_drawer_open, p)
                            .on_hover_text("Toggle Downloads drawer")
                            .clicked()
                        {
                            app.dl_drawer_open = !app.dl_drawer_open;
                        }
                    }

                    if app.scanning {
                        widgets::badge(ui, "Scanning…", p.accent2, p);
                    }
                });
            });
        });

    // Anchored Sources dropdown popup (supports click-outside dismiss, case-insensitive folder filter!)
    if app.sources_open {
        if let Some(anchor) = sources_anchor {
            show_sources_dropdown(app, ui.ctx(), anchor, p);
        } else {
            app.sources_open = false;
        }
    }
}

fn show_sources_dropdown(app: &mut App, ctx: &egui::Context, anchor: Rect, p: &Palette) {
    let screen = ctx.content_rect();
    let drop_w = 300.0f32.min(screen.width() - 20.0);
    let x = anchor.left().min(screen.right() - drop_w - 10.0).max(10.0);
    let y = anchor.bottom() + 6.0;

    let mut close_now = false;
    let mut select_all = false;
    let mut select_folder: Option<String> = None;
    let mut remove_folder: Option<String> = None;
    let mut do_rescan = false;
    let mut do_pick = false;
    let mut do_manual = false;

    // Single `Order::Foreground` Area: prevents egui from click-raising a separate
    // dismiss layer permanently above the dropdown card on subsequent opens.
    let area_resp = egui::Area::new(egui::Id::unique("src-drop-card"))
        .order(egui::Order::Foreground)
        .fixed_pos(Pos2::new(x, y))
        .show(ctx, |ui| {
            let _no_shadow = widgets::suppress_text_shadow();
            let opaque_bg = Color32::from_rgb(p.bg1.r(), p.bg1.g(), p.bg1.b());
            egui::Frame::new()
                .fill(opaque_bg)
                .stroke(Stroke::new(1.0, p.border_strong))
                .corner_radius(CornerRadius::same(11))
                .inner_margin(egui::Margin::same(12))
                .shadow(egui::epaint::Shadow {
                    offset: [0, 10],
                    blur: 24,
                    spread: 0,
                    color: Color32::from_black_alpha(130),
                })
                .show(ui, |ui| {
                    ui.set_width(drop_w - 24.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Sources").font(theme::bold(13.5)).color(p.tx1));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if widgets::icon_btn(ui, icon::REFRESH, 26.0, 13.0, false, true, p)
                                .on_hover_text("Rescan all source folders")
                                .clicked()
                            {
                                do_rescan = true;
                                close_now = true;
                            }
                        });
                    });

                    if app.settings.ui_src_buttons {
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if widgets::btn_primary(ui, Some(icon::FOLDER), "Add folder…", 30.0, p).clicked() {
                                do_pick = true;
                                close_now = true;
                            }
                            if widgets::btn(ui, Some(icon::PENCIL), "Manual path", 30.0, p).clicked() {
                                do_manual = true;
                                close_now = true;
                            }
                        });
                    }

                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(4.0);

                    // "All sources" entry
                    let all_active = matches!(app.view, MainView::Library);
                    let total_tracks = app.tracks.len();
                    if source_row(ui, icon::DISC, "All sources", &format!("{total_tracks}"), None, all_active, p).0 {
                        select_all = true;
                        close_now = true;
                    }

                    let online_count = app.tracks.iter().filter(|t| t.is_online()).count();
                    if online_count > 0 {
                        let on_active = matches!(&app.view, MainView::Source(s) if s == "yt:");
                        if source_row(ui, icon::GLOBE, "Online streams (YouTube)", &format!("{online_count}"), None, on_active, p).0 {
                            select_folder = Some("yt:".into());
                            close_now = true;
                        }
                    }

                    let max_list_h = (screen.bottom() - y - 165.0).clamp(80.0, 280.0);
                    let folder_list_h = ((app.folders.len() as f32) * 42.0 + 8.0).clamp(44.0, max_list_h);
                    egui::ScrollArea::vertical().min_scrolled_height(folder_list_h).max_height(max_list_h).show(ui, |ui| {
                        for folder in &app.folders {
                            let count = app.tracks.iter().filter(|t| in_folder(&t.path, folder)).count();
                            let active = matches!(&app.view, MainView::Source(s) if s.eq_ignore_ascii_case(folder));
                            let title = folder_display_name(folder);
                            let (clicked, removed) = source_row(
                                ui,
                                icon::FOLDER,
                                &title,
                                &format!("{count}"),
                                Some(folder.as_str()),
                                active,
                                p,
                            );
                            if clicked {
                                select_folder = Some(folder.clone());
                                close_now = true;
                            }
                            if removed {
                                remove_folder = Some(folder.clone());
                            }
                        }
                        if app.folders.is_empty() {
                            ui.add_space(6.0);
                            ui.label(RichText::new("No folders added yet.").size(12.0).color(p.tx3));
                        }
                    });
                });
        });

    // Click-outside dismiss without a separate competing Foreground Area
    if ctx.input(|i| i.pointer.any_pressed()) {
        if let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) {
            if !area_resp.response.rect.contains(pos) && !anchor.contains(pos) {
                close_now = true;
            }
        }
    }

    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        close_now = true;
    }
    if select_all {
        app.view = MainView::Library;
        app.rebuild_visible_tracks();
    }
    if let Some(f) = select_folder {
        app.view = MainView::Source(f);
        app.rebuild_visible_tracks();
    }
    if let Some(f) = remove_folder {
        app.ask_remove_source(f);
        close_now = true;
    }
    if do_rescan {
        app.rescan_all_sources(ctx);
    }
    if do_pick {
        app.pick_and_add_source_folder(ctx);
    }
    if do_manual {
        app.open_manual_source_modal();
    }
    if close_now {
        app.sources_open = false;
    }
}

fn source_row(
    ui: &mut egui::Ui,
    ico: &str,
    label: &str,
    count: &str,
    full_path: Option<&str>,
    active: bool,
    p: &Palette,
) -> (bool, bool) {
    let w = ui.available_width();
    let h = if full_path.is_some() { 38.0 } else { 32.0 };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    let mut removed = false;
    let rm_rect = Rect::from_center_size(Pos2::new(rect.right() - 14.0, rect.center().y), Vec2::splat(20.0));
    let rm_resp = full_path.map(|_| ui.interact(rm_rect, resp.id.with("rm"), Sense::click()));
    let rm_hov = rm_resp.as_ref().is_some_and(|r| r.hovered() || r.is_pointer_button_down_on());
    let row_hov = resp.hovered() || rm_hov;
    let show_rm = full_path.is_some() && row_hov;
    if let Some(rr) = rm_resp {
        if rr.clicked() {
            removed = true;
        }
    }

    let cr = CornerRadius::same(7);
    let fill = if active {
        with_alpha(p.accent, 38)
    } else if row_hov {
        p.btn_bg_hover
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, cr, fill);
    }
    if active {
        ui.painter().rect_stroke(rect, cr, Stroke::new(1.0, p.btn_bd_active), StrokeKind::Inside);
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    widgets::paint_icon_centered(
        ui.painter(),
        Pos2::new(rect.left() + 14.0, rect.center().y),
        ico,
        13.5,
        if active { p.accent2 } else { p.tx2 },
    );

    let title_y = if full_path.is_some() { rect.top() + 12.0 } else { rect.center().y };
    ui.painter().text(
        Pos2::new(rect.left() + 28.0, title_y),
        egui::Align2::LEFT_CENTER,
        widgets::truncate(label, 26),
        if active { theme::bold(12.5) } else { egui::FontId::proportional(12.5) },
        p.tx1,
    );
    if let Some(fp) = full_path {
        ui.painter().text(
            Pos2::new(rect.left() + 28.0, rect.bottom() - 10.0),
            egui::Align2::LEFT_CENTER,
            widgets::truncate(fp, 32),
            egui::FontId::proportional(10.8),
            p.tx2,
        );
    }

    let right_x = if show_rm { rect.right() - 28.0 } else { rect.right() - 10.0 };
    ui.painter().text(
        Pos2::new(right_x, rect.center().y),
        egui::Align2::RIGHT_CENTER,
        count,
        egui::FontId::proportional(11.0),
        p.tx3,
    );
    if show_rm {
        widgets::paint_icon_centered(
            ui.painter(),
            rm_rect.center(),
            icon::CLOSE,
            10.5,
            p.bad,
        );
    }
    let clicked = resp.clicked() && !removed;
    (clicked, removed)
}
