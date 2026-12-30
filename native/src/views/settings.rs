//! Multi-tab Settings modal preserving every Music Player setting category:
//! Interface, Appearance, Playback & RPC, Lyrics & Sources, APIs & Cookies,
//! Dependencies (with Smart App Control `Blocked` badge + native rustypipe status),
//! Disk & LAN Share, Backup, System & Updates (with explicit live status!).

use crate::app::{App, SettingsTab};
use crate::models::{format_bytes, format_relative_ts, now_millis};
use crate::sync::SyncMode;
use crate::theme::{self, icon, ACCENT_PRESETS, FONT_PRESETS, Palette, THEME_PRESETS, with_alpha};
use crate::updater::{UpdatePhase, APP_VERSION};
use crate::widgets;
use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke, Vec2};

const TABS: &[(SettingsTab, &str, &str)] = &[
    (SettingsTab::Interface, icon::SLIDERS, "Interface"),
    (SettingsTab::Appearance, icon::PALETTE, "Appearance"),
    (SettingsTab::Playback, icon::MUSIC, "Playback & RPC"),
    (SettingsTab::LyricsSources, icon::LYRICS, "Lyrics & Sources"),
    (SettingsTab::Apis, icon::KEY, "APIs & Cookies"),
    (SettingsTab::Dependencies, icon::PACKAGE, "Dependencies"),
    (SettingsTab::Disk, icon::DRIVE, "Disk & Share"),
    (SettingsTab::Backup, icon::SAVE, "Backup"),
    (SettingsTab::CloudSync, icon::CLOUD, "Cloud & GitHub"),
    (SettingsTab::System, icon::POWER, "System & Updates"),
];

pub fn show(app: &mut App, ctx: &egui::Context, p: &Palette) {
    let close = widgets::modal_frame(
        ctx,
        "settings-modal",
        "Settings",
        Vec2::new(820.0, 580.0),
        p,
        |ui| {
            let full = ui.available_size();
            let nav_w = 186.0f32.min(full.x * 0.30);
            let mut dirty = false;

            ui.horizontal_top(|ui| {
                // Left navigation rail (scrollable on small windows / high UI zoom)
                ui.allocate_ui_with_layout(
                    Vec2::new(nav_w, full.y),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("mp-set-nav")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 3.0;
                                for &(tab, ico, label) in TABS {
                                    let active = app.settings_tab == tab;
                                    let w = nav_w - 8.0;
                                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 33.0), egui::Sense::click());
                                    if resp.hovered() {
                                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                    }
                                    let cr = CornerRadius::same(8);
                                    if active {
                                        ui.painter().rect_filled(rect, cr, with_alpha(p.accent, 38));
                                        ui.painter().rect_stroke(rect, cr, Stroke::new(1.0, p.btn_bd_active), egui::StrokeKind::Inside);
                                    } else if resp.hovered() {
                                        ui.painter().rect_filled(rect, cr, p.btn_bg_hover);
                                    }
                                    widgets::paint_icon_centered(
                                        ui.painter(),
                                        egui::Pos2::new(rect.left() + 17.0, rect.center().y),
                                        ico,
                                        13.5,
                                        if active { p.accent2 } else { p.tx2 },
                                    );
                                    widgets::paint_text_elided(
                                        ui,
                                        egui::Pos2::new(rect.left() + 33.0, rect.center().y),
                                        egui::Align2::LEFT_CENTER,
                                        label,
                                        if active { theme::bold(12.5) } else { egui::FontId::proportional(12.5) },
                                        if active { p.tx1 } else { p.tx2 },
                                        (w - 40.0).max(40.0),
                                    );
                                    if resp.clicked() {
                                        app.settings_tab = tab;
                                        if tab == SettingsTab::Dependencies && app.dep_report.is_none() && !app.dep_loading {
                                            app.refresh_dependencies(ctx);
                                        }
                                        if tab == SettingsTab::System {
                                            app.refresh_diagnostics();
                                        }
                                        if tab == SettingsTab::Disk {
                                            app.refresh_folder_sizes(ctx);
                                        }
                                        if tab == SettingsTab::Backup {
                                            app.refresh_backup_info();
                                        }
                                        if tab == SettingsTab::CloudSync {
                                            app.refresh_cloud_info();
                                        }
                                    }
                                }
                            });
                    },
                );

                // Vertical divider
                let sep_x = ui.cursor().left();
                let sep_top = ui.cursor().top();
                ui.painter().line_segment(
                    [egui::Pos2::new(sep_x, sep_top), egui::Pos2::new(sep_x, sep_top + full.y)],
                    Stroke::new(1.0, p.border),
                );
                ui.add_space(12.0);

                // Right scrollable pane
                let pane_w = (full.x - nav_w - 20.0).max(240.0);
                ui.allocate_ui_with_layout(
                    Vec2::new(pane_w, full.y),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt(("mp-set-pane", app.settings_tab as u8))
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.set_width((pane_w - 14.0).max(200.0));
                                match app.settings_tab {
                                    SettingsTab::Interface => dirty |= tab_interface(app, ui, p),
                                    SettingsTab::Appearance => dirty |= tab_appearance(app, ctx, ui, p),
                                    SettingsTab::Playback => dirty |= tab_playback(app, ctx, ui, p),
                                    SettingsTab::LyricsSources => dirty |= tab_lyrics_sources(app, ui, p),
                                    SettingsTab::Apis => dirty |= tab_apis(app, ctx, ui, p),
                                    SettingsTab::Dependencies => dirty |= tab_dependencies(app, ctx, ui, p),
                                    SettingsTab::Disk => dirty |= tab_disk(app, ctx, ui, p),
                                    SettingsTab::Backup => tab_backup(app, ctx, ui, p),
                                    SettingsTab::CloudSync => dirty |= tab_cloud_sync(app, ctx, ui, p),
                                    SettingsTab::System => dirty |= tab_system(app, ctx, ui, p),
                                }
                                ui.add_space(16.0);
                            });
                    },
                );
            });

            if dirty {
                app.apply_settings_effects(ctx);
                app.save_settings_debounced();
            }
        },
    );
    if close {
        app.modal = None;
    }
}

fn section_title(ui: &mut egui::Ui, text: &str, p: &Palette) {
    ui.add_space(6.0);
    ui.label(RichText::new(text).font(theme::bold(14.0)).color(p.tx1));
    ui.add_space(2.0);
    ui.separator();
    ui.add_space(4.0);
}

