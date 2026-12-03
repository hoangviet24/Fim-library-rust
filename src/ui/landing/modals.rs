use super::*;
pub(super) fn render_empty_welcome(
    ui: &mut Ui,
    logo_texture: Option<&TextureHandle>,
    recent_items: &[(PathBuf, WatchProgress)],
    updater: &UpdateManager,
    is_hovering_drop: bool,
    storage_warning: Option<&str>,
) -> Option<LandingAction> {
    let mut action = None;
    let avail = ui.available_size();
    let card_w = 560.0_f32.min((avail.x - 40.0).max(320.0));
    let card_h = 286.0_f32;

    ui.vertical_centered(|ui| {
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(18.0);
                if let Some(rel) = updater.has_available_update() {
                    if icon_text_button(
                        ui,
                        Icon::Sparkles,
                        &format!("Cập nhật {}", rel.version_label),
                        vec2(124.0, 32.0),
                        IconButtonStyle {
                            font_px: 12.0,
                            icon_px: 15.0,
                            radius: 16,
                            ..IconButtonStyle::accent(
                                COLOR_SUCCESS,
                                Color32::from_rgb(0x16, 0x94, 0x4E),
                            )
                        },
                    )
                    .clicked()
                    {
                        action = Some(LandingAction::OpenUpdateModal);
                    }
                } else if glass_pill_btn(
                    ui,
                    Some(Icon::ArrowDownTray),
                    &format!("v{CURRENT_VERSION}"),
                    false,
                    "Kiểm tra cập nhật từ GitHub",
                ) {
                    action = Some(LandingAction::OpenUpdateModal);
                }
            });
        });

        let recent_block_h = if recent_items.is_empty() {
            0.0
        } else {
            36.0 + (recent_items.len() as f32) * 48.0
        };
        let warn_h = if storage_warning.is_some() { 54.0 } else { 0.0 };
        let total_h = card_h + recent_block_h + warn_h + 64.0;
        let top_pad = ((avail.y - total_h) * 0.45).max(16.0);
        ui.add_space(top_pad);

        if let Some(warn) = storage_warning {
            Frame::NONE
                .fill(Color32::from_rgba_unmultiplied(90, 48, 16, 195))
                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0xF5, 0xA6, 0x42)))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(egui::Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.set_max_width(card_w);
                    ui.horizontal(|ui| {
                        let warn_col = Color32::from_rgb(0xFF, 0xE2, 0xB8);
                        ui.add(Icon::ExclamationTriangle.image(16.0, warn_col));
                        ui.add(egui::Label::new(RichText::new(warn).size(12.0).color(warn_col)).wrap());
                    });
                });
            ui.add_space(12.0);
        }

        let (card_rect, _) = ui.allocate_exact_size(vec2(card_w, card_h), Sense::hover());
        let card_bg = if is_hovering_drop {
            Color32::from_rgba_unmultiplied(28, 56, 92, 205)
        } else {
            GLASS_SHELL_FILL
        };
        let border_col = if is_hovering_drop {
            Color32::WHITE
        } else {
            GLASS_BORDER_BRIGHT
        };

        let painter = ui.painter();
        painter.rect_filled(card_rect, CornerRadius::same(22), card_bg);
        painter.rect_stroke(
            card_rect,
            CornerRadius::same(22),
            Stroke::new(1.2_f32, border_col),
            StrokeKind::Inside,
        );

        let mut card_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(card_rect.shrink2(vec2(26.0, 24.0)))
                .layout(Layout::top_down(Align::Center)),
        );

        card_ui.add_space(12.0);
        if let Some(tex) = logo_texture {
            card_ui.add(
                egui::Image::new(tex)
                    .fit_to_exact_size(vec2(58.0, 58.0))
                    .corner_radius(CornerRadius::same(14)),
            );
        } else {
            card_ui.add(Icon::Film.image(50.0, Color32::WHITE));
        }

        card_ui.add_space(10.0);
        card_ui.label(
            RichText::new("Fluent Media Player")
                .font(FontId::proportional(24.0))
                .strong()
                .color(Color32::WHITE),
        );
        card_ui.add_space(4.0);
        card_ui.label(
            RichText::new("Thêm thư mục phim để tạo Thư viện, hoặc kéo thả tệp video để phát ngay")
                .font(FontId::proportional(13.0))
                .color(Color32::from_rgba_unmultiplied(222, 234, 252, 225)),
        );
        card_ui.add_space(20.0);

        card_ui.horizontal(|ui| {
            let row_w = 376.0_f32.min(ui.available_width());
            let left_pad = ((ui.available_width() - row_w) * 0.5).max(0.0);
            ui.add_space(left_pad);

            if icon_text_button(
                ui,
                Icon::FolderOpen,
                "Thêm Thư Mục Phim",
                vec2(188.0, 40.0),
                IconButtonStyle {
                    fill: WHITE_CTA_BG,
                    hover_fill: WHITE_CTA_HOVER,
                    stroke: Stroke::NONE,
                    fg: WHITE_CTA_FG,
                    font_px: 13.0,
                    icon_px: 17.0,
                    radius: 20,
                },
            )
            .clicked()
            {
                action = Some(LandingAction::OpenFolder);
            }

            ui.add_space(8.0);

            if icon_text_button(
                ui,
                Icon::Film,
                "Chọn Tệp Video",
                vec2(168.0, 40.0),
                IconButtonStyle {
                    fill: GLASS_PILL_FILL,
                    hover_fill: GLASS_PILL_ACTIVE,
                    stroke: Stroke::new(1.0_f32, GLASS_BORDER_BRIGHT),
                    fg: Color32::WHITE,
                    font_px: 13.0,
                    icon_px: 17.0,
                    radius: 20,
                },
            )
            .clicked()
            {
                action = Some(LandingAction::OpenFile);
            }
        });

        if !recent_items.is_empty() {
            ui.add_space(22.0);
            ui.allocate_ui_with_layout(
                vec2(card_w, recent_block_h),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.horizontal(|ui| {
                        ui.add(Icon::Clock.image(15.0, Color32::WHITE));
                        ui.label(
                            RichText::new("TIẾP TỤC XEM GẦN ĐÂY")
                                .size(FONT_SECTION)
                                .strong()
                                .color(Color32::WHITE),
                        );
                    });
                    ui.add_space(SPACE_SM);

                    for (file_path, prog) in recent_items.iter().take(3) {
                        let filename = file_path
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("Video");
                        let pct = prog.pct.round() as i32;

                        let (row_rect, row_resp) =
                            ui.allocate_exact_size(vec2(card_w, 42.0), Sense::click());
                        let hovered = row_resp.hovered();
                        if hovered {
                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                        }

                        let bg = if hovered {
                            Color32::from_rgba_unmultiplied(36, 56, 86, 185)
                        } else {
                            GLASS_SHELL_FILL
                        };
                        ui.painter()
                            .rect_filled(row_rect, CornerRadius::same(12), bg);
                        ui.painter().rect_stroke(
                            row_rect,
                            CornerRadius::same(12),
                            Stroke::new(1.0_f32, if hovered { GLASS_BORDER_BRIGHT } else { GLASS_BORDER }),
                            StrokeKind::Inside,
                        );

                        let inner = row_rect.shrink2(vec2(12.0, 6.0));
                        let btn_w = 90.0;
                        let btn_rect = Rect::from_min_max(
                            pos2(inner.right() - btn_w, inner.center().y - 13.0),
                            pos2(inner.right(), inner.center().y + 13.0),
                        );
                        ui.painter().rect_filled(
                            btn_rect,
                            CornerRadius::same(13),
                            if hovered { WHITE_CTA_BG } else { Color32::from_rgba_unmultiplied(255, 255, 255, 230) },
                        );
                        paint_icon_with_text(
                            ui,
                            btn_rect,
                            Icon::Play,
                            11.5,
                            "Tiếp tục",
                            FontId::proportional(11.5),
                            WHITE_CTA_FG,
                        );

                        let text_max_w = (btn_rect.left() - inner.left() - 10.0).max(40.0);
                        let label_text = format!("{filename} ({pct}%)");
                        Icon::Film.paint(
                            ui,
                            pos2(inner.left() + 8.0, inner.center().y),
                            16.0,
                            Color32::WHITE,
                        );
                        ui.painter()
                            .with_clip_rect(Rect::from_min_max(
                                inner.min,
                                pos2(inner.left() + text_max_w, inner.bottom()),
                            ))
                            .text(
                                pos2(inner.left() + 26.0, inner.center().y),
                                Align2::LEFT_CENTER,
                                label_text,
                                FontId::proportional(13.0),
                                Color32::WHITE,
                            );

                        if row_resp.clicked() {
                            action = Some(LandingAction::PlayVideo(file_path.clone()));
                        }
                        row_resp.on_hover_text(file_path.to_string_lossy().as_ref());
                        ui.add_space(5.0);
                    }
                },
            );
        }
    });

    action
}

