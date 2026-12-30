//! All application modals (rendered at `Order::Foreground` strictly above toasts):
//! - Import (YouTube video / YouTube playlist / Spotify URL, Song vs Playlist, Save/Follow/Auto-download)
//! - YouTube Playlist Detail preview
//! - Playlist Appearance (cover mode, custom cover, banner, opacity)
//! - Duplicates Cleanup (`find_duplicate_files` + `confirm_delete_duplicates`)
//! - Alternative Source picker
//! - Add-to-Playlist picker
//! - Setup Wizard
//! - Prompt & Confirm dialogs.

use crate::app::{
    AltPickerState, App, ConfirmAction, DupState, FavoriteChoiceState, ImportModalState,
    MergePlaylistsState, Modal, PlDetailState, PlVisualState, PlaylistDupPromptState, PromptAction,
};
use crate::models::{classify_import_url, format_bytes, format_time, ImportUrlKind};
use crate::textures::TexKind;
use crate::theme::{self, icon, ACCENT_PRESETS, Palette, THEME_PRESETS, with_alpha};
use crate::widgets;
use eframe::egui::{self, CornerRadius, RichText, Stroke, Vec2};

pub fn show(app: &mut App, ctx: &egui::Context, p: &Palette) {
    let Some(modal_kind) = app.modal.take() else {
        return;
    };
    let mut keep: Option<Modal> = None;

    match modal_kind {
        Modal::Settings => {
            app.modal = Some(Modal::Settings);
            crate::views::settings::show(app, ctx, p);
            return;
        }
        Modal::Import(mut st) => {
            let mut run_import = false;
            let mut cancelled = false;
            let can_go = !st.busy && !matches!(classify_import_url(&st.url), ImportUrlKind::Unknown);
            let mut enter_submit = false;
            let close = widgets::modal_frame_with_footer(
                ctx,
                "import-modal",
                "Import song or playlist",
                Vec2::new(560.0, 448.0),
                p,
                |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("imp-body-scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.label(RichText::new("Paste a YouTube video, YouTube playlist, YouTube Music, or Spotify link:").size(12.5).color(p.tx2));
                            ui.add_space(6.0);
                            let w = ui.available_width();
                            let (resp, _) = widgets::text_input(
                                ui,
                                "imp-url",
                                &mut st.url,
                                "https://www.youtube.com/playlist?list=…  or  https://open.spotify.com/…",
                                w,
                                34.0,
                                Some(icon::LINK),
                                false,
                                p,
                            );
                            if st.first_focus {
                                resp.request_focus();
                                st.first_focus = false;
                            }
                            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                enter_submit = true;
                            }
                            ui.add_space(6.0);
                            if !st.url.trim().is_empty() {
                                let (tag, col) = match classify_import_url(&st.url) {
                                    ImportUrlKind::Spotify => ("Detected: Spotify link", p.good),
                                    ImportUrlKind::YouTubePlaylist => ("Detected: YouTube playlist", p.accent2),
                                    ImportUrlKind::YouTubeVideo(_) => ("Detected: Single YouTube track", p.accent2),
                                    ImportUrlKind::Unknown => ("Enter a valid YouTube or Spotify URL", p.warn),
                                };
                                widgets::badge(ui, tag, col, p);
                            }
                            ui.add_space(10.0);

                            let is_playlist = matches!(classify_import_url(&st.url), ImportUrlKind::YouTubePlaylist | ImportUrlKind::Spotify);
                            if is_playlist {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Playlist name (optional):").size(12.5).color(p.tx2));
                                    let pw = (ui.available_width() - 8.0).max(120.0);
                                    let _ = widgets::text_input(ui, "imp-name", &mut st.custom_name, "Auto from source", pw, 30.0, None, false, p);
                                });
                                ui.add_space(6.0);
                            } else {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Add to playlist:").size(12.5).color(p.tx2));
                                    let sel_name = st
                                        .target_playlist_id
                                        .as_deref()
                                        .and_then(|id| app.playlists.iter().find(|pl| pl.id == id))
                                        .map(|pl| pl.name.as_str())
                                        .unwrap_or("Library only");
                                    egui::ComboBox::from_id_salt("imp-pl-sel")
                                        .selected_text(sel_name)
                                        .width(220.0)
                                        .show_ui(ui, |ui| {
                                            if ui.selectable_label(st.target_playlist_id.is_none(), "Library only").clicked() {
                                                st.target_playlist_id = None;
                                            }
                                            for pl in &app.playlists {
                                                if ui.selectable_label(st.target_playlist_id.as_deref() == Some(pl.id.as_str()), &pl.name).clicked() {
                                                    st.target_playlist_id = Some(pl.id.clone());
                                                }
                                            }
                                        });
                                });
                                ui.add_space(6.0);
                            }

                            widgets::setting_row(ui, "Save tracks locally", Some("Download audio files automatically after import"), p, |ui| {
                                widgets::toggle(ui, &mut st.save_local, p);
                            });
                            if is_playlist {
                                widgets::setting_row(ui, "Follow playlist", Some("Check for new tracks added in the future"), p, |ui| {
                                    widgets::toggle(ui, &mut st.follow, p);
                                });
                                if st.follow {
                                    widgets::setting_row(ui, "Auto-download future tracks", None, p, |ui| {
                                        widgets::toggle(ui, &mut st.auto_download_follow, p);
                                    });
                                }
                            }

                            if let Some(status) = &st.status {
                                ui.add_space(8.0);
                                ui.horizontal_wrapped(|ui| {
                                    if st.busy { ui.spinner(); }
                                    ui.label(RichText::new(status).size(12.0).color(if st.error { p.bad } else { p.accent2 }));
                                });
                            }
                        });
                },
                |ui| {
                    ui.add_enabled_ui(can_go, |ui| {
                        if widgets::btn_primary(ui, Some(icon::UPLOAD), if st.busy { "Importing…" } else { "Import" }, 32.0, p).clicked() {
                            run_import = true;
                        }
                    });
                    if !st.busy && widgets::btn(ui, None, "Cancel", 32.0, p).clicked() {
                        cancelled = true;
                    }
                },
            );
            if enter_submit && can_go {
                run_import = true;
            }
            if run_import {
                st.busy = true;
                st.error = false;
                st.status = Some("Fetching metadata…".into());
                app.start_import(ctx, st.clone());
                keep = Some(Modal::Import(st));
            } else if !close && !cancelled {
                keep = Some(Modal::Import(st));
            }
        }
        Modal::PlaylistDetail(st) => {
            let mut do_import = false;
            let mut open_ext = false;
            let mut play_one: Option<crate::youtube::OnlineTrack> = None;
            let title = st.hit.title.clone();
            let close = widgets::modal_frame(ctx, "pl-detail", &title, Vec2::new(620.0, 500.0), p, |ui| {
                ui.horizontal(|ui| {
                    let (ar, _) = ui.allocate_exact_size(Vec2::splat(72.0), egui::Sense::hover());
                    let tex = if !st.hit.thumbnail.is_empty() {
                        app.textures.get(ctx, TexKind::RowThumb, &st.hit.thumbnail)
                    } else {
                        None
                    };
                    widgets::paint_cover(ui, ar, tex, 8.0, icon::PLAYLIST, p);
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&st.hit.author).size(13.0).color(p.tx2));
                        let sub = if !st.tracks.is_empty() {
                            format!("Showing {} preview tracks", st.tracks.len())
                        } else if st.hit.count > 0 {
                            format!("{} tracks", st.hit.count)
                        } else {
                            "YouTube playlist".into()
                        };
                        ui.label(RichText::new(sub).size(11.5).color(p.tx3));
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if widgets::btn_primary(ui, Some(icon::UPLOAD), "Import playlist", 30.0, p).clicked() {
                                do_import = true;
                            }
                            if widgets::btn(ui, Some(icon::ARROW_UP_RIGHT), "Open on YouTube", 30.0, p).clicked() {
                                open_ext = true;
                            }
                        });
                    });
                });
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(6.0);
                if st.loading {
                    ui.horizontal(|ui| { ui.spinner(); ui.label("Loading playlist preview…"); });
                } else if let Some(err) = &st.error {
                    ui.label(RichText::new(err).color(p.bad));
                } else {
                    egui::ScrollArea::vertical().id_salt("pl-det-list").auto_shrink([false, false]).show(ui, |ui| {
                        for (i, t) in st.tracks.iter().enumerate() {
                            let w = ui.available_width();
                            let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 36.0), egui::Sense::click());
                            if resp.hovered() {
                                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                ui.painter().rect_filled(rect, CornerRadius::same(6), p.btn_bg_hover);
                            }
                            ui.painter().text(egui::Pos2::new(rect.left() + 14.0, rect.center().y), egui::Align2::CENTER_CENTER, format!("{}", i + 1), egui::FontId::monospace(10.5), p.tx3);
                            let dur_reserve = if t.duration_secs > 0 { 54.0 } else { 12.0 };
                            let tx_w = (rect.right() - (rect.left() + 30.0) - dur_reserve).max(60.0);
                            widgets::paint_text_elided(ui, egui::Pos2::new(rect.left() + 30.0, rect.center().y - 6.0), egui::Align2::LEFT_CENTER, &t.title, egui::FontId::proportional(12.2), p.tx1, tx_w);
                            widgets::paint_text_elided(ui, egui::Pos2::new(rect.left() + 30.0, rect.center().y + 7.5), egui::Align2::LEFT_CENTER, &t.artist, egui::FontId::proportional(10.5), p.tx3, tx_w);
                            if t.duration_secs > 0 {
                                widgets::paint_text_crisp(ui.painter(), egui::Pos2::new(rect.right() - 10.0, rect.center().y), egui::Align2::RIGHT_CENTER, &format_time(t.duration_secs as f64), egui::FontId::monospace(10.5), p.tx3);
                            }
                            if resp.clicked() {
                                play_one = Some(t.clone());
                            }
                        }
                    });
                }
            });
            if do_import {
                app.open_import_modal(&st.hit.url);
                return;
            }
            if open_ext {
                let _ = open::that(&st.hit.url);
            }
            if let Some(tr) = play_one {
                app.play_online_track(ctx, tr);
            }
            if !close {
                keep = Some(Modal::PlaylistDetail(st));
            }
        }
        Modal::PlaylistVisual(mut st) => {
            let mut save = false;
            let mut cancelled = false;
            let close = widgets::modal_frame_with_footer(
                ctx,
                "pl-visual",
                "Playlist appearance",
                Vec2::new(500.0, 396.0),
                p,
                |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("plv-scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            widgets::setting_row(ui, "Cover mode", Some("First track, last track, or custom image"), p, |ui| {
                                egui::ComboBox::from_id_salt("plv-mode")
                                    .selected_text(&st.cover_mode)
                                    .width(140.0)
                                    .show_ui(ui, |ui| {
                                        for (v, l) in [("first", "First track"), ("last", "Last track"), ("custom", "Custom image")] {
                                            if ui.selectable_label(st.cover_mode == v, l).clicked() {
                                                st.cover_mode = v.into();
                                            }
                                        }
                                    });
                            });
                            let img_hint = if st.image.is_empty() {
                                "None".to_string()
                            } else {
                                widgets::truncate(&st.image, 42)
                            };
                            widgets::setting_row(ui, "Custom cover image", Some(&img_hint), p, |ui| {
                                if !st.image.is_empty() && widgets::btn(ui, Some(icon::CLOSE), "Clear", 26.0, p).clicked() {
                                    st.image.clear();
                                }
                                if widgets::btn(ui, Some(icon::PICTURE), "Choose…", 26.0, p).clicked() {
                                    if let Some(fp) = rfd::FileDialog::new().add_filter("Images", &["png", "jpg", "jpeg", "webp"]).pick_file() {
                                        st.image = fp.to_string_lossy().to_string();
                                        st.cover_mode = "custom".into();
                                    }
                                }
                            });
                            let ban_hint = if st.banner_image.is_empty() {
                                "None".to_string()
                            } else {
                                widgets::truncate(&st.banner_image, 42)
                            };
                            widgets::setting_row(ui, "Header banner image", Some(&ban_hint), p, |ui| {
                                if !st.banner_image.is_empty() && widgets::btn(ui, Some(icon::CLOSE), "Clear", 26.0, p).clicked() {
                                    st.banner_image.clear();
                                }
                                if widgets::btn(ui, Some(icon::PICTURE), "Choose…", 26.0, p).clicked() {
                                    if let Some(fp) = rfd::FileDialog::new().add_filter("Images", &["png", "jpg", "jpeg", "webp"]).pick_file() {
                                        st.banner_image = fp.to_string_lossy().to_string();
                                    }
                                }
                            });
                            widgets::setting_row(ui, "Image opacity", None, p, |ui| {
                                ui.label(RichText::new(format!("{}%", st.image_opacity)).size(12.0).color(p.tx2));
                                let mut v = st.image_opacity as f32;
                                if widgets::sleek_slider(ui, "plv-op", &mut v, 10.0, 100.0, 130.0, 11.0, p).0 {
                                    st.image_opacity = v.round().clamp(10.0, 100.0) as u8;
                                }
                            });
                        });
                },
                |ui| {
                    if widgets::btn_primary(ui, Some(icon::CHECK), "Save", 30.0, p).clicked() {
                        save = true;
                    }
                    if widgets::btn(ui, None, "Cancel", 30.0, p).clicked() {
                        cancelled = true;
                    }
                },
            );
            if save {
                app.apply_playlist_visual(st);
            } else if !close && !cancelled {
                keep = Some(Modal::PlaylistVisual(st));
            }
        }
        Modal::Duplicates(mut st) => {
            let mut run_del_exact = false;
            let mut run_del_smart = false;
            let mut trigger_exact_scan = false;
            let mut trigger_smart_scan = false;
            let mut preview_path: Option<String> = None;
            let playlists_snap: Vec<(String, String)> = app
                .playlists
                .iter()
                .map(|pl| (pl.id.clone(), pl.name.clone()))
                .collect();

            let close = widgets::modal_frame(
                ctx,
                "dup-modal",
                "Anti-Duplicates Center",
                Vec2::new(720.0, 540.0),
                p,
                |ui| {
                    // Mode switcher: Exact (SHA-256) vs Advanced (Same song · different videos)
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                        if widgets::seg_pill(
                            ui,
                            Some(icon::SHIELD_CHECK),
                            "Exact files (SHA-256)",
                            st.tab == crate::app::DupTab::Exact,
                            28.0,
                            p,
                        )
                        .clicked()
                            && st.tab != crate::app::DupTab::Exact
                        {
                            st.tab = crate::app::DupTab::Exact;
                            if st.groups.is_empty() && !st.loading {
                                trigger_exact_scan = true;
                            }
                        }
                        if widgets::seg_pill(
                            ui,
                            Some(icon::SPARKLE),
                            "Advanced · Same song (different videos)",
                            st.tab == crate::app::DupTab::Advanced,
                            28.0,
                            p,
                        )
                        .clicked()
                            && st.tab != crate::app::DupTab::Advanced
                        {
                            st.tab = crate::app::DupTab::Advanced;
                            if !st.smart_scanned && !st.smart_loading {
                                trigger_smart_scan = true;
                            }
                        }
                    });
                    ui.add_space(8.0);

                    match st.tab {
                        crate::app::DupTab::Exact => {
                            if st.loading {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label("Hashing audio files (SHA-256 via cap-std)…");
                                });
                                return;
                            }
                            if let Some(err) = &st.error {
                                ui.label(RichText::new(err).color(p.bad));
                                return;
                            }
                            if st.groups.is_empty() {
                                ui.add_space(24.0);
                                ui.vertical_centered(|ui| {
                                    widgets::paint_icon_box(ui, icon::SHIELD_CHECK, 32.0, 38.0, p.good);
                                    ui.add_space(8.0);
                                    ui.label(RichText::new("No exact duplicate audio files found!").font(theme::bold(14.0)).color(p.tx1));
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new("Try \"Advanced · Same song\" above to catch the same music from different YouTube videos.")
                                            .size(11.5)
                                            .color(p.tx2),
                                    );
                                });
                                return;
                            }
                            let reclaim: u64 = st.groups.iter().map(|g| g.bytes * (g.paths.len().saturating_sub(1) as u64)).sum();
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("{} duplicate groups · reclaimable {}", st.groups.len(), format_bytes(reclaim)))
                                        .size(12.5)
                                        .color(p.tx2),
                                );
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if widgets::btn_danger(ui, Some(icon::TRASH), "Delete duplicates", 30.0, p).clicked() {
                                        run_del_exact = true;
                                    }
                                });
                            });
                            ui.add_space(8.0);
                            egui::ScrollArea::vertical().id_salt("dup-scroll").auto_shrink([false, false]).show(ui, |ui| {
                                for (gi, g) in st.groups.iter().enumerate() {
                                    let keep_idx = st.keep_idx.get(gi).copied().unwrap_or(0);
                                    egui::Frame::new()
                                        .fill(p.card_fill())
                                        .stroke(Stroke::new(1.0, p.border))
                                        .corner_radius(CornerRadius::same(8))
                                        .inner_margin(egui::Margin::same(10))
                                        .show(ui, |ui| {
                                            ui.label(
                                                RichText::new(format!("Group {} · {} each", gi + 1, format_bytes(g.bytes)))
                                                    .font(theme::bold(12.0))
                                                    .color(p.accent2),
                                            );
                                            for (pi, path) in g.paths.iter().enumerate() {
                                                let is_keep = pi == keep_idx;
                                                ui.horizontal(|ui| {
                                                    if ui.radio(is_keep, "").clicked() {
                                                        if gi < st.keep_idx.len() {
                                                            st.keep_idx[gi] = pi;
                                                        }
                                                    }
                                                    let tag = if is_keep { "KEEP" } else { "REMOVE" };
                                                    widgets::badge(ui, tag, if is_keep { p.good } else { p.bad }, p);
                                                    ui.label(RichText::new(widgets::truncate(path, 74)).size(11.5).color(p.tx1));
                                                });
                                            }
                                        });
                                    ui.add_space(6.0);
                                }
                            });
                        }
                        crate::app::DupTab::Advanced => {
                            // Controls: scope playlist + audio fingerprint toggle + rescan
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                                let scope_lbl = st
                                    .smart_scope_playlist
                                    .as_ref()
                                    .and_then(|pid| playlists_snap.iter().find(|(id, _)| id == pid).map(|(_, n)| n.as_str()))
                                    .unwrap_or("All library & playlists");
                                egui::ComboBox::from_id_salt("smart-dup-scope")
                                    .selected_text(widgets::truncate(scope_lbl, 24))
                                    .width(190.0)
                                    .show_ui(ui, |ui| {
                                        if ui.selectable_value(&mut st.smart_scope_playlist, None, "All library & playlists").clicked() {
                                            trigger_smart_scan = true;
                                        }
                                        for (pid, pname) in &playlists_snap {
                                            if ui
                                                .selectable_value(&mut st.smart_scope_playlist, Some(pid.clone()), pname)
                                                .clicked()
                                            {
                                                trigger_smart_scan = true;
                                            }
                                        }
                                    });
                                if widgets::seg_pill(
                                    ui,
                                    Some(icon::HEADPHONES),
                                    "Audio fingerprint (local)",
                                    st.smart_include_audio_fp,
                                    26.0,
                                    p,
                                )
                                .on_hover_text("Also compares perceptual spectral fingerprints on local files to catch same song even with different titles")
                                .clicked()
                                {
                                    st.smart_include_audio_fp = !st.smart_include_audio_fp;
                                    trigger_smart_scan = true;
                                }
                                ui.add_enabled_ui(!st.smart_loading, |ui| {
                                    if widgets::btn(ui, Some(icon::REFRESH), "Rescan", 26.0, p).clicked() {
                                        trigger_smart_scan = true;
                                    }
                                });
                            });
                            ui.add_space(6.0);

                            if st.smart_loading {
                                ctx.request_repaint_after(std::time::Duration::from_millis(80));
                                let (phase, done, total) = st
                                    .smart_progress
                                    .as_ref()
                                    .map(|pr| pr.snapshot())
                                    .unwrap_or_else(|| ("Preparing scan…".to_string(), 0, 1));
                                let frac = if total > 0 {
                                    (done as f32 / total as f32).clamp(0.0, 1.0)
                                } else {
                                    0.0
                                };
                                let pct = (frac * 100.0).round() as u32;
                                ui.add_space(28.0);
                                ui.vertical_centered(|ui| {
                                    ui.add(egui::Spinner::new().size(22.0));
                                    ui.add_space(10.0);
                                    ui.label(
                                        RichText::new(&phase)
                                            .font(theme::bold(13.0))
                                            .color(p.tx1),
                                    );
                                    ui.add_space(8.0);
                                    let bar_w = (ui.available_width() - 80.0).clamp(220.0, 440.0);
                                    let (bar_rect, _) = ui.allocate_exact_size(Vec2::new(bar_w, 10.0), egui::Sense::hover());
                                    ui.painter().rect_filled(bar_rect, CornerRadius::same(5), p.btn_bg);
                                    if frac > 0.0 {
                                        let fill_w = (bar_rect.width() * frac).max(8.0).min(bar_rect.width());
                                        let fill_rect = egui::Rect::from_min_size(bar_rect.min, Vec2::new(fill_w, bar_rect.height()));
                                        ui.painter().rect_filled(fill_rect, CornerRadius::same(5), p.accent);
                                    }
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new(if total > 1 {
                                            format!("{pct}% ({done} / {total})")
                                        } else {
                                            format!("{pct}%")
                                        })
                                        .size(11.5)
                                        .color(p.tx3),
                                    );
                                });
                                return;
                            }

                            if st.smart_groups.is_empty() {
                                ui.add_space(28.0);
                                ui.vertical_centered(|ui| {
                                    widgets::paint_icon_box(ui, icon::SHIELD_CHECK, 32.0, 38.0, p.good);
                                    ui.add_space(8.0);
                                    ui.label(
                                        RichText::new("No cross-video duplicate songs found!")
                                            .font(theme::bold(14.0))
                                            .color(p.tx1),
                                    );
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new("Covers, remixes, live, nightcore & instrumental versions are safely kept separate.")
                                            .size(11.3)
                                            .color(p.tx3),
                                    );
                                });
                                return;
                            }

                            let selected_count: usize = st
                                .smart_groups
                                .iter()
                                .flat_map(|g| g.items.iter())
                                .filter(|it| it.remove)
                                .count();

                            // Deletion mode & Apply button bar
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                                if widgets::seg_pill(
                                    ui,
                                    Some(icon::TRASH),
                                    "Remove & delete local files",
                                    st.smart_delete_local_files,
                                    26.0,
                                    p,
                                )
                                .clicked()
                                {
                                    st.smart_delete_local_files = true;
                                }
                                if widgets::seg_pill(
                                    ui,
                                    Some(icon::PLAYLIST),
                                    "Playlists only (keep files)",
                                    !st.smart_delete_local_files,
                                    26.0,
                                    p,
                                )
                                .clicked()
                                {
                                    st.smart_delete_local_files = false;
                                }
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.add_enabled_ui(selected_count > 0, |ui| {
                                        if widgets::btn_danger(
                                            ui,
                                            Some(icon::TRASH),
                                            &format!("Remove selected ({selected_count})"),
                                            28.0,
                                            p,
                                        )
                                        .clicked()
                                        {
                                            run_del_smart = true;
                                        }
                                    });
                                });
                            });
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(format!(
                                    "{} song group(s) detected · Click KEEP / REMOVE on each video to choose what to keep (playlist slots, favorites & plays migrate to the kept copy).",
                                    st.smart_groups.len()
                                ))
                                .size(10.8)
                                .color(p.tx3),
                            );
                            ui.add_space(6.0);

                            egui::ScrollArea::vertical()
                                .id_salt("smart-dup-scroll")
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    for (gi, g) in st.smart_groups.iter_mut().enumerate() {
                                        egui::Frame::new()
                                            .fill(p.card_fill())
                                            .stroke(Stroke::new(1.0, p.border))
                                            .corner_radius(CornerRadius::same(9))
                                            .inner_margin(egui::Margin::same(10))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    ui.label(
                                                        RichText::new(format!("Song #{}", gi + 1))
                                                            .font(theme::bold(12.2))
                                                            .color(p.accent2),
                                                    );
                                                    let badge_col = match g.match_kind {
                                                        crate::smart_dedup::SmartMatchKind::SameVideo => p.good,
                                                        crate::smart_dedup::SmartMatchKind::Hybrid => p.accent2,
                                                        crate::smart_dedup::SmartMatchKind::Audio => p.warn,
                                                        crate::smart_dedup::SmartMatchKind::Metadata => p.accent,
                                                    };
                                                    widgets::badge(
                                                        ui,
                                                        &format!("{} · {}%", g.match_kind.label(), g.confidence),
                                                        badge_col,
                                                        p,
                                                    );
                                                    ui.label(RichText::new(&g.reason).size(10.8).color(p.tx3));
                                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                        let all_kept = g.items.iter().all(|it| !it.remove);
                                                        if widgets::btn(
                                                            ui,
                                                            None,
                                                            if all_kept { "Reset" } else { "Keep all" },
                                                            22.0,
                                                            p,
                                                        )
                                                        .clicked()
                                                        {
                                                            if all_kept {
                                                                for (idx, it) in g.items.iter_mut().enumerate() {
                                                                    it.remove = idx > 0;
                                                                }
                                                            } else {
                                                                for it in &mut g.items {
                                                                    it.remove = false;
                                                                }
                                                            }
                                                        }
                                                    });
                                                });
                                                ui.add_space(6.0);

                                                for it in &mut g.items {
                                                    ui.horizontal(|ui| {
                                                        let pill_lbl = if it.remove { "REMOVE" } else { "KEEP" };
                                                        let pill_col = if it.remove { p.bad } else { p.good };
                                                        if widgets::seg_pill(ui, None, pill_lbl, !it.remove, 24.0, p)
                                                            .on_hover_text("Click to toggle KEEP / REMOVE")
                                                            .clicked()
                                                        {
                                                            it.remove = !it.remove;
                                                        }
                                                        if widgets::icon_btn(ui, icon::PLAY, 24.0, 11.0, false, true, p)
                                                            .on_hover_text("Listen to this version")
                                                            .clicked()
                                                        {
                                                            preview_path = Some(it.path.clone());
                                                        }
                                                        ui.vertical(|ui| {
                                                            ui.spacing_mut().item_spacing.y = 1.0;
                                                            ui.horizontal_wrapped(|ui| {
                                                                ui.label(
                                                                    RichText::new(widgets::truncate(&it.title, 56))
                                                                        .font(theme::bold(11.8))
                                                                        .color(if it.remove { p.tx2 } else { p.tx1 }),
                                                                );
                                                                let src_tag = if it.is_online {
                                                                    format!("YouTube · {}", it.yt_id.as_deref().unwrap_or("online"))
                                                                } else {
                                                                    format!("Local .{} · {}", it.ext, format_bytes(it.file_bytes))
                                                                };
                                                                widgets::badge(ui, &src_tag, if it.is_online { p.tx3 } else { pill_col }, p);
                                                            });
                                                            let mut meta = format!(
                                                                "{} · {}",
                                                                widgets::truncate(&it.artist, 30),
                                                                format_time(it.duration_secs as f64)
                                                            );
                                                            if it.play_count > 0 {
                                                                meta.push_str(&format!(" · {} play(s)", it.play_count));
                                                            }
                                                            if it.is_favorite {
                                                                meta.push_str(" · ♥");
                                                            }
                                                            if !it.playlists.is_empty() {
                                                                meta.push_str(" · in: ");
                                                                meta.push_str(&widgets::truncate(&it.playlists.join(", "), 38));
                                                            }
                                                            ui.label(RichText::new(meta).size(10.5).color(p.tx3));
                                                        });
                                                    });
                                                    ui.add_space(4.0);
                                                }
                                            });
                                        ui.add_space(6.0);
                                    }
                                });
                        }
                    }
                },
            );

            if let Some(pp) = preview_path {
                app.preview_track_path(ctx, &pp);
            }
            if run_del_exact {
                app.execute_duplicate_deletions(ctx, st);
            } else if run_del_smart {
                app.execute_smart_duplicate_cleanup(ctx, st);
            } else if !close {
                let scope_for_scan = st.smart_scope_playlist.clone();
                let fp_for_scan = st.smart_include_audio_fp;
                keep = Some(Modal::Duplicates(st));
                if trigger_exact_scan {
                    app.modal = keep.take();
                    app.start_exact_duplicates_scan(ctx);
                    keep = app.modal.take();
                }
                if trigger_smart_scan {
                    app.modal = keep.take();
                    app.start_smart_duplicates_scan(ctx, scope_for_scan, fp_for_scan);
                    keep = app.modal.take();
                }
            }
        }
        Modal::AlternativePicker(st) => {
            let mut chosen: Option<crate::youtube::OnlineTrack> = None;
            let title = format!("Alternative source — {}", widgets::truncate(&st.source_title, 36));
            let close = widgets::modal_frame(ctx, "alt-modal", &title, Vec2::new(560.0, 440.0), p, |ui| {
                if st.loading {
                    ui.horizontal(|ui| { ui.spinner(); ui.label("Searching matching public YouTube sources…"); });
                    return;
                }
                if let Some(err) = &st.error {
                    ui.label(RichText::new(err).color(p.bad));
                    return;
                }
                if st.candidates.is_empty() {
                    ui.label(RichText::new("No matching alternatives found.").color(p.tx2));
                    return;
                }
                egui::ScrollArea::vertical().id_salt("alt-scroll").auto_shrink([false, false]).show(ui, |ui| {
                    for cand in &st.candidates {
                        let w = ui.available_width();
                        let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 48.0), egui::Sense::click());
                        if resp.hovered() {
                            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                            ui.painter().rect_filled(rect, CornerRadius::same(7), p.btn_bg_hover);
                        }
                        ui.painter().rect_stroke(rect, CornerRadius::same(7), Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
                        let tx_w = (rect.width() - 24.0).max(80.0);
                        widgets::paint_text_elided(ui, egui::Pos2::new(rect.left() + 12.0, rect.center().y - 7.5), egui::Align2::LEFT_CENTER, &cand.title, theme::bold(12.2), p.tx1, tx_w);
                        let meta = format!("{} · {}", cand.artist, format_time(cand.duration_secs as f64));
                        widgets::paint_text_elided(ui, egui::Pos2::new(rect.left() + 12.0, rect.center().y + 8.0), egui::Align2::LEFT_CENTER, &meta, egui::FontId::proportional(11.0), p.tx2, tx_w);
                        if resp.clicked() {
                            chosen = Some(cand.clone());
                        }
                        ui.add_space(4.0);
                    }
                });
            });
            if let Some(c) = chosen {
                app.apply_alternative_source(ctx, &st.source_path, c);
            } else if !close {
                keep = Some(Modal::AlternativePicker(st));
            }
        }
        Modal::AddToPlaylist(track) => {
            let mut chosen_pl: Option<String> = None;
            let mut create_new = false;
            let close = widgets::modal_frame_with_footer(
                ctx,
                "add-pl",
                "Add to playlist",
                Vec2::new(400.0, 420.0),
                p,
                |ui| {
                    ui.add(egui::Label::new(RichText::new(widgets::truncate(&track.title, 56)).font(theme::bold(13.0)).color(p.tx1)).wrap());
                    ui.add(egui::Label::new(RichText::new(&track.artist).size(11.5).color(p.tx2)).wrap());
                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(6.0);
                    egui::ScrollArea::vertical().id_salt("add-pl-scroll").auto_shrink([false, false]).show(ui, |ui| {
                        for pl in &app.playlists {
                            if widgets::btn(ui, Some(icon::PLAYLIST), &format!("{} ({})", pl.name, pl.paths.len()), 32.0, p).clicked() {
                                chosen_pl = Some(pl.id.clone());
                            }
                            ui.add_space(3.0);
                        }
                        if app.playlists.is_empty() {
                            ui.label(RichText::new("No playlists yet.").size(12.0).color(p.tx3));
                        }
                    });
                },
                |ui| {
                    if widgets::btn_primary(ui, Some(icon::PLUS), "New playlist…", 30.0, p).clicked() {
                        create_new = true;
                    }
                },
            );
            if let Some(pid) = chosen_pl {
                app.add_online_to_library(&track, false);
                app.add_track_to_playlist(&pid, &format!("yt:{}", track.id));
            } else if create_new {
                app.open_new_playlist_modal();
                return;
            } else if !close {
                keep = Some(Modal::AddToPlaylist(track));
            }
        }
        Modal::FavoriteChoice(mut st) => {
            let playlists_snap: Vec<(String, String)> = app
                .playlists
                .iter()
                .map(|pl| (pl.id.clone(), pl.name.clone()))
                .collect();
            let is_global = app.favorites.is_global(&st.track_path);
            let sel_pl_id = st.selected_playlist_id.clone();
            let sel_pl_name = sel_pl_id
                .as_deref()
                .and_then(|id| playlists_snap.iter().find(|(pid, _)| pid == id).map(|(_, n)| n.clone()));
            let is_local = sel_pl_id
                .as_deref()
                .is_some_and(|id| app.favorites.is_in_playlist(id, &st.track_path));

            let mut choice: Option<&'static str> = None;
            let modal_h = if playlists_snap.is_empty() {
                292.0
            } else {
                let picker_extra = if st.from_active_playlist { 0.0 } else { 38.0 };
                let remove_extra = if is_global || is_local { 42.0 } else { 0.0 };
                392.0 + picker_extra + remove_extra
            };
            let close = widgets::modal_frame(
                ctx,
                "fav-choice-modal",
                "Add to favorites",
                Vec2::new(460.0, modal_h),
                p,
                |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("fav-choice-scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                widgets::paint_icon_box(
                                    ui,
                                    if is_global || is_local { icon::HEART_FILL } else { icon::HEART },
                                    16.0,
                                    20.0,
                                    p.accent2,
                                );
                                ui.vertical(|ui| {
                                    ui.add(egui::Label::new(RichText::new(widgets::truncate(&st.track_title, 48)).font(theme::bold(14.0)).color(p.tx1)).wrap());
                                    if !st.track_artist.is_empty() {
                                        ui.add(egui::Label::new(RichText::new(widgets::truncate(&st.track_artist, 52)).size(11.5).color(p.tx2)).wrap());
                                    }
                                });
                            });
                            ui.add_space(6.0);
                            ui.horizontal_wrapped(|ui| {
                                if is_global {
                                    widgets::badge(ui, "Global favorite", p.good, p);
                                }
                                if let Some(ref pname) = sel_pl_name {
                                    if is_local {
                                        widgets::badge(ui, &format!("In {pname}"), p.accent2, p);
                                    }
                                }
                                if !is_global && !is_local {
                                    ui.label(RichText::new("Choose where to save this favorite:").size(12.0).color(p.tx2));
                                }
                            });

                            if !playlists_snap.is_empty() && !st.from_active_playlist {
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Target playlist:").size(12.0).color(p.tx2));
                                    let cur_label = sel_pl_name.clone().unwrap_or_else(|| "Select…".into());
                                    egui::ComboBox::from_id_salt("fav-pl-pick")
                                        .selected_text(widgets::truncate(&cur_label, 28))
                                        .width(230.0)
                                        .show_ui(ui, |ui| {
                                            for (pid, pname) in &playlists_snap {
                                                let active = st.selected_playlist_id.as_deref() == Some(pid.as_str());
                                                if ui.selectable_label(active, pname).clicked() {
                                                    st.selected_playlist_id = Some(pid.clone());
                                                }
                                            }
                                        });
                                });
                            }

                            ui.add_space(12.0);
                            let full_w = ui.available_width();
                            let opt_btn = |ui: &mut egui::Ui, ico: &str, title: &str, sub: &str, active: bool| -> bool {
                                let (r, resp) = ui.allocate_exact_size(Vec2::new(full_w, 42.0), egui::Sense::click());
                                if resp.hovered() {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                                let cr = CornerRadius::same(9);
                                let fill = if resp.hovered() {
                                    p.btn_bg_hover
                                } else if active {
                                    with_alpha(p.accent, 34)
                                } else {
                                    p.card_fill()
                                };
                                let bd = if active { p.btn_bd_active } else if resp.hovered() { p.btn_bd_hover } else { p.border };
                                ui.painter().rect_filled(r, cr, fill);
                                ui.painter().rect_stroke(r, cr, Stroke::new(1.0, bd), egui::StrokeKind::Inside);
                                widgets::paint_icon_centered(
                                    ui.painter(),
                                    egui::Pos2::new(r.left() + 18.0, r.center().y),
                                    ico,
                                    15.0,
                                    if active || resp.hovered() { p.accent2 } else { p.tx2 },
                                );
                                let tx_w = (r.width() - 48.0).max(80.0);
                                widgets::paint_text_elided(
                                    ui,
                                    egui::Pos2::new(r.left() + 36.0, r.center().y - 7.0),
                                    egui::Align2::LEFT_CENTER,
                                    title,
                                    theme::bold(12.8),
                                    p.tx1,
                                    tx_w,
                                );
                                widgets::paint_text_elided(
                                    ui,
                                    egui::Pos2::new(r.left() + 36.0, r.center().y + 8.5),
                                    egui::Align2::LEFT_CENTER,
                                    sub,
                                    egui::FontId::proportional(10.8),
                                    p.tx2,
                                    tx_w,
                                );
                                resp.clicked()
                            };

                            if opt_btn(
                                ui,
                                icon::GLOBE,
                                if is_global { "Global (already saved — remove)" } else { "Global favorites" },
                                "Available everywhere across your library",
                                is_global,
                            ) {
                                choice = Some("global");
                            }
                            ui.add_space(6.0);
                            if let Some(ref pname) = sel_pl_name {
                                let pl_title = if is_local {
                                    format!("Playlist \"{}\" (already saved — remove)", widgets::truncate(pname, 20))
                                } else if st.from_active_playlist {
                                    format!("Current playlist ({})", widgets::truncate(pname, 24))
                                } else {
                                    format!("Playlist \"{}\"", widgets::truncate(pname, 26))
                                };
                                if opt_btn(
                                    ui,
                                    icon::PLAYLIST,
                                    &pl_title,
                                    "Saved locally for this playlist only",
                                    is_local,
                                ) {
                                    choice = Some("playlist");
                                }
                                ui.add_space(6.0);
                                if opt_btn(
                                    ui,
                                    icon::HEART_FILL,
                                    "Both (Global + Playlist)",
                                    "Favorite in your library AND inside this playlist",
                                    is_global && is_local,
                                ) {
                                    choice = Some("both");
                                }
                            }

                            if is_global || is_local {
                                ui.add_space(10.0);
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if widgets::btn_danger(ui, Some(icon::TRASH), "Remove favorite", 28.0, p).clicked() {
                                        choice = Some("remove");
                                    }
                                });
                            }
                        });
                },
            );
            match choice {
                Some("global") => {
                    let next = !is_global;
                    app.set_track_favorite(&st.track_path, Some(next), None);
                    app.toast(if next { "Added to Global favorites" } else { "Removed from Global favorites" }, false);
                }
                Some("playlist") => {
                    if let Some(ref pid) = sel_pl_id {
                        let next = !is_local;
                        app.set_track_favorite(&st.track_path, None, Some((pid.as_str(), next)));
                        let pname = sel_pl_name.unwrap_or_else(|| "playlist".into());
                        app.toast(
                            if next { format!("Added to favorites ({pname})") } else { format!("Removed from favorites ({pname})") },
                            false,
                        );
                    }
                }
                Some("both") => {
                    if let Some(ref pid) = sel_pl_id {
                        app.set_track_favorite(&st.track_path, Some(true), Some((pid.as_str(), true)));
                        app.toast("Added to Global & playlist favorites", false);
                    } else {
                        app.set_track_favorite(&st.track_path, Some(true), None);
                        app.toast("Added to Global favorites", false);
                    }
                }
                Some("remove") => {
                    app.set_track_favorite(
                        &st.track_path,
                        Some(false),
                        sel_pl_id.as_deref().map(|id| (id, false)),
                    );
                    app.toast("Removed from favorites", false);
                }
                _ if !close => {
                    keep = Some(Modal::FavoriteChoice(st));
                }
                _ => {}
            }
        }
        Modal::Setup => {
            let mut finish = false;
            let close = widgets::modal_frame_with_footer(
                ctx,
                "setup-modal",
                "Welcome to Music Player",
                Vec2::new(520.0, 410.0),
                p,
                |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("setup-scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.label(RichText::new("Native local-first audio player — zero WebView2, low RAM/GPU.").size(13.0).color(p.tx2));
                            ui.add_space(12.0);
                            ui.label(RichText::new("1. Choose your music folder").font(theme::bold(13.5)).color(p.tx1));
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                if widgets::btn_primary(ui, Some(icon::FOLDER), "Add folder…", 32.0, p).clicked() {
                                    app.pick_and_add_source_folder(ctx);
                                }
                                ui.label(RichText::new(format!("{} folders · {} tracks", app.folders.len(), app.tracks.len())).size(12.0).color(p.tx2));
                            });
                            ui.add_space(14.0);
                            ui.label(RichText::new("2. Pick a theme & accent").font(theme::bold(13.5)).color(p.tx1));
                            ui.add_space(6.0);
                            ui.horizontal_wrapped(|ui| {
                                for &(k, l) in THEME_PRESETS.iter().take(5) {
                                    if widgets::btn_active(ui, None, l, 28.0, app.settings.theme == k, p).clicked() {
                                        app.settings.theme = k.into();
                                        app.apply_settings_effects(ctx);
                                    }
                                }
                            });
                            ui.add_space(6.0);
                            ui.horizontal_wrapped(|ui| {
                                for &(k, name, a, _) in ACCENT_PRESETS {
                                    let col = theme::hex(a);
                                    let (r, resp) = ui.allocate_exact_size(Vec2::splat(24.0), egui::Sense::click());
                                    ui.painter().circle_filled(r.center(), 9.0, col);
                                    if app.settings.accent == k {
                                        ui.painter().circle_stroke(r.center(), 11.5, Stroke::new(2.0, p.tx1));
                                    }
                                    if resp.on_hover_text(name).clicked() {
                                        app.settings.accent = k.into();
                                        app.apply_settings_effects(ctx);
                                    }
                                }
                            });
                        });
                },
                |ui| {
                    if widgets::btn_primary(ui, Some(icon::CHECK), "Get started", 32.0, p).clicked() {
                        finish = true;
                    }
                },
            );
            if finish || close {
                app.settings.setup_done = true;
                app.save_settings_debounced();
            } else {
                keep = Some(Modal::Setup);
            }
        }
        Modal::Prompt { title, hint, mut value, confirm_label, action, mut first_focus } => {
            let mut submit = false;
            let mut cancelled = false;
            let mut enter_submit = false;
            let can_submit = !value.trim().is_empty();
            let close = widgets::modal_frame_with_footer(
                ctx,
                "prompt-modal",
                &title,
                Vec2::new(440.0, 204.0),
                p,
                |ui| {
                    ui.add_space(4.0);
                    let w = ui.available_width();
                    let (resp, _) = widgets::text_input(ui, "prompt-in", &mut value, &hint, w, 36.0, None, false, p);
                    if first_focus {
                        resp.request_focus();
                        first_focus = false;
                    }
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        enter_submit = true;
                    }
                },
                |ui| {
                    ui.add_enabled_ui(can_submit, |ui| {
                        if widgets::btn_primary(ui, Some(icon::CHECK), &confirm_label, 30.0, p).clicked() {
                            submit = true;
                        }
                    });
                    if widgets::btn(ui, None, "Cancel", 30.0, p).clicked() {
                        cancelled = true;
                    }
                },
            );
            if enter_submit && !value.trim().is_empty() {
                submit = true;
            }
            if submit {
                let v = value.trim().to_string();
                if !v.is_empty() {
                    match action {
                        PromptAction::NewPlaylist => app.create_playlist(v),
                        PromptAction::RenamePlaylist(id) => app.rename_playlist(&id, v),
                        PromptAction::ManualSourceFolder => app.add_source_folder(ctx, v),
                    }
                }
            } else if !close && !cancelled {
                keep = Some(Modal::Prompt { title, hint, value, confirm_label, action, first_focus });
            }
        }
        Modal::Confirm { title, message, confirm_label, danger, action } => {
            let mut confirmed = false;
            let mut cancelled = false;
            let modal_w = 480.0f32;
            let wrap_w = (modal_w - 42.0).max(240.0);
            let (headline, detail_opt) = match message.split_once('\n') {
                Some((h, d)) if !d.trim().is_empty() => (h.trim(), Some(d.trim())),
                _ => (message.as_str(), None),
            };
            let head_h = ctx.fonts_mut(|f| {
                let mut job = egui::text::LayoutJob::simple(
                    headline.to_string(),
                    egui::FontId::proportional(13.0),
                    p.tx1,
                    wrap_w,
                );
                job.wrap.break_anywhere = true;
                f.layout_job(job).size().y
            });
            let detail_h = detail_opt
                .map(|d| {
                    let h = ctx.fonts_mut(|f| {
                        let mut job = egui::text::LayoutJob::simple(
                            d.to_string(),
                            egui::FontId::monospace(11.5),
                            p.tx2,
                            (wrap_w - 20.0).max(180.0),
                        );
                        job.wrap.break_anywhere = true;
                        f.layout_job(job).size().y
                    });
                    h + 26.0
                })
                .unwrap_or(0.0);
            // Header (48) + vertical padding (28) + measured text + detail card + footer (54) + breathing room (16)
            let desired_h = (48.0 + 28.0 + head_h + detail_h + 54.0 + 16.0).clamp(206.0, 420.0);

            let close = widgets::modal_frame_with_footer(
                ctx,
                "confirm-modal",
                &title,
                Vec2::new(modal_w, desired_h),
                p,
                |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("confirm-msg-scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.add(egui::Label::new(RichText::new(headline).size(13.0).color(p.tx1)).wrap());
                            if let Some(detail) = detail_opt {
                                ui.add_space(10.0);
                                egui::Frame::new()
                                    .fill(p.card_fill())
                                    .stroke(Stroke::new(1.0, p.border))
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(egui::Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        ui.set_width((ui.available_width()).max(160.0));
                                        let mut job = egui::text::LayoutJob::simple(
                                            detail.to_string(),
                                            egui::FontId::monospace(11.5),
                                            p.tx2,
                                            ui.available_width().max(140.0),
                                        );
                                        job.wrap.break_anywhere = true;
                                        ui.add(egui::Label::new(job));
                                    });
                            }
                        });
                },
                |ui| {
                    let ok = if danger {
                        widgets::btn_danger(ui, Some(icon::TRASH), &confirm_label, 30.0, p)
                    } else {
                        widgets::btn_primary(ui, Some(icon::CHECK), &confirm_label, 30.0, p)
                    };
                    if ok.clicked() { confirmed = true; }
                    if widgets::btn(ui, None, "Cancel", 30.0, p).clicked() { cancelled = true; }
                },
            );
            if confirmed {
                match action {
                    ConfirmAction::DeletePlaylist(id) => app.delete_playlist(&id),
                    ConfirmAction::RemoveSource(folder) => app.remove_source_folder(&folder),
                    ConfirmAction::DeleteFile(path) => app.delete_track_file(ctx, path),
                    ConfirmAction::ClearHistory => app.clear_history(),
                    ConfirmAction::ResetStats => app.reset_stats(),
                    ConfirmAction::ResetSettings => app.reset_settings(ctx),
                }
            } else if !close && !cancelled {
                keep = Some(Modal::Confirm { title, message, confirm_label, danger, action });
            }
        }
        Modal::MergePlaylists(mut st) => {
            let mut run_merge = false;
            let mut cancelled = false;
            let playlists_snap: Vec<(String, String, usize)> = app
                .playlists
                .iter()
                .map(|pl| (pl.id.clone(), pl.name.clone(), pl.paths.len()))
                .collect();
            let selected_track_total: usize = playlists_snap
                .iter()
                .filter(|(id, _, _)| st.selected_ids.contains(id))
                .map(|(_, _, n)| *n)
                .sum();
            let can_create = !st.name.trim().is_empty() && !st.selected_ids.is_empty();

            let close = widgets::modal_frame_with_footer(
                ctx,
                "merge-playlists-modal",
                "Combine playlists into a new playlist",
                Vec2::new(500.0, 520.0),
                p,
                |ui| {
                    ui.label(RichText::new("New playlist name").size(12.0).color(p.tx2));
                    ui.add_space(4.0);
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut st.name)
                            .hint_text("All Playlists Mix")
                            .desired_width(ui.available_width()),
                    );
                    if st.first_focus {
                        resp.request_focus();
                        st.first_focus = false;
                    }
                    ui.add_space(10.0);

                    // Options
                    widgets::setting_row(
                        ui,
                        "Advanced same-song detection",
                        Some("Skip duplicate versions of the same song (different videos/titles) when merging"),
                        p,
                        |ui| {
                            widgets::toggle(ui, &mut st.smart_dedup, p);
                        },
                    );
                    widgets::setting_row(
                        ui,
                        "Auto-remove duplicates from source playlists",
                        Some("Also clean detected duplicate entries out of the selected source playlists"),
                        p,
                        |ui| {
                            widgets::toggle(ui, &mut st.auto_remove_source_dups, p);
                        },
                    );
                    ui.add_space(8.0);

                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "Source playlists ({}/{} selected · {} tracks)",
                                st.selected_ids.len(),
                                playlists_snap.len(),
                                selected_track_total
                            ))
                            .font(theme::bold(12.0))
                            .color(p.tx2),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if widgets::btn(ui, None, "None", 22.0, p).clicked() {
                                st.selected_ids.clear();
                            }
                            if widgets::btn(ui, None, "All", 22.0, p).clicked() {
                                st.selected_ids = playlists_snap.iter().map(|(id, _, _)| id.clone()).collect();
                            }
                        });
                    });
                    ui.add_space(4.0);

                    egui::ScrollArea::vertical()
                        .id_salt("merge-pl-list")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for (pid, pname, count) in &playlists_snap {
                                let mut checked = st.selected_ids.contains(pid);
                                ui.horizontal(|ui| {
                                    if ui.checkbox(&mut checked, "").changed() {
                                        if checked {
                                            if !st.selected_ids.contains(pid) {
                                                st.selected_ids.push(pid.clone());
                                            }
                                        } else {
                                            st.selected_ids.retain(|x| x != pid);
                                        }
                                    }
                                    ui.label(RichText::new(widgets::truncate(pname, 38)).size(12.5).color(p.tx1));
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        ui.label(RichText::new(format!("{count} tracks")).size(11.0).color(p.tx3));
                                    });
                                });
                            }
                        });
                },
                |ui| {
                    ui.add_enabled_ui(can_create, |ui| {
                        if widgets::btn_primary(ui, Some(icon::CHECK), "Create merged playlist", 30.0, p).clicked() {
                            run_merge = true;
                        }
                    });
                    if widgets::btn(ui, None, "Cancel", 30.0, p).clicked() {
                        cancelled = true;
                    }
                },
            );
            if run_merge {
                app.execute_merge_playlists(st);
            } else if !close && !cancelled {
                keep = Some(Modal::MergePlaylists(st));
            }
        }
        Modal::PlaylistDupPrompt(st) => {
            #[derive(Clone, Copy)]
            enum Choice { None, Skip, AddAnyway, DeleteDup }
            let mut choice = Choice::None;

            let close = widgets::modal_frame_with_footer(
                ctx,
                "pl-dup-prompt-modal",
                "Duplicate song already in playlist",
                Vec2::new(500.0, 310.0),
                p,
                |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("pl-dup-prompt-scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!(
                                        "\"{}\" already contains a matching song. Do you want to skip it or delete the duplicate?",
                                        st.playlist_name
                                    ))
                                    .size(12.8)
                                    .color(p.tx1),
                                )
                                .wrap(),
                            );
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                widgets::badge(
                                    ui,
                                    &format!("{} · {}%", st.match_kind.label(), st.confidence),
                                    p.warn,
                                    p,
                                );
                                ui.label(RichText::new(&st.reason).size(11.2).color(p.tx3));
                            });
                            ui.add_space(10.0);

                            egui::Frame::new()
                                .fill(p.card_fill())
                                .stroke(Stroke::new(1.0, p.border))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(egui::Margin::symmetric(10, 8))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width().max(180.0));
                                    ui.label(RichText::new("Already in playlist:").font(theme::bold(11.0)).color(p.good));
                                    ui.label(
                                        RichText::new(format!("{} — {}", st.existing_title, st.existing_artist))
                                            .size(12.0)
                                            .color(p.tx1),
                                    );
                                    ui.add_space(6.0);
                                    ui.label(RichText::new("Track you are adding:").font(theme::bold(11.0)).color(p.warn));
                                    ui.label(
                                        RichText::new(format!("{} — {}", st.candidate_title, st.candidate_artist))
                                            .size(12.0)
                                            .color(p.tx1),
                                    );
                                });
                        });
                },
                |ui| {
                    let del_lbl = if !st.candidate_is_online { "Delete duplicate file" } else { "Remove duplicate" };
                    if widgets::btn_danger(ui, Some(icon::TRASH), del_lbl, 30.0, p).clicked() {
                        choice = Choice::DeleteDup;
                    }
                    if widgets::btn(ui, Some(icon::PLUS), "Add anyway", 30.0, p).clicked() {
                        choice = Choice::AddAnyway;
                    }
                    if widgets::btn_primary(ui, None, "Skip (keep existing)", 30.0, p).clicked() {
                        choice = Choice::Skip;
                    }
                },
            );
            match choice {
                Choice::DeleteDup => app.resolve_playlist_dup_delete(ctx, st),
                Choice::AddAnyway => app.add_track_to_playlist_force(&st.playlist_id, &st.candidate_path),
                Choice::Skip => app.toast("Skipped duplicate", false),
                Choice::None if !close => keep = Some(Modal::PlaylistDupPrompt(st)),
                Choice::None => {}
            }
        }
    }

    if app.modal.is_none() {
        app.modal = keep;
    }
    let _ = (ImportModalState::default, PlDetailState::empty, PlVisualState::default, DupState::default, AltPickerState::default, FavoriteChoiceState::default, with_alpha);
    let _ = (std::any::type_name::<MergePlaylistsState>, std::any::type_name::<PlaylistDupPromptState>);
}