fn tab_interface(app: &mut App, ui: &mut egui::Ui, p: &Palette) -> bool {
    let mut d = false;
    section_title(ui, "Layout & density", p);

    widgets::setting_row(ui, "Layout preset", Some("Balanced, focus (hides sidebar), or compact"), p, |ui| {
        egui::ComboBox::from_id_salt("set-layout")
            .selected_text(&app.settings.ui_layout)
            .width(150.0)
            .show_ui(ui, |ui| {
                for v in ["balanced", "focus", "compact"] {
                    if ui.selectable_label(app.settings.ui_layout == v, v).clicked() {
                        app.settings.ui_layout = v.into();
                        d = true;
                    }
                }
            });
    });

    widgets::setting_row(ui, "Track click action", Some("Start playing on single or double click"), p, |ui| {
        egui::ComboBox::from_id_salt("set-click")
            .selected_text(&app.settings.track_click)
            .width(150.0)
            .show_ui(ui, |ui| {
                for (v, lbl) in [("single", "Single click"), ("double", "Double click")] {
                    if ui.selectable_label(app.settings.track_click == v, lbl).clicked() {
                        app.settings.track_click = v.into();
                        d = true;
                    }
                }
            });
    });

    widgets::setting_row(ui, "UI zoom", Some("Scales interface crispness (75%–150%)"), p, |ui| {
        ui.label(RichText::new(format!("{}%", app.settings.ui_scale)).size(12.0).color(p.tx2));
        let mut sc = app.settings.ui_scale as f32;
        if widgets::sleek_slider(ui, "set-scale", &mut sc, 75.0, 150.0, 140.0, 11.0, p).0 {
            app.settings.ui_scale = (sc / 5.0).round() as u16 * 5;
            d = true;
        }
    });

    widgets::setting_row(ui, "Compact rows", None, p, |ui| { d |= widgets::toggle(ui, &mut app.settings.compact_rows, p); });
    widgets::setting_row(ui, "Compact top bar", None, p, |ui| { d |= widgets::toggle(ui, &mut app.settings.compact_topbar, p); });
    widgets::setting_row(ui, "Hide playlist names in sidebar", Some("Show compact cover tiles only"), p, |ui| { d |= widgets::toggle(ui, &mut app.settings.hide_pl_names, p); });
    widgets::setting_row(ui, "Show Quick picks rail", None, p, |ui| { d |= widgets::toggle(ui, &mut app.settings.reco_enabled, p); });

    widgets::setting_row(ui, "Top bar button labels", None, p, |ui| {
        egui::ComboBox::from_id_salt("set-icon-only")
            .selected_text(&app.settings.icon_only)
            .width(150.0)
            .show_ui(ui, |ui| {
                for (v, lbl) in [("auto", "Auto"), ("never", "Always show"), ("always", "Icons only")] {
                    if ui.selectable_label(app.settings.icon_only == v, lbl).clicked() {
                        app.settings.icon_only = v.into();
                        d = true;
                    }
                }
            });
    });

    section_title(ui, "Visible sections & columns", p);
    widgets::setting_row(ui, "Sources menu", None, p, |ui| { d |= widgets::toggle(ui, &mut app.settings.ui_sources, p); });
    widgets::setting_row(ui, "Add folder buttons in Sources", None, p, |ui| { d |= widgets::toggle(ui, &mut app.settings.ui_src_buttons, p); });
    widgets::setting_row(ui, "Playlists sidebar", None, p, |ui| { d |= widgets::toggle(ui, &mut app.settings.ui_playlists, p); });
    widgets::setting_row(ui, "Import button", None, p, |ui| { d |= widgets::toggle(ui, &mut app.settings.ui_import_btn, p); });
    widgets::setting_row(ui, "Sort selector", None, p, |ui| { d |= widgets::toggle(ui, &mut app.settings.ui_sort_sel, p); });
    widgets::setting_row(ui, "Recent tab", None, p, |ui| { d |= widgets::toggle(ui, &mut app.settings.ui_nav_history, p); });
    widgets::setting_row(ui, "Stats tab", None, p, |ui| { d |= widgets::toggle(ui, &mut app.settings.ui_nav_stats, p); });
    widgets::setting_row(ui, "YouTube tab", None, p, |ui| { d |= widgets::toggle(ui, &mut app.settings.ui_nav_yt_feed, p); });
    widgets::setting_row(ui, "Album column", None, p, |ui| { d |= widgets::toggle(ui, &mut app.settings.col_album, p); });
    widgets::setting_row(ui, "Duration column", None, p, |ui| { d |= widgets::toggle(ui, &mut app.settings.col_dur, p); });
    widgets::setting_row(ui, "Reset panel widths", Some("Sidebar 268 px · Now Playing 330 px"), p, |ui| {
        if widgets::btn(ui, Some(icon::UNDO), "Reset", 28.0, p).clicked() {
            app.settings.side_w = 268.0;
            app.settings.np_w = 330.0;
            d = true;
        }
    });
    d
}

fn tab_appearance(app: &mut App, _ctx: &egui::Context, ui: &mut egui::Ui, p: &Palette) -> bool {
    let mut d = false;
    section_title(ui, "Theme & accent", p);

    widgets::setting_row(ui, "Base theme", None, p, |ui| {
        let cur = THEME_PRESETS.iter().find(|(k, _)| *k == app.settings.theme).map(|(_, l)| *l).unwrap_or("Dark");
        egui::ComboBox::from_id_salt("set-theme")
            .selected_text(cur)
            .width(160.0)
            .show_ui(ui, |ui| {
                for &(k, l) in THEME_PRESETS {
                    if ui.selectable_label(app.settings.theme == k, l).clicked() {
                        app.settings.theme = k.into();
                        d = true;
                    }
                }
            });
    });

    if app.settings.theme == "custom" {
        widgets::setting_row(ui, "Custom colors (BG / Panel / Text)", None, p, |ui| {
            let mut ct = theme::parse_hex(&app.settings.custom_text).unwrap_or(p.tx1);
            if ui.color_edit_button_srgba(&mut ct).changed() { app.settings.custom_text = theme::to_hex(ct); d = true; }
            let mut cp = theme::parse_hex(&app.settings.custom_panel).unwrap_or(p.bg1);
            if ui.color_edit_button_srgba(&mut cp).changed() { app.settings.custom_panel = theme::to_hex(cp); d = true; }
            let mut cb = theme::parse_hex(&app.settings.custom_bg).unwrap_or(p.bg0);
            if ui.color_edit_button_srgba(&mut cb).changed() { app.settings.custom_bg = theme::to_hex(cb); d = true; }
        });
    }

    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Accent:").size(12.5).color(p.tx2));
        ui.add_space(6.0);
        for &(key, name, a, _) in ACCENT_PRESETS {
            let col = theme::hex(a);
            let sel = app.settings.accent == key;
            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(24.0), egui::Sense::click());
            if resp.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
            ui.painter().circle_filled(rect.center(), 9.0, col);
            if sel {
                ui.painter().circle_stroke(rect.center(), 11.5, Stroke::new(2.0, p.tx1));
            }
            if resp.on_hover_text(name).clicked() {
                app.settings.accent = key.into();
                d = true;
            }
        }
        let mut ca = theme::parse_hex(&app.settings.custom_accent_a).unwrap_or(p.accent);
        if ui.color_edit_button_srgba(&mut ca).on_hover_text("Custom accent").changed() {
            app.settings.custom_accent_a = theme::to_hex(ca);
            app.settings.custom_accent_b = theme::to_hex(theme::blend(ca, Color32::WHITE, 0.24));
            app.settings.accent = "custom".into();
            d = true;
        }
    });
    ui.add_space(8.0);

    widgets::setting_row(ui, "Font family", Some("Embedded typography applied across the entire app (+ JetBrains Mono timers)"), p, |ui| {
        let cur = FONT_PRESETS
            .iter()
            .find(|(k, _)| *k == app.settings.font_family)
            .map(|(_, l)| *l)
            .unwrap_or("Plus Jakarta Sans (default)");
        egui::ComboBox::from_id_salt("set-font-family")
            .selected_text(cur)
            .width(210.0)
            .show_ui(ui, |ui| {
                for &(k, l) in FONT_PRESETS {
                    if ui.selectable_label(app.settings.font_family == k, l).clicked() {
                        app.settings.font_family = k.into();
                        d = true;
                    }
                }
            });
    });

    ui.add_space(4.0);
    section_title(ui, "Dynamic artwork & background (0% live GPU blur)", p);
    widgets::setting_row(
        ui,
        "Dynamic artwork theme",
        Some("Derives wallpaper & WCAG-checked colors from Now Playing cover"),
        p,
        |ui| {
            if widgets::toggle(ui, &mut app.settings.artwork_theme, p) {
                d = true;
                app.recompute_dynamic_palette();
            }
        },
    );

    widgets::setting_row(ui, "Custom wallpaper", Some("Pre-blurred once on CPU for zero per-frame GPU cost"), p, |ui| {
        if !app.settings.bg_image.is_empty() && widgets::btn(ui, Some(icon::CLOSE), "Clear", 28.0, p).clicked() {
            app.settings.bg_image.clear();
            d = true;
        }
        if widgets::btn(ui, Some(icon::PICTURE), "Choose image…", 28.0, p).clicked() {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Images", &["png", "jpg", "jpeg", "webp", "bmp"])
                .pick_file()
            {
                app.settings.bg_image = path.to_string_lossy().to_string();
                d = true;
            }
        }
    });

    widgets::setting_row(ui, "Background blur", None, p, |ui| {
        ui.label(RichText::new(format!("{} px", app.settings.bg_blur)).size(12.0).color(p.tx2));
        let mut v = app.settings.bg_blur as f32;
        if widgets::sleek_slider(ui, "set-blur", &mut v, 0.0, 40.0, 140.0, 11.0, p).0 {
            app.settings.bg_blur = v.round() as u16;
            d = true;
        }
    });

    widgets::setting_row(ui, "Background dim", None, p, |ui| {
        ui.label(RichText::new(format!("{}%", app.settings.bg_dim)).size(12.0).color(p.tx2));
        let mut v = app.settings.bg_dim as f32;
        if widgets::sleek_slider(ui, "set-dim", &mut v, 0.0, 85.0, 140.0, 11.0, p).0 {
            app.settings.bg_dim = v.round() as u16;
            d = true;
        }
    });

    widgets::setting_row(ui, "Panel opacity", None, p, |ui| {
        ui.label(RichText::new(format!("{}%", app.settings.panel_alpha)).size(12.0).color(p.tx2));
        let mut v = app.settings.panel_alpha as f32;
        if widgets::sleek_slider(ui, "set-alpha", &mut v, 35.0, 100.0, 140.0, 11.0, p).0 {
            app.settings.panel_alpha = v.round() as u16;
            d = true;
        }
    });

    widgets::setting_row(ui, "Text contrast mode", None, p, |ui| {
        egui::ComboBox::from_id_salt("set-bgtxt")
            .selected_text(&app.settings.bg_text_mode)
            .width(130.0)
            .show_ui(ui, |ui| {
                for v in ["auto", "light", "dark"] {
                    if ui.selectable_label(app.settings.bg_text_mode == v, v).clicked() {
                        app.settings.bg_text_mode = v.into();
                        app.recompute_dynamic_palette();
                        d = true;
                    }
                }
            });
    });

    widgets::setting_row(ui, "Corner radius", None, p, |ui| {
        ui.label(RichText::new(format!("{} px", app.settings.radius)).size(12.0).color(p.tx2));
        let mut v = app.settings.radius as f32;
        if widgets::sleek_slider(ui, "set-rad", &mut v, 0.0, 20.0, 140.0, 11.0, p).0 {
            app.settings.radius = v.round() as u16;
            d = true;
        }
    });

    widgets::setting_row(ui, "Show cover art thumbnails", None, p, |ui| { d |= widgets::toggle(ui, &mut app.settings.show_art, p); });
    widgets::setting_row(ui, "Smooth palette transitions", None, p, |ui| { d |= widgets::toggle(ui, &mut app.settings.animations, p); });
    d
}