/// Modal dialog for checking, downloading, and applying GitHub updates.
pub fn render_update_modal(
    ctx: &egui::Context,
    updater: &mut UpdateManager,
) -> Option<LandingAction> {
    if !updater.modal_open {
        return None;
    }

    let mut action = None;
    let mut keep_open = true;

    egui::Area::new(Id::new("fmp_update_backdrop"))
        .order(Order::Middle)
        .fixed_pos(ctx.screen_rect().min)
        .show(ctx, |ui| {
            let (r, _) = ui.allocate_exact_size(ctx.screen_rect().size(), Sense::click());
            ui.painter()
                .rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(0, 0, 0, 145));
        });

    Window::new("Cập nhật ứng dụng")
        .id(Id::new("fmp_update_modal"))
        .order(Order::Foreground)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .fixed_size(vec2(460.0, 260.0))
        .frame(
            Frame::NONE
                .fill(COLOR_BG_APP)
                .stroke(Stroke::new(1.0_f32, border_strong()))
                .corner_radius(CornerRadius::same(RADIUS_XL))
                .inner_margin(egui::Margin::same(18))
                .shadow(shadow_popup()),
        )
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));

            ui.horizontal(|ui| {
                ui.add(Icon::Sparkles.image(20.0, COLOR_ACCENT));
                ui.label(
                    RichText::new(format!(
                        "Fluent Media Player — Phiên bản hiện tại v{CURRENT_VERSION}"
                    ))
                    .size(13.5)
                    .strong()
                    .color(COLOR_TEXT_PRIMARY),
                );
            });

            let state_snapshot = updater.state.clone();
            match state_snapshot {
                UpdateState::Idle | UpdateState::Checking => {
                    ui.horizontal(|ui| {
                        ui.add(Icon::ArrowPath.image(16.0, COLOR_TEXT_SECONDARY));
                        ui.label(
                            RichText::new("Đang kiểm tra bản phát hành mới nhất từ GitHub...")
                                .size(13.0)
                                .color(COLOR_TEXT_SECONDARY),
                        );
                    });
                }
                UpdateState::UpToDate { checked_version } => {
                    ui.horizontal(|ui| {
                        ui.add(Icon::CheckCircle.image(18.0, COLOR_SUCCESS));
                        ui.label(
                            RichText::new(format!(
                                "Bạn đang sử dụng phiên bản mới nhất (v{checked_version})."
                            ))
                            .size(13.0)
                            .color(COLOR_TEXT_PRIMARY),
                        );
                    });
                }
                UpdateState::Available(rel) => {
                    Frame::NONE
                        .fill(COLOR_BG_ELEVATED)
                        .stroke(Stroke::new(1.0_f32, border_subtle()))
                        .corner_radius(CornerRadius::same(RADIUS_MD))
                        .inner_margin(egui::Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                RichText::new(format!(
                                    "Có bản mới: {} ({})",
                                    rel.title, rel.published_at
                                ))
                                .size(13.0)
                                .strong()
                                .color(COLOR_ACCENT_HOVER),
                            );
                            if rel.asset_size > 0 {
                                ui.label(
                                    RichText::new(format!(
                                        "Gói tải về: {} ({})",
                                        rel.asset_name.as_deref().unwrap_or("Release"),
                                        format_file_size_short(rel.asset_size)
                                    ))
                                    .size(11.5)
                                    .color(COLOR_TEXT_MUTED),
                                );
                            }
                            if !rel.notes.is_empty() {
                                ui.add_space(4.0);
                                ScrollArea::vertical().max_height(78.0).show(ui, |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&rel.notes)
                                                .size(12.0)
                                                .color(COLOR_TEXT_SECONDARY),
                                        )
                                        .wrap(),
                                    );
                                });
                            }
                        });

                    ui.add_space(4.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_text_button(
                            ui,
                            Icon::ArrowDownTray,
                            "Tải & Cập nhật ngay",
                            vec2(158.0, 34.0),
                            IconButtonStyle::accent(COLOR_ACCENT, COLOR_ACCENT_HOVER),
                        )
                        .clicked()
                        {
                            action = Some(LandingAction::DownloadUpdate(rel.clone()));
                        }
                        if icon_text_button(
                            ui,
                            Icon::ArrowTopRightOnSquare,
                            "Mở GitHub",
                            vec2(104.0, 34.0),
                            IconButtonStyle::subtle(COLOR_TEXT_PRIMARY, border_subtle()),
                        )
                        .clicked()
                        {
                            action = Some(LandingAction::OpenReleasesUrl(rel.html_url.clone()));
                        }
                    });
                }
                UpdateState::Downloading {
                    release,
                    downloaded,
                    total,
                } => {
                    let frac = if total > 0 {
                        (downloaded as f32 / total as f32).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    ui.label(
                        RichText::new(format!(
                            "Đang tải {} ({} / {})...",
                            release.asset_name.as_deref().unwrap_or("bản cập nhật"),
                            format_file_size_short(downloaded),
                            if total > 0 {
                                format_file_size_short(total)
                            } else {
                                "?".to_string()
                            }
                        ))
                        .size(12.5)
                        .color(COLOR_TEXT_PRIMARY),
                    );
                    let (bar_r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 10.0), Sense::hover());
                    ui.painter().rect_filled(
                        bar_r,
                        CornerRadius::same(5),
                        Color32::from_rgba_unmultiplied(255, 255, 255, 24),
                    );
                    ui.painter().rect_filled(
                        Rect::from_min_max(
                            bar_r.min,
                            pos2(bar_r.left() + bar_r.width() * frac, bar_r.bottom()),
                        ),
                        CornerRadius::same(5),
                        COLOR_ACCENT,
                    );
                }
                UpdateState::ReadyToApply { release, file_path } => {
                    ui.horizontal(|ui| {
                        ui.add(Icon::CheckCircle.image(18.0, COLOR_SUCCESS));
                        ui.label(
                            RichText::new(format!(
                                "Đã tải xong {}! Bấm nút bên dưới để cài đặt và khởi động lại.",
                                release.version_label
                            ))
                            .size(13.0)
                            .color(COLOR_TEXT_PRIMARY),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_text_button(
                            ui,
                            Icon::Sparkles,
                            "Cài đặt & Khởi động lại",
                            vec2(178.0, 34.0),
                            IconButtonStyle::accent(
                                COLOR_SUCCESS,
                                Color32::from_rgb(0x16, 0x94, 0x4E),
                            ),
                        )
                        .clicked()
                        {
                            action = Some(LandingAction::ApplyUpdate(file_path));
                        }
                    });
                }
                UpdateState::Error(err) => {
                    ui.horizontal(|ui| {
                        ui.add(Icon::ExclamationTriangle.image(16.0, COLOR_DANGER));
                        ui.add(
                            egui::Label::new(RichText::new(err).size(12.5).color(COLOR_DANGER))
                                .wrap(),
                        );
                    });
                }
            }

            ui.add_space(6.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let close_btn = egui::Button::new(
                    RichText::new("Đóng").size(12.5).color(COLOR_TEXT_PRIMARY),
                )
                .min_size(vec2(76.0, 30.0));
                if ui.add(close_btn).clicked() || esc {
                    keep_open = false;
                }
                if !matches!(
                    updater.state,
                    UpdateState::Checking | UpdateState::Downloading { .. }
                ) {
                    if icon_text_button(
                        ui,
                        Icon::ArrowPath,
                        "Kiểm tra lại",
                        vec2(108.0, 30.0),
                        IconButtonStyle {
                            font_px: 12.0,
                            icon_px: 14.0,
                            ..IconButtonStyle::subtle(COLOR_TEXT_PRIMARY, border_subtle())
                        },
                    )
                    .clicked()
                    {
                        action = Some(LandingAction::CheckForUpdates);
                    }
                    if icon_text_button(
                        ui,
                        Icon::ArrowTopRightOnSquare,
                        "Trang GitHub",
                        vec2(114.0, 30.0),
                        IconButtonStyle {
                            font_px: 12.0,
                            icon_px: 14.0,
                            ..IconButtonStyle::subtle(COLOR_TEXT_SECONDARY, border_subtle())
                        },
                    )
                    .clicked()
                    {
                        action = Some(LandingAction::OpenReleasesUrl(
                            RELEASES_PAGE_URL.to_string(),
                        ));
                    }
                }
            });
        });

    if !keep_open {
        updater.modal_open = false;
    }
    action
}