fn tab_playback(app: &mut App, ctx: &egui::Context, ui: &mut egui::Ui, p: &Palette) -> bool {
    let mut d = false;
    section_title(ui, "Audio & queue", p);
    widgets::setting_row(ui, "Normalize loudness (ReplayGain + AGC)", None, p, |ui| {
        if widgets::toggle(ui, &mut app.settings.normalize_default, p) {
            app.audio.set_agc(app.settings.normalize_default);
            d = true;
        }
    });
    widgets::setting_row(ui, "Preload next track (gapless)", None, p, |ui| { d |= widgets::toggle(ui, &mut app.settings.preload_next, p); });
    widgets::setting_row(ui, "Continue with library at end of queue", None, p, |ui| { d |= widgets::toggle(ui, &mut app.settings.continue_with_library, p); });
    widgets::setting_row(ui, "Resume last track on launch", None, p, |ui| { d |= widgets::toggle(ui, &mut app.settings.resume_playback, p); });
    widgets::setting_row(
        ui,
        if cfg!(target_os = "windows") {
            "Windows notification on track change"
        } else {
            "Desktop notification on track change"
        },
        Some("Shown after 5 s of active playback"),
        p,
        |ui| { d |= widgets::toggle(ui, &mut app.settings.notify_on_change, p); },
    );
    widgets::setting_row(ui, "Prefer local file when online track is downloaded", None, p, |ui| { d |= widgets::toggle(ui, &mut app.settings.prefer_local, p); });

    section_title(ui, "Player bar controls", p);
    widgets::setting_row(ui, "Show Shuffle button", None, p, |ui| { d |= widgets::toggle(ui, &mut app.settings.ui_player_shuffle, p); });
    widgets::setting_row(ui, "Show Repeat button", None, p, |ui| { d |= widgets::toggle(ui, &mut app.settings.ui_player_repeat, p); });
    widgets::setting_row(ui, "Show Volume control", None, p, |ui| { d |= widgets::toggle(ui, &mut app.settings.ui_player_volume, p); });
    widgets::setting_row(ui, "Show Seek progress bar", None, p, |ui| { d |= widgets::toggle(ui, &mut app.settings.ui_player_progress, p); });
    widgets::setting_row(ui, "Show Current track info", None, p, |ui| { d |= widgets::toggle(ui, &mut app.settings.ui_player_now, p); });

    section_title(ui, "Discord Rich Presence", p);
    widgets::setting_row(
        ui,
        "Enable Discord Rich Presence",
        Some(if cfg!(target_os = "windows") {
            "Direct named-pipe IPC (Discord / PTB / Canary)"
        } else {
            "Direct Unix-socket IPC (Discord / PTB / Canary / Flatpak)"
        }),
        p,
        |ui| {
        if widgets::toggle(ui, &mut app.settings.rpc_enabled, p) {
            d = true;
            app.sync_discord_rpc();
        }
    });
    widgets::setting_row(ui, "Discord Client ID", None, p, |ui| {
        let (r, _) = widgets::text_input(ui, "rpc-cid", &mut app.settings.rpc_client_id, "Application ID", 200.0, 30.0, None, false, p);
        if r.changed() { d = true; }
    });
    widgets::setting_row(ui, "Target Discord client", None, p, |ui| {
        egui::ComboBox::from_id_salt("set-rpctgt")
            .selected_text(&app.settings.rpc_target)
            .width(130.0)
            .show_ui(ui, |ui| {
                for v in ["auto", "discord", "ptb", "canary", "all"] {
                    if ui.selectable_label(app.settings.rpc_target == v, v).clicked() {
                        app.settings.rpc_target = v.into();
                        d = true;
                    }
                }
            });
    });
    if widgets::btn(ui, Some(icon::REFRESH), "Detect Discord clients", 28.0, p).clicked() {
        app.probe_discord_clients(ctx);
    }
    if !app.rpc_status_text.is_empty() {
        ui.label(RichText::new(&app.rpc_status_text).size(11.5).color(p.tx2));
    }
    d
}

fn tab_lyrics_sources(app: &mut App, ui: &mut egui::Ui, p: &Palette) -> bool {
    let mut d = false;
    section_title(ui, "Lyrics & captions", p);
    widgets::setting_row(ui, "Auto-fetch lyrics on track start", None, p, |ui| { d |= widgets::toggle(ui, &mut app.settings.auto_lyrics, p); });
    widgets::setting_row(ui, "Use LRCLIB synchronized lyrics", None, p, |ui| { d |= widgets::toggle(ui, &mut app.settings.lyrics_lrclib, p); });
    widgets::setting_row(ui, "Use YouTube captions", None, p, |ui| { d |= widgets::toggle(ui, &mut app.settings.lyrics_youtube_captions, p); });
    widgets::setting_row(ui, "Cache .lrc files locally", None, p, |ui| { d |= widgets::toggle(ui, &mut app.settings.lyrics_save_local, p); });
    widgets::setting_row(ui, "Language mode", None, p, |ui| {
        egui::ComboBox::from_id_salt("set-lyrm")
            .selected_text(&app.settings.lyrics_language_mode)
            .width(120.0)
            .show_ui(ui, |ui| {
                for v in ["original", "custom"] {
                    if ui.selectable_label(app.settings.lyrics_language_mode == v, v).clicked() {
                        app.settings.lyrics_language_mode = v.into();
                        d = true;
                    }
                }
            });
    });
    if app.settings.lyrics_language_mode == "custom" {
        widgets::setting_row(ui, "Preferred language code", Some("e.g. fr, en, ja"), p, |ui| {
            let (r, _) = widgets::text_input(ui, "lyr-lang", &mut app.settings.lyrics_language, "fr", 90.0, 30.0, None, false, p);
            if r.changed() { d = true; }
        });
    }

    section_title(ui, "Imports & followed playlists", p);
    widgets::setting_row(ui, "Default: save imported tracks locally", None, p, |ui| { d |= widgets::toggle(ui, &mut app.settings.auto_save_imports, p); });
    widgets::setting_row(ui, "Default: follow imported playlists", None, p, |ui| { d |= widgets::toggle(ui, &mut app.settings.auto_follow_imports, p); });
    widgets::setting_row(ui, "Auto-download new followed tracks", None, p, |ui| { d |= widgets::toggle(ui, &mut app.settings.auto_download_follows, p); });
    widgets::setting_row(ui, "Show blocked / hidden tracks (greyed)", None, p, |ui| {
        if widgets::toggle(ui, &mut app.settings.show_blocked, p) {
            app.rebuild_visible_tracks();
            d = true;
        }
    });
    widgets::setting_row(ui, "YouTube search result count", None, p, |ui| {
        ui.label(RichText::new(format!("{}", app.settings.search_limit)).size(12.0).color(p.tx2));
        let mut v = app.settings.search_limit as f32;
        if widgets::sleek_slider(ui, "set-slim", &mut v, 5.0, 50.0, 130.0, 11.0, p).0 {
            app.settings.search_limit = v.round() as u32;
            d = true;
        }
    });
    widgets::setting_row(ui, "Include videos in search", None, p, |ui| { d |= widgets::toggle(ui, &mut app.settings.yt_include_videos, p); });
    widgets::setting_row(ui, "Include playlists in search", None, p, |ui| { d |= widgets::toggle(ui, &mut app.settings.yt_include_playlists, p); });
    d
}

fn tab_apis(app: &mut App, ctx: &egui::Context, ui: &mut egui::Ui, p: &Palette) -> bool {
    let mut d = false;
    section_title(ui, "Spotify Web API (optional)", p);
    ui.label(RichText::new("Used only for importing private or large Spotify playlists.").size(11.5).color(p.tx3));
    ui.add_space(4.0);
    ui.label(RichText::new("Spotify Client ID").size(12.5).color(p.tx1));
    ui.add_space(3.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let in_w = (ui.available_width() - 62.0).max(140.0);
        let (r, _) = widgets::text_input(ui, "sp-id", &mut app.settings.spotify_client_id, "Client ID", in_w, 30.0, None, !app.show_spotify_id, p);
        if r.changed() { d = true; }
        let lbl = if app.show_spotify_id { "Hide" } else { "Show" };
        if widgets::btn(ui, None, lbl, 30.0, p).clicked() { app.show_spotify_id = !app.show_spotify_id; }
    });
    ui.add_space(6.0);
    ui.label(RichText::new("Spotify Client Secret").size(12.5).color(p.tx1));
    ui.add_space(3.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let in_w = (ui.available_width() - 62.0).max(140.0);
        let (r, _) = widgets::text_input(ui, "sp-sec", &mut app.settings.spotify_client_secret, "Client Secret", in_w, 30.0, None, !app.show_spotify_secret, p);
        if r.changed() { d = true; }
        let lbl = if app.show_spotify_secret { "Hide" } else { "Show" };
        if widgets::btn(ui, None, lbl, 30.0, p).clicked() { app.show_spotify_secret = !app.show_spotify_secret; }
    });
    ui.add_space(4.0);

    section_title(ui, "Browser cookies (optional yt-dlp fallback)", p);
    widgets::setting_row(ui, "Browser for YouTube cookies", Some("Only needed for age-restricted / member videos"), p, |ui| {
        let cur = if app.settings.cookies_browser.is_empty() { "Off" } else { app.settings.cookies_browser.as_str() };
        egui::ComboBox::from_id_salt("set-cookies")
            .selected_text(cur)
            .width(140.0)
            .show_ui(ui, |ui| {
                for (val, lbl) in [("", "Off"), ("chrome", "Chrome"), ("edge", "Edge"), ("firefox", "Firefox"), ("brave", "Brave"), ("opera", "Opera")] {
                    if ui.selectable_label(app.settings.cookies_browser == val, lbl).clicked() {
                        app.settings.cookies_browser = val.into();
                        app.push_yt_config();
                        d = true;
                    }
                }
            });
    });
    if widgets::btn(ui, Some(icon::COOKIE), "Detect installed browsers", 28.0, p).clicked() {
        app.detect_browsers(ctx);
    }
    if !app.detected_browsers.is_empty() {
        ui.add_space(4.0);
        ui.label(RichText::new(format!("Detected: {}", app.detected_browsers.join(", "))).size(11.5).color(p.tx2));
    }
    d
}

fn tab_dependencies(app: &mut App, ctx: &egui::Context, ui: &mut egui::Ui, p: &Palette) -> bool {
    let mut d = false;
    section_title(ui, "YouTube & audio engine", p);
    egui::Frame::new()
        .fill(p.card_fill())
        .stroke(Stroke::new(1.0, with_alpha(p.good, 120)))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                widgets::paint_icon_box(ui, icon::SHIELD_CHECK, 16.0, 20.0, p.good);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Native Rust engine (rustypipe + rodio)").font(theme::bold(13.0)).color(p.tx1));
                        widgets::badge(ui, "Primary · Active", p.good, p);
                    });
                    ui.label(RichText::new("Streams, searches, playlists & .m4a downloads run in-process without spawning external binaries.").size(11.5).color(p.tx2));
                });
            });
        });

    ui.add_space(8.0);
    ui.label(
        RichText::new("FFmpeg, FFprobe, and yt-dlp are bundled inside the application folder and prioritized automatically — no first-launch download required.")
            .size(11.5)
            .color(p.tx2),
    );
    ui.add_space(4.0);
    widgets::setting_row(ui, "Probe media tools on launch", Some("Off by default — probed lazily when needed"), p, |ui| {
        d |= widgets::toggle(ui, &mut app.settings.dependency_check_on_launch, p);
    });

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if widgets::btn(ui, Some(icon::REFRESH), "Refresh status", 28.0, p).clicked() {
            app.refresh_dependencies(ctx);
        }
        if app.dep_loading {
            ui.add(egui::Spinner::new().size(15.0));
            ui.label(RichText::new("Checking…").size(12.0).color(p.tx2));
        }
    });
    ui.add_space(6.0);

    if let Some(rep) = app.dep_report.clone() {
        for item in &rep.items {
            egui::Frame::new()
                .fill(p.card_fill())
                .stroke(Stroke::new(
                    1.0,
                    if item.blocked {
                        with_alpha(p.warn, 150)
                    } else if item.bundled {
                        with_alpha(p.good, 110)
                    } else {
                        p.border
                    },
                ))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::symmetric(10, 7))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&item.label).font(theme::bold(12.5)).color(p.tx1));
                                if item.blocked {
                                    widgets::badge(ui, "Blocked", p.warn, p);
                                } else if item.bundled {
                                    widgets::badge(ui, "Bundled", p.good, p);
                                } else if item.installed {
                                    widgets::badge(ui, "Installed", p.good, p);
                                } else {
                                    widgets::badge(ui, "Missing", p.tx3, p);
                                }
                                if !item.version.is_empty() {
                                    let short_ver = item
                                        .version
                                        .split(" Copyright")
                                        .next()
                                        .unwrap_or(&item.version)
                                        .trim();
                                    ui.label(RichText::new(widgets::truncate(short_ver, 38)).size(10.5).color(p.tx3));
                                }
                            });
                            let sub = if !item.detail.is_empty() && !item.path.is_empty() {
                                format!("{} · {}", item.detail, widgets::truncate(&item.path, 52))
                            } else if !item.detail.is_empty() {
                                item.detail.clone()
                            } else {
                                widgets::truncate(&item.path, 68)
                            };
                            if !sub.is_empty() {
                                ui.label(RichText::new(sub).size(10.5).color(p.tx2));
                            }
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if item.can_install && !item.blocked && !app.dep_loading {
                                let lbl = if item.installed { "Update" } else { "Install" };
                                if widgets::btn(ui, Some(icon::DOWNLOAD), lbl, 26.0, p).clicked() {
                                    app.install_dependency(ctx, item.id.clone());
                                }
                            }
                        });
                    });
                });
            ui.add_space(4.0);
        }
    }

    section_title(ui, "Advanced yt-dlp overrides", p);
    widgets::setting_row(ui, "Custom yt-dlp path", None, p, |ui| {
        if widgets::btn(ui, Some(icon::FOLDER), "…", 28.0, p).clicked() {
            let dlg = rfd::FileDialog::new();
            #[cfg(target_os = "windows")]
            let dlg = dlg.add_filter("Executable", &["exe"]);
            if let Some(fp) = dlg.pick_file() {
                app.settings.ytdlp_path = fp.to_string_lossy().to_string();
                app.push_yt_config();
                d = true;
            }
        }
        let (r, _) = widgets::text_input(ui, "ytdlp-path", &mut app.settings.ytdlp_path, "Auto-detect", 180.0, 28.0, None, false, p);
        if r.changed() { d = true; }
    });
    widgets::setting_row(ui, "Extra validated args", None, p, |ui| {
        let (r, _) = widgets::text_input(ui, "ytdlp-args", &mut app.settings.ytdlp_args, "Optional", 210.0, 28.0, None, false, p);
        if r.changed() { d = true; }
    });
    d
}