#[derive(Debug, Default)]
pub struct SettingsModalState {
    pub open: bool,
    pub active_tab: usize,
    pub last_cleanup_msg: Option<String>,
}

/// Settings, Local Storage Cleanup, and Keyboard Shortcuts Reference modal (`F1` or Left Rail).
pub fn render_settings_modal(
    ctx: &egui::Context,
    state: &mut SettingsModalState,
    thumb_count: usize,
    thumb_bytes: u64,
    segment_count: usize,
    auto_detect_segments: bool,
    screenshot_dir: &std::path::Path,
) -> Option<LandingAction> {
    if !state.open {
        return None;
    }

    let mut action = None;
    let mut keep_open = true;

    egui::Area::new(Id::new("fmp_settings_backdrop"))
        .order(Order::Middle)
        .fixed_pos(ctx.screen_rect().min)
        .show(ctx, |ui| {
            let (r, resp) = ui.allocate_exact_size(ctx.screen_rect().size(), Sense::click());
            ui.painter()
                .rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(0, 0, 0, 150));
            if resp.clicked() {
                keep_open = false;
            }
        });

    Window::new("Cài đặt & Phím tắt")
        .id(Id::new("fmp_settings_modal"))
        .order(Order::Foreground)
        .collapsible(false)
        .resizable(false)
        .title_bar(false)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .fixed_size(vec2(540.0, 480.0))
        .frame(
            Frame::NONE
                .fill(COLOR_BG_APP)
                .stroke(Stroke::new(0.75_f32, border_strong()))
                .corner_radius(CornerRadius::same(RADIUS_XL))
                .inner_margin(egui::Margin::same(20))
                .shadow(shadow_popup()),
        )
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));

            // Header bar with Title + Close button
            ui.horizontal(|ui| {
                ui.add(Icon::InformationCircle.image(20.0, COLOR_ACCENT));
                ui.label(
                    RichText::new("Cài đặt & Phím tắt")
                        .size(15.5)
                        .strong()
                        .color(COLOR_TEXT_PRIMARY),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::image(Icon::XMark.image(15.0, COLOR_TEXT_SECONDARY))
                                .frame(false),
                        )
                        .on_hover_text("Đóng (Esc)")
                        .clicked()
                    {
                        keep_open = false;
                    }
                });
            });

            // Segmented Tab Switcher
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                for (idx, label) in [(0, "Lưu trữ & Phát lại"), (1, "Phím tắt (Shortcuts)")] {
                    if glass_nav_tab(ui, label, state.active_tab == idx) {
                        state.active_tab = idx;
                    }
                }
            });

            ui.separator();

            if state.active_tab == 0 {
                // TAB 0: Playback & Local Storage Management
                Frame::NONE
                    .fill(COLOR_BG_ELEVATED)
                    .stroke(Stroke::new(0.75_f32, border_subtle()))
                    .corner_radius(CornerRadius::same(RADIUS_MD))
                    .inner_margin(egui::Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 6.0;
                        ui.label(
                            RichText::new("Nhận diện Opening / Ending (Offline)")
                                .size(13.0)
                                .strong()
                                .color(COLOR_TEXT_PRIMARY),
                        );
                        let mut enabled = auto_detect_segments;
                        if ui
                            .checkbox(
                                &mut enabled,
                                RichText::new("Tự động nhận diện Opening / Ending giữa các tập")
                                    .size(12.5)
                                    .color(COLOR_TEXT_PRIMARY),
                            )
                            .changed()
                        {
                            action = Some(LandingAction::ToggleAutoDetectSegments(enabled));
                        }
                        ui.add(
                            egui::Label::new(
                                RichText::new(
                                    "Ưu tiên Chapter có sẵn trong file MKV/MP4; nếu không có, hệ thống sẽ đối chiếu vân tay âm thanh ngầm 100% offline giữa 2 tập cùng bộ.",
                                )
                                .size(11.5)
                                .color(COLOR_TEXT_SECONDARY),
                            )
                            .wrap(),
                        );
                    });

                Frame::NONE
                    .fill(COLOR_BG_ELEVATED)
                    .stroke(Stroke::new(0.75_f32, border_subtle()))
                    .corner_radius(CornerRadius::same(RADIUS_MD))
                    .inner_margin(egui::Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 8.0;
                        ui.horizontal(|ui| {
                            ui.add(Icon::CircleStack.image(16.0, COLOR_ACCENT));
                            ui.label(
                                RichText::new("Bộ nhớ đệm cục bộ (Local Cache)")
                                    .size(13.0)
                                    .strong()
                                    .color(COLOR_TEXT_PRIMARY),
                            );
                        });
                        ui.label(
                            RichText::new(format!(
                                "• Ảnh thu nhỏ (Thumbnails): {} tệp ({})",
                                thumb_count,
                                format_file_size_short(thumb_bytes)
                            ))
                            .size(12.5)
                            .color(COLOR_TEXT_PRIMARY),
                        );
                        ui.label(
                            RichText::new(format!(
                                "• Dấu vân tay OP/ED đã lưu: {} tập",
                                segment_count
                            ))
                            .size(12.5)
                            .color(COLOR_TEXT_PRIMARY),
                        );
                        ui.add(
                            egui::Label::new(
                                RichText::new(
                                    "Tự động dọn rác khi mở app: xóa ảnh không còn phim gốc hoặc quá 60 ngày (giới hạn 150 MB), và xóa dữ liệu OP/ED quá 90 ngày.",
                                )
                                .size(11.5)
                                .color(COLOR_TEXT_MUTED),
                            )
                            .wrap(),
                        );

                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            if icon_text_button(
                                ui,
                                Icon::Sparkles,
                                "Dọn rác ngay",
                                vec2(124.0, 32.0),
                                IconButtonStyle::accent(COLOR_ACCENT, COLOR_ACCENT_HOVER),
                            )
                            .clicked()
                            {
                                action = Some(LandingAction::RunHousekeeperNow);
                            }
                            if icon_text_button(
                                ui,
                                Icon::Trash,
                                "Xóa cache OP/ED",
                                vec2(140.0, 32.0),
                                IconButtonStyle::subtle(COLOR_TEXT_PRIMARY, border_subtle()),
                            )
                            .clicked()
                            {
                                action = Some(LandingAction::ClearSegmentsCache);
                            }
                            if icon_text_button(
                                ui,
                                Icon::FolderOpen,
                                "Thư mục ảnh chụp",
                                vec2(150.0, 32.0),
                                IconButtonStyle::subtle(COLOR_TEXT_PRIMARY, border_subtle()),
                            )
                            .on_hover_text(screenshot_dir.to_string_lossy().as_ref())
                            .clicked()
                            {
                                action = Some(LandingAction::OpenScreenshotsFolder);
                            }
                        });

                        ui.label(
                            RichText::new(format!("Ảnh chụp (F12): {}", screenshot_dir.display()))
                                .size(11.0)
                                .color(COLOR_TEXT_MUTED),
                        );

                        if let Some(ref msg) = state.last_cleanup_msg {
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new(msg)
                                    .size(11.5)
                                    .color(COLOR_SUCCESS),
                            );
                        }
                    });
            } else {
                // TAB 1: Full Keyboard & Mouse Shortcuts Reference
                let groups: &[(&str, &[(&str, &str)])] = &[
                    (
                        "Phát lại & Điều hướng",
                        &[
                            ("Space / Click video", "Phát / Tạm dừng"),
                            ("Đúp chuột video / F", "Bật / Tắt Toàn màn hình"),
                            ("← / →", "Tua lùi / Tua tới 5 giây"),
                            ("J / L", "Tua lùi / Tua tới 10 giây"),
                            ("0 – 9", "Nhảy nhanh tới 0% – 90% phim"),
                            ("P / N", "Tập trước / Tập tiếp theo"),
                            ("[ / ]", "Giảm / Tăng tốc độ phát (0.5x – 2.0x)"),
                            ("R", "Bật / Tắt Lặp lại tập hiện tại"),
                        ],
                    ),
                    (
                        "Âm thanh & Phụ đề",
                        &[
                            ("↑ / ↓", "Tăng / Giảm âm lượng (5%)"),
                            ("M", "Tắt / Mở tiếng (Mute)"),
                            ("S", "Chuyển nhanh kênh phụ đề"),
                            ("G / H", "Lệch phụ đề -100ms / +100ms"),
                        ],
                    ),
                    (
                        "Hiển thị & Tiện ích",
                        &[
                            ("C", "Chuyển tỷ lệ khung hình (Fit / Fill)"),
                            ("F12", "Chụp ảnh khung hình sạch (PNG)"),
                            ("Shift + F", "Chế độ Mini-Player nổi (Picture-in-Picture)"),
                            ("B", "Ẩn / Hiện danh sách phát bên phải"),
                            ("O / Ctrl + O", "Mở tệp video lẻ / Thêm thư mục phim"),
                            ("F1 / Esc", "Mở bảng Phím tắt / Thoát toàn màn hình"),
                        ],
                    ),
                ];

                ScrollArea::vertical()
                    .id_salt("fmp_shortcuts_scroll")
                    .max_height(280.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 10.0;
                        for (title, rows) in groups {
                            ui.label(
                                RichText::new(*title)
                                    .size(12.5)
                                    .strong()
                                    .color(COLOR_ACCENT_HOVER),
                            );
                            Frame::NONE
                                .fill(COLOR_BG_ELEVATED)
                                .stroke(Stroke::new(0.75_f32, border_subtle()))
                                .corner_radius(CornerRadius::same(RADIUS_MD))
                                .inner_margin(egui::Margin::symmetric(12, 8))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.spacing_mut().item_spacing.y = 5.0;
                                    for (key, desc) in *rows {
                                        ui.horizontal(|ui| {
                                            ui.allocate_ui_with_layout(
                                                vec2(148.0, 18.0),
                                                Layout::left_to_right(Align::Center),
                                                |ui| {
                                                    Frame::NONE
                                                        .fill(Color32::from_rgba_unmultiplied(
                                                            255, 255, 255, 16,
                                                        ))
                                                        .corner_radius(CornerRadius::same(5))
                                                        .inner_margin(egui::Margin::symmetric(6, 2))
                                                        .show(ui, |ui| {
                                                            ui.label(
                                                                RichText::new(*key)
                                                                    .size(11.0)
                                                                    .monospace()
                                                                    .strong()
                                                                    .color(Color32::WHITE),
                                                            );
                                                        });
                                                },
                                            );
                                            ui.label(
                                                RichText::new(*desc)
                                                    .size(12.0)
                                                    .color(COLOR_TEXT_SECONDARY),
                                            );
                                        });
                                    }
                                });
                        }
                    });
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let close_btn = egui::Button::new(
                    RichText::new("Đóng").size(12.5).color(COLOR_TEXT_PRIMARY),
                )
                .min_size(vec2(78.0, 30.0));
                if ui.add(close_btn).clicked() || esc {
                    keep_open = false;
                }
            });
        });

    if !keep_open {
        state.open = false;
    }
    action
}