fn tab_disk(app: &mut App, ctx: &egui::Context, ui: &mut egui::Ui, p: &Palette) -> bool {
    let mut d = false;
    section_title(ui, "Downloads & storage", p);

    let dl_hint = if app.settings.download_dir.is_empty() {
        if cfg!(target_os = "windows") {
            "Default: Music\\MusicPlayer".to_string()
        } else {
            "Default: ~/Music/MusicPlayer".to_string()
        }
    } else {
        app.settings.download_dir.clone()
    };
    widgets::setting_row(ui, "Download folder", Some(&dl_hint), p, |ui| {
        if widgets::btn(ui, Some(icon::FOLDER), "Choose…", 28.0, p).clicked() {
            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                app.settings.download_dir = dir.to_string_lossy().to_string();
                d = true;
            }
        }
    });

    widgets::setting_row(ui, "Download quality", None, p, |ui| {
        egui::ComboBox::from_id_salt("set-dlq")
            .selected_text(&app.settings.download_quality)
            .width(120.0)
            .show_ui(ui, |ui| {
                for v in ["best", "320", "256", "192", "128"] {
                    if ui.selectable_label(app.settings.download_quality == v, v).clicked() {
                        app.settings.download_quality = v.into();
                        d = true;
                    }
                }
            });
    });

    widgets::setting_row(
        ui,
        "Concurrent downloads",
        Some("Fast native .m4a chunks · adaptive anti-429 pacing slows automatically if needed"),
        p,
        |ui| {
            let eff = crate::yt_governor::effective_dl_concurrency(app.settings.dl_concurrency);
            let lbl = if eff < app.settings.dl_concurrency {
                format!("{} (paced: {})", app.settings.dl_concurrency, eff)
            } else {
                format!("{}", app.settings.dl_concurrency)
            };
            ui.label(RichText::new(lbl).size(12.0).color(if eff < app.settings.dl_concurrency { p.warn } else { p.tx2 }));
            let mut c = app.settings.dl_concurrency as f32;
            if widgets::sleek_slider(ui, "set-dlc", &mut c, 1.0, 6.0, 110.0, 11.0, p).0 {
                app.settings.dl_concurrency = c.round().clamp(1.0, 6.0) as usize;
                d = true;
            }
        },
    );

    if !app.folder_sizes.is_empty() {
        ui.add_space(4.0);
        for (folder, bytes) in &app.folder_sizes {
            ui.horizontal(|ui| {
                widgets::paint_icon_box(ui, icon::FOLDER, 12.5, 16.0, p.tx3);
                ui.label(RichText::new(widgets::truncate(folder, 44)).size(11.5).color(p.tx2));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(format_bytes(*bytes)).size(11.5).color(p.tx1));
                });
            });
        }
    }

    ui.add_space(6.0);
    widgets::setting_row(
        ui,
        "Check duplicates when adding to playlist",
        Some("Uses smart same-song detection when adding a track to a playlist and asks whether to skip or delete duplicates"),
        p,
        |ui| {
            d |= widgets::toggle(ui, &mut app.settings.playlist_dedup_on_add, p);
        },
    );

    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
        if widgets::btn(ui, Some(icon::BROOM), "Scan exact duplicates…", 30.0, p).clicked() {
            app.open_duplicates_modal(ctx);
        }
        if widgets::btn_primary(ui, Some(icon::SPARKLE), "Advanced anti-duplicates (same song)…", 30.0, p).clicked() {
            app.open_duplicates_modal_tab(ctx, crate::app::DupTab::Advanced, None);
        }
        if app.playlists.len() >= 2 && widgets::btn(ui, Some(icon::LIST), "Combine playlists…", 30.0, p).clicked() {
            app.open_merge_playlists_modal();
        }
        if widgets::btn(ui, Some(icon::TRASH), "Clean partial downloads", 30.0, p).clicked() {
            app.cleanup_download_root(ctx);
        }
    });

    section_title(ui, "LAN sharing (local network)", p);
    let share_snap = app.share_status.as_ref().map(|st| (st.running, st.ip.clone(), st.port, st.code.clone(), st.files));
    if let Some((running, ip, port, code, files)) = share_snap {
        if running {
            ui.horizontal(|ui| {
                widgets::badge(ui, "Hosting", p.good, p);
                ui.label(RichText::new(format!("{ip}:{port}  ·  PIN: {code}  ·  {files} files")).size(12.0).color(p.tx1));
                if widgets::btn_danger(ui, Some(icon::MEDIA_STOP), "Stop", 26.0, p).clicked() {
                    app.stop_lan_share(ctx);
                }
            });
        } else if widgets::btn(ui, Some(icon::WIFI), "Start LAN share server", 30.0, p).clicked() {
            app.start_lan_share(ctx);
        }
    } else if widgets::btn(ui, Some(icon::WIFI), "Start LAN share server", 30.0, p).clicked() {
        app.start_lan_share(ctx);
    }

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!(
            "GPU texture cache: {} textures · {}",
            app.textures.texture_count(),
            format_bytes(app.textures.vram_bytes() as u64)
        )).size(11.0).color(p.tx3));
    });
    d
}

fn tab_backup(app: &mut App, ctx: &egui::Context, ui: &mut egui::Ui, p: &Palette) {
    if app.store_health.is_empty() {
        app.refresh_backup_info();
    }

    section_title(ui, "Portable backup & restore (v2)", p);
    ui.label(
        RichText::new("Exports portable settings (secrets & machine paths omitted), playlists, global & per-playlist favorites, followed lists, listening stats, daily trends, history, and blocked items.")
            .size(11.8)
            .color(p.tx2),
    );
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
        if widgets::btn_primary(ui, Some(icon::SAVE), "Export backup…", 31.0, p).clicked() {
            app.export_backup(ctx);
        }
        if widgets::btn(ui, Some(icon::UPLOAD), "Import backup…", 31.0, p).clicked() {
            app.import_backup(ctx);
        }
        if widgets::btn(ui, Some(icon::CLOUD), "Cloud & GitHub sync →", 31.0, p).clicked() {
            app.settings_tab = SettingsTab::CloudSync;
            app.refresh_cloud_info();
        }
    });

    section_title(ui, "Quick local snapshots (keeps last 5)", p);
    ui.horizontal(|ui| {
        if widgets::btn(ui, Some(icon::PLUS), "Create snapshot now", 28.0, p).clicked() {
            app.create_local_snapshot();
        }
        if widgets::btn(ui, Some(icon::FOLDER), "Open data folder", 28.0, p).clicked() {
            app.open_data_folder();
        }
        if widgets::btn(ui, Some(icon::REFRESH), "Refresh", 28.0, p).clicked() {
            app.refresh_backup_info();
        }
    });
    ui.add_space(6.0);
    let snaps = app.local_snapshots.clone();
    if snaps.is_empty() {
        ui.label(RichText::new("No local snapshots yet — click \"Create snapshot now\" for an instant restore point.").size(11.3).color(p.tx3));
    } else {
        let mut restore_path: Option<std::path::PathBuf> = None;
        for snap in &snaps {
            egui::Frame::new()
                .fill(p.card_fill())
                .stroke(Stroke::new(1.0, p.border))
                .corner_radius(CornerRadius::same(7))
                .inner_margin(egui::Margin::symmetric(10, 5))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        widgets::paint_icon_box(ui, icon::SAVE, 12.0, 16.0, p.accent2);
                        ui.label(RichText::new(&snap.name).font(egui::FontId::monospace(11.0)).color(p.tx1));
                        ui.label(RichText::new(format_bytes(snap.bytes)).size(10.5).color(p.tx3));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if widgets::btn(ui, Some(icon::UNDO), "Restore", 24.0, p).clicked() {
                                restore_path = Some(snap.path.clone());
                            }
                        });
                    });
                });
            ui.add_space(3.0);
        }
        if let Some(rp) = restore_path {
            app.import_backup_from_path(ctx, &rp);
        }
    }

    section_title(ui, "Local persistence & integrity", p);
    if !app.store_health.is_empty() {
        let total_b: u64 = app.store_health.iter().map(|h| h.bytes).sum();
        let bak_n = app.store_health.iter().filter(|h| h.has_backup).count();
        egui::Frame::new()
            .fill(p.card_fill())
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(CornerRadius::same(9))
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    widgets::paint_icon_box(ui, icon::SHIELD_CHECK, 14.0, 18.0, p.good);
                    ui.label(
                        RichText::new(format!(
                            "Atomic JSON store · {} files · {} · {} .bak mirror(s)",
                            app.store_health.len(),
                            format_bytes(total_b),
                            bak_n
                        ))
                        .font(theme::bold(11.8))
                        .color(p.tx1),
                    );
                });
                ui.add_space(5.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                    for h in &app.store_health {
                        let tag = format!("{}.json · {}", h.key, format_bytes(h.bytes));
                        widgets::badge(ui, &tag, if h.has_backup { p.good } else { p.tx3 }, p);
                    }
                });
            });
    }

    section_title(ui, "Maintenance", p);
    widgets::setting_row(
        ui,
        "Download skip list",
        Some(&format!("{} failed/blocked YouTube IDs skipped automatically", app.dlblock.len())),
        p,
        |ui| {
            ui.add_enabled_ui(!app.dlblock.is_empty(), |ui| {
                if widgets::btn(ui, Some(icon::TRASH), "Clear list", 28.0, p).clicked() {
                    app.dlblock.clear();
                    app.save_key("dlblock", "{}");
                    app.toast("Download skip list cleared", false);
                }
            });
        },
    );
    widgets::setting_row(ui, "Reset all settings", Some("Keeps library, playlists, favorites, and stats intact"), p, |ui| {
        if widgets::btn_danger(ui, Some(icon::UNDO), "Reset defaults", 28.0, p).clicked() {
            app.ask_reset_settings();
        }
    });
}

fn tab_cloud_sync(app: &mut App, ctx: &egui::Context, ui: &mut egui::Ui, p: &Palette) -> bool {
    let mut d = false;
    let now = now_millis();

    section_title(ui, "Cloud & Account Synchronization", p);
    let any_active = (app.settings.sync_gdrive_enabled && app.gdrive_connected)
        || app.settings.sync_github_enabled
        || app.settings.sync_cloud_enabled;
    let last_ts = app.settings.sync_last_at.max(app.sync_meta.last_sync_at);
    egui::Frame::new()
        .fill(p.card_fill())
        .stroke(Stroke::new(
            1.0,
            if app.sync_status_err {
                with_alpha(p.bad, 145)
            } else if any_active {
                with_alpha(p.accent2, 120)
            } else {
                p.border
            },
        ))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                widgets::paint_icon_box(ui, icon::CLOUD, 17.0, 22.0, if any_active { p.accent2 } else { p.tx3 });
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Conflict-free cloud sync (Windows · Linux · Android)").font(theme::bold(13.0)).color(p.tx1));
                        if app.sync_busy {
                            ui.add(egui::Spinner::new().size(13.0));
                            widgets::badge(ui, "Syncing…", p.accent2, p);
                        } else {
                            if app.settings.sync_gdrive_enabled && app.gdrive_connected {
                                widgets::badge(
                                    ui,
                                    if app.gdrive_session_expired { "Google Drive · Expired" } else { "Google Drive" },
                                    if app.gdrive_session_expired { p.warn } else { p.good },
                                    p,
                                );
                            }
                            if app.settings.sync_github_enabled && app.sync_has_token {
                                widgets::badge(ui, "GitHub Gist", p.good, p);
                            }
                            if app.settings.sync_cloud_enabled && !app.settings.sync_cloud_dir.trim().is_empty() {
                                widgets::badge(ui, "Cloud folder", p.good, p);
                            }
                        }
                        if !any_active && !app.sync_busy {
                            widgets::badge(ui, "Offline only", p.tx3, p);
                        }
                    });
                    ui.label(
                        RichText::new(format!(
                            "Device: {} · Last sync: {} · Syncs full config, theme, playlists, favorites, plays, daily stats & history",
                            app.sync_meta.device_id,
                            format_relative_ts(last_ts, now)
                        ))
                        .size(10.8)
                        .color(p.tx2),
                    );
                    if !app.sync_status_text.is_empty() {
                        ui.label(
                            RichText::new(&app.sync_status_text)
                                .size(11.0)
                                .color(if app.sync_status_err { p.bad } else { p.good }),
                        );
                    }
                });
            });
            ui.add_space(8.0);
            ui.add_enabled_ui(!app.sync_busy && any_active, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                    if widgets::btn_primary(ui, Some(icon::REFRESH), "Sync now (merge)", 30.0, p).clicked() {
                        app.trigger_cloud_sync(ctx, SyncMode::TwoWay);
                    }
                    if widgets::btn(ui, Some(icon::UPLOAD), "Push local → remote", 28.0, p).clicked() {
                        app.trigger_cloud_sync(ctx, SyncMode::PushOnly);
                    }
                    if widgets::btn(ui, Some(icon::DOWNLOAD), "Pull & merge", 28.0, p).clicked() {
                        app.trigger_cloud_sync(ctx, SyncMode::PullOnly);
                    }
                });
            });
        });

    ui.add_space(6.0);
    widgets::setting_row(
        ui,
        "Auto-sync (startup, changes & exit)",
        Some("Automatically merges & pushes config, playlists, favorites & stats across all signed-in devices"),
        p,
        |ui| {
            d |= widgets::toggle(ui, &mut app.settings.sync_auto, p);
        },
    );

    // Backend 1: Google Drive Direct OAuth 2.0 (Windows · Linux · Android)
    section_title(ui, "Google Drive (direct OAuth 2.0)", p);
    egui::Frame::new()
        .fill(p.card_fill())
        .stroke(Stroke::new(
            1.0,
            if app.gdrive_session_expired {
                with_alpha(p.warn, 160)
            } else if app.gdrive_connected && app.settings.sync_gdrive_enabled {
                with_alpha(p.good, 110)
            } else {
                p.border
            },
        ))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(egui::Margin::same(11))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                widgets::paint_icon_box(
                    ui,
                    icon::CLOUD,
                    14.0,
                    18.0,
                    if app.gdrive_session_expired {
                        p.warn
                    } else if app.gdrive_connected {
                        p.good
                    } else {
                        p.tx3
                    },
                );
                ui.label(RichText::new("Google Drive · MusicPlayer-Sync").font(theme::bold(12.5)).color(p.tx1));
                if app.gdrive_waiting {
                    ui.add(egui::Spinner::new().size(12.0));
                    widgets::badge(ui, "Waiting for browser…", p.accent2, p);
                } else if app.gdrive_session_expired {
                    widgets::badge(ui, "Session expired", p.warn, p);
                } else if app.gdrive_connected {
                    let lbl = if app.gdrive_email.is_empty() {
                        "Connected".to_string()
                    } else {
                        app.gdrive_email.clone()
                    };
                    widgets::badge(ui, &lbl, p.good, p);
                } else {
                    widgets::badge(ui, "Not connected", p.tx3, p);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let was = app.settings.sync_gdrive_enabled;
                    if widgets::toggle(ui, &mut app.settings.sync_gdrive_enabled, p) {
                        if !was && app.settings.sync_gdrive_enabled {
                            app.settings.sync_auto = true;
                            if app.gdrive_connected {
                                app.mark_sync_dirty();
                            }
                        }
                        d = true;
                    }
                });
            });
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    "Minimal `drive.file` scope — accesses only its own folder and `music-player-sync.json`. No desktop Drive app needed; works across Windows, Linux & Android.",
                )
                .size(10.8)
                .color(p.tx3),
            );

            if app.gdrive_session_expired {
                ui.add_space(6.0);
                egui::Frame::new()
                    .fill(with_alpha(p.warn, 26))
                    .stroke(Stroke::new(1.0, with_alpha(p.warn, 140)))
                    .corner_radius(CornerRadius::same(7))
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            widgets::paint_icon_box(ui, icon::WARNING, 13.5, 18.0, p.warn);
                            ui.label(RichText::new("Google Drive session expired — reconnect to resume cloud sync.").size(11.2).color(p.tx1));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if widgets::btn_primary(ui, Some(icon::REFRESH), "Reconnect", 26.0, p).clicked() {
                                    app.connect_google_drive(ctx);
                                }
                            });
                        });
                    });
            }

            if let Some(err) = app.gdrive_error.clone() {
                ui.add_space(4.0);
                ui.label(RichText::new(err).size(11.0).color(p.bad));
            }

            ui.add_space(7.0);
            widgets::setting_row(
                ui,
                "Drive folder name",
                Some("Created automatically inside your Google Drive"),
                p,
                |ui| {
                    let (r, _) = widgets::text_input(
                        ui,
                        "gdrive-folder-name",
                        &mut app.settings.sync_gdrive_folder_name,
                        crate::gdrive::DEFAULT_GDRIVE_FOLDER,
                        196.0,
                        28.0,
                        None,
                        false,
                        p,
                    );
                    if r.changed() {
                        app.settings.sync_gdrive_folder_id.clear();
                        d = true;
                    }
                },
            );

            ui.add_space(5.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                if app.gdrive_waiting {
                    if widgets::btn_danger(ui, Some(icon::CLOSE), "Cancel sign-in", 28.0, p).clicked() {
                        app.cancel_google_drive_auth();
                    }
                } else if app.gdrive_connected {
                    if widgets::btn_primary(ui, Some(icon::REFRESH), "Reconnect / Switch account", 28.0, p).clicked() {
                        app.connect_google_drive(ctx);
                    }
                    if widgets::btn_danger(ui, Some(icon::TRASH), "Disconnect", 28.0, p).clicked() {
                        app.disconnect_google_drive();
                    }
                } else {
                    let has_cid = !crate::gdrive::effective_client_id(&app.settings.sync_gdrive_client_id).is_empty();
                    ui.add_enabled_ui(has_cid, |ui| {
                        if widgets::btn_primary(ui, Some(icon::CLOUD), "Connect Google Drive", 28.0, p).clicked() {
                            app.connect_google_drive(ctx);
                        }
                    });
                }
            });

            ui.add_space(6.0);
            let default_open = crate::gdrive::effective_client_id(&app.settings.sync_gdrive_client_id).is_empty();
            egui::CollapsingHeader::new(RichText::new("OAuth Client ID & Secret (Google Cloud setup)").size(11.3).color(p.tx2))
                .id_salt("gdrive-oauth-setup")
                .default_open(default_open)
                .show(ui, |ui| {
                    ui.add_space(4.0);
                    ui.label(RichText::new("OAuth Client ID").size(12.2).color(p.tx1));
                    ui.label(RichText::new("Desktop app OAuth 2.0 Client ID from Google Cloud Console").size(10.8).color(p.tx3));
                    ui.add_space(3.0);
                    let cid_hint = if crate::gdrive::builtin_client_id().is_empty() {
                        "12345….apps.googleusercontent.com"
                    } else {
                        "Using built-in Client ID (optional override)"
                    };
                    let cid_w = ui.available_width().max(180.0);
                    let (r, _) = widgets::text_input(
                        ui,
                        "gdrive-client-id",
                        &mut app.settings.sync_gdrive_client_id,
                        cid_hint,
                        cid_w,
                        28.0,
                        None,
                        false,
                        p,
                    );
                    if r.changed() {
                        d = true;
                    }
                    ui.add_space(6.0);
                    ui.label(RichText::new("Client Secret (optional)").size(12.2).color(p.tx1));
                    ui.label(RichText::new("Stored strictly in OS Credential Vault, never in settings.json").size(10.8).color(p.tx3));
                    ui.add_space(3.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        let reserve = if app.gdrive_has_secret { 148.0 } else { 76.0 };
                        let sec_w = (ui.available_width() - reserve).max(140.0);
                        let hint = if app.gdrive_has_secret {
                            "Replace saved secret…"
                        } else {
                            "Optional Desktop OAuth secret…"
                        };
                        let _ = widgets::text_input(
                            ui,
                            "gdrive-client-secret",
                            &mut app.gdrive_secret_input,
                            hint,
                            sec_w,
                            28.0,
                            None,
                            true,
                            p,
                        );
                        ui.add_enabled_ui(!app.gdrive_secret_input.trim().is_empty(), |ui| {
                            if widgets::btn_primary(ui, Some(icon::KEY), "Save", 28.0, p).clicked() {
                                app.save_google_drive_secret();
                            }
                        });
                        if app.gdrive_has_secret {
                            if widgets::btn_danger(ui, Some(icon::TRASH), "Clear", 28.0, p).clicked() {
                                app.clear_google_drive_secret();
                            }
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                        if widgets::btn(ui, Some(icon::ARROW_UP_RIGHT), "Google Cloud Credentials", 26.0, p).clicked() {
                            let _ = open::that_detached(crate::gdrive::GDRIVE_CONSOLE_URL);
                        }
                        if widgets::btn(ui, Some(icon::ARROW_UP_RIGHT), "Enable Drive API", 26.0, p).clicked() {
                            let _ = open::that_detached(crate::gdrive::GDRIVE_ENABLE_API_URL);
                        }
                    });
                });
        });

    // Backend 2: Private GitHub Gist
    section_title(ui, "GitHub Gist (private)", p);
    egui::Frame::new()
        .fill(p.card_fill())
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(egui::Margin::same(11))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                widgets::paint_icon_box(ui, icon::LOCK, 13.5, 18.0, if app.sync_has_token { p.good } else { p.tx3 });
                ui.label(RichText::new("Private Gist · music-player-sync.json").font(theme::bold(12.5)).color(p.tx1));
                if app.sync_has_token {
                    widgets::badge(ui, "Token saved", p.good, p);
                } else {
                    widgets::badge(ui, "No token", p.tx3, p);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let was = app.settings.sync_github_enabled;
                    if widgets::toggle(ui, &mut app.settings.sync_github_enabled, p) {
                        if !was && app.settings.sync_github_enabled {
                            app.settings.sync_auto = true;
                            app.mark_sync_dirty();
                        }
                        d = true;
                    }
                });
            });
            ui.add_space(4.0);
            ui.label(
                RichText::new(if cfg!(target_os = "windows") {
                    "Token is stored exclusively in Windows Credential Manager (never in settings.json, backups, or logs). Requires `gist` scope."
                } else {
                    "Token is stored exclusively in your Linux keyring / 0600 secret file (never in settings.json, backups, or logs). Requires `gist` scope."
                })
                    .size(10.8)
                    .color(p.tx3),
            );
            ui.add_space(7.0);

            ui.label(RichText::new("Personal access token").size(12.2).color(p.tx1));
            ui.add_space(3.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let reserve = if app.sync_has_token { 205.0 } else { 132.0 };
                let tok_w = (ui.available_width() - reserve).max(140.0);
                let hint = if app.sync_has_token { "Replace saved token…" } else { "GitHub PAT (gist scope)…" };
                let _ = widgets::text_input(
                    ui,
                    "gh-sync-tok",
                    &mut app.sync_token_input,
                    hint,
                    tok_w,
                    28.0,
                    None,
                    !app.sync_show_token,
                    p,
                );
                let eye_lbl = if app.sync_show_token { "Hide" } else { "Show" };
                if widgets::btn(ui, None, eye_lbl, 28.0, p).clicked() {
                    app.sync_show_token = !app.sync_show_token;
                }
                ui.add_enabled_ui(!app.sync_token_input.trim().is_empty(), |ui| {
                    if widgets::btn_primary(ui, Some(icon::KEY), "Save", 28.0, p).clicked() {
                        app.save_github_sync_token();
                    }
                });
                if app.sync_has_token {
                    if widgets::btn_danger(ui, Some(icon::TRASH), "Clear", 28.0, p).clicked() {
                        app.clear_github_sync_token();
                    }
                }
            });
            ui.add_space(6.0);

            widgets::setting_row(ui, "Gist ID (optional)", Some("Leave blank to auto-discover or create a private gist"), p, |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if !app.settings.sync_github_gist_id.trim().is_empty() {
                    if widgets::icon_btn(ui, icon::ARROW_UP_RIGHT, 28.0, 12.5, false, true, p)
                        .on_hover_text("Open Gist on GitHub")
                        .clicked()
                    {
                        let id = app.settings.sync_github_gist_id.trim();
                        let _ = open::that_detached(format!("https://gist.github.com/{id}"));
                    }
                }
                let (r, _) = widgets::text_input(
                    ui,
                    "gh-gist-id",
                    &mut app.settings.sync_github_gist_id,
                    "Auto-detect / create",
                    188.0,
                    28.0,
                    None,
                    false,
                    p,
                );
                if r.changed() { d = true; }
            });

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                ui.add_enabled_ui(!app.sync_busy && (app.sync_has_token || !app.sync_token_input.trim().is_empty()), |ui| {
                    if widgets::btn(ui, Some(icon::SHIELD_CHECK), "Test connection", 26.0, p).clicked() {
                        app.test_github_sync_connection(ctx);
                    }
                });
                if widgets::btn(ui, Some(icon::ARROW_UP_RIGHT), "Create token (gist scope)", 26.0, p).clicked() {
                    let _ = open::that_detached("https://github.com/settings/tokens/new?scopes=gist&description=Music+Player+Sync");
                }
            });
        });

    // Backend 2: Cloud Folder (OneDrive / Google Drive / Dropbox / Nextcloud / Syncthing)
    section_title(ui, "Cloud folder (OneDrive / Drive / Dropbox / Syncthing)", p);
    egui::Frame::new()
        .fill(p.card_fill())
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(egui::Margin::same(11))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                widgets::paint_icon_box(ui, icon::FOLDERS, 13.5, 18.0, if app.settings.sync_cloud_enabled { p.good } else { p.tx3 });
                ui.label(RichText::new("Synced folder · merges conflict copies automatically").font(theme::bold(12.2)).color(p.tx1));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let was = app.settings.sync_cloud_enabled;
                    if widgets::toggle(ui, &mut app.settings.sync_cloud_enabled, p) {
                        if !was && app.settings.sync_cloud_enabled {
                            app.settings.sync_auto = true;
                            app.mark_sync_dirty();
                        }
                        d = true;
                    }
                });
            });
            ui.add_space(6.0);
            ui.label(RichText::new("Folder path").size(12.2).color(p.tx1));
            ui.add_space(3.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let dir_w = (ui.available_width() - 104.0).max(160.0);
                let (r, _) = widgets::text_input(
                    ui,
                    "cloud-sync-dir",
                    &mut app.settings.sync_cloud_dir,
                    "e.g. OneDrive\\Music Player Sync",
                    dir_w,
                    28.0,
                    None,
                    false,
                    p,
                );
                if r.changed() { d = true; }
                if widgets::btn(ui, Some(icon::FOLDER), "Browse…", 28.0, p).clicked() {
                    if let Some(dir) = rfd::FileDialog::new().set_title("Choose cloud sync folder").pick_folder() {
                        app.settings.sync_cloud_dir = dir.to_string_lossy().to_string();
                        app.settings.sync_cloud_enabled = true;
                        app.settings.sync_auto = true;
                        app.mark_sync_dirty();
                        d = true;
                    }
                }
            });
            if !app.sync_detected_folders.is_empty() {
                ui.add_space(4.0);
                let detected = app.sync_detected_folders.clone();
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Detected:").size(11.0).color(p.tx3));
                    for (label, path) in detected {
                        if widgets::seg_pill(ui, Some(icon::FOLDER), &label, app.settings.sync_cloud_dir == path.to_string_lossy(), 22.0, p)
                            .on_hover_text(path.to_string_lossy().to_string())
                            .clicked()
                        {
                            app.settings.sync_cloud_dir = path.to_string_lossy().to_string();
                            app.settings.sync_cloud_enabled = true;
                            app.settings.sync_auto = true;
                            app.mark_sync_dirty();
                            d = true;
                        }
                    }
                });
            }
        });

    d
}

fn tab_system(app: &mut App, ctx: &egui::Context, ui: &mut egui::Ui, p: &Palette) -> bool {
    let mut d = false;
    section_title(ui, "Updates", p);
    let ust = app.update_status.lock().clone();
    egui::Frame::new()
        .fill(p.card_fill())
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("Music Player v{APP_VERSION}")).font(theme::bold(13.5)).color(p.tx1));
                        widgets::badge(ui, "Native Rust · Zero WebView2", p.accent2, p);
                    });
                    let col = match &ust.phase {
                        UpdatePhase::Error(_) => p.bad,
                        UpdatePhase::Available | UpdatePhase::ReadyToInstall(_) | UpdatePhase::UpToDate => p.good,
                        UpdatePhase::Checking | UpdatePhase::Downloading { .. } | UpdatePhase::Verifying | UpdatePhase::Installing => p.accent2,
                        UpdatePhase::Idle => p.tx2,
                    };
                    ui.label(RichText::new(&ust.message).size(12.0).color(col));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    match &ust.phase {
                        UpdatePhase::Checking | UpdatePhase::Downloading { .. } | UpdatePhase::Verifying | UpdatePhase::Installing => {
                            ui.add(egui::Spinner::new().size(15.0));
                            let lbl = match &ust.phase {
                                UpdatePhase::Checking => "Checking…",
                                UpdatePhase::Downloading { .. } => "Downloading…",
                                UpdatePhase::Verifying => "Verifying…",
                                UpdatePhase::Installing => "Installing…",
                                _ => "Working…",
                            };
                            ui.add_enabled_ui(false, |ui| {
                                let _ = widgets::btn(ui, Some(icon::UPDATE), lbl, 30.0, p);
                            });
                        }
                        UpdatePhase::Available => {
                            if let Some(rel) = ust.release.clone() {
                                if widgets::btn_primary(ui, Some(icon::DOWNLOAD), &format!("Download v{}", rel.version), 30.0, p).clicked() {
                                    app.start_update_download(ctx, rel);
                                }
                            }
                        }
                        UpdatePhase::ReadyToInstall(path) => {
                            let pbuf = path.clone();
                            if widgets::btn_primary(ui, Some(icon::UPDATE), "Install & restart", 30.0, p).clicked() {
                                app.launch_ready_update(&pbuf);
                            }
                        }
                        _ => {
                            if widgets::btn(ui, Some(icon::UPDATE), "Check for updates", 30.0, p).clicked() {
                                app.check_for_updates(ctx, true);
                            }
                        }
                    }
                });
            });
            if let UpdatePhase::Downloading { pct, .. } = ust.phase {
                ui.add_space(6.0);
                let w = ui.available_width();
                let (bar, _) = ui.allocate_exact_size(Vec2::new(w, 6.0), egui::Sense::hover());
                ui.painter().rect_filled(bar, CornerRadius::same(3), with_alpha(p.tx1, 24));
                ui.painter().rect_filled(
                    egui::Rect::from_min_size(bar.min, Vec2::new(w * (pct as f32 / 100.0), 6.0)),
                    CornerRadius::same(3),
                    p.accent2,
                );
            }
        });

    ui.add_space(6.0);
    widgets::setting_row(ui, "Update mode", None, p, |ui| {
        egui::ComboBox::from_id_salt("set-updm")
            .selected_text(&app.settings.update_mode)
            .width(120.0)
            .show_ui(ui, |ui| {
                for v in ["auto", "ask", "off"] {
                    if ui.selectable_label(app.settings.update_mode == v, v).clicked() {
                        app.settings.update_mode = v.into();
                        d = true;
                    }
                }
            });
    });

    section_title(ui, if cfg!(target_os = "windows") { "Windows integration" } else { "Linux integration" }, p);
    widgets::setting_row(
        ui,
        if cfg!(target_os = "windows") { "Launch at Windows login" } else { "Launch at login" },
        Some(if cfg!(target_os = "windows") {
            "Per-user HKCU\\…\\Run entry"
        } else {
            "XDG autostart (~/.config/autostart/music-player.desktop)"
        }),
        p,
        |ui| {
        let mut on = app.settings.start_on_boot;
        if widgets::toggle(ui, &mut on, p) {
            match crate::autostart::set_enabled(on) {
                Ok(()) => {
                    app.settings.start_on_boot = on;
                    d = true;
                    app.toast(if on { "Autostart enabled" } else { "Autostart disabled" }, false);
                }
                Err(e) => app.toast(format!("Autostart error: {e}"), true),
            }
        }
    });

    ui.horizontal_wrapped(|ui| {
        if widgets::btn(ui, Some(icon::FOLDER), "Open data folder", 28.0, p).clicked() {
            if let Ok(dir) = tauri::data_dir() {
                let _ = open::that(dir);
            }
        }
        if widgets::btn(ui, Some(icon::SPARKLE), "Setup wizard", 28.0, p).clicked() {
            app.modal = Some(crate::app::Modal::Setup);
        }
        if widgets::btn(ui, Some(icon::REFRESH), "Refresh log", 28.0, p).clicked() {
            app.refresh_diagnostics();
        }
        if widgets::btn(ui, Some(icon::TRASH), "Clear log", 28.0, p).clicked() {
            let _ = crate::diagnostics::diag_clear();
            app.refresh_diagnostics();
        }
    });

    section_title(ui, "Recent diagnostic events", p);
    if app.diag_events.is_empty() {
        ui.label(RichText::new("No diagnostic entries recorded.").size(11.5).color(p.tx3));
    } else {
        egui::Frame::new()
            .fill(p.bg0)
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(CornerRadius::same(7))
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                // Collapse consecutive identical events so old log spam remains readable.
                let mut grouped: Vec<(&crate::diagnostics::DiagnosticEvent, usize)> = Vec::new();
                for ev in app.diag_events.iter().rev() {
                    if let Some((last, count)) = grouped.last_mut() {
                        if last.level == ev.level
                            && last.component == ev.component
                            && last.event == ev.event
                            && last.detail == ev.detail
                        {
                            *count += 1;
                            continue;
                        }
                    }
                    grouped.push((ev, 1));
                    if grouped.len() >= 40 {
                        break;
                    }
                }
                for (ev, count) in grouped {
                    let col = match ev.level.as_str() {
                        "error" => p.bad,
                        "warn" => p.warn,
                        _ => p.tx2,
                    };
                    let suffix = if count > 1 { format!("  (×{count})") } else { String::new() };
                    ui.label(
                        RichText::new(format!("[{}] {}:{} — {}{}", ev.level, ev.component, ev.event, ev.detail, suffix))
                            .font(egui::FontId::monospace(11.0))
                            .color(col),
                    );
                }
            });
    }
    d
}
