use std::collections::HashMap;
use std::path::PathBuf;

use egui::{
    pos2, vec2, Align, Color32, ComboBox, CornerRadius, CursorIcon, FontId, Frame, Layout,
    RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, TextureHandle, Ui,
};

use crate::history::HistoryService;
use crate::playlist::PlaylistManager;
use crate::ui::icons::{icon_square_button, paint_icon_text_left, paint_icon_with_text, Icon};
use crate::ui::theme::{
    border_subtle, COLOR_ACCENT, COLOR_BG_CARD, COLOR_BG_HOVER, COLOR_BG_INPUT,
    COLOR_BG_SELECTED_EPISODE, COLOR_SUCCESS, COLOR_TEXT_MUTED, COLOR_TEXT_PRIMARY,
    COLOR_TEXT_SECONDARY,
};

#[derive(Debug, Clone)]
pub enum SidebarAction {
    SelectEpisode(PathBuf),
    AddVideo,
    ChangeFolder,
    CloseSidebar,
    RenameVideo(PathBuf),
    RemoveFromPlaylist(PathBuf),
    DeleteVideo(PathBuf),
    OpenFileLocation(PathBuf),
    ShowProperties(PathBuf),
}

pub fn render_playlist_sidebar(
    ui: &mut Ui,
    playlist: &mut PlaylistManager,
    history: &HistoryService,
    thumb_textures: &HashMap<String, TextureHandle>,
) -> Option<SidebarAction> {
    let mut action = None;

    Frame::NONE
        .fill(COLOR_BG_CARD)
        .stroke(Stroke::new(1.0_f32, border_subtle()))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.set_min_width(310.0);
            ui.set_max_width(390.0);
            ui.spacing_mut().item_spacing = vec2(6.0, 9.0);

            // Header Row: Title + Count + Add + Change Folder + Collapse
            ui.horizontal(|ui| {
                ui.add(Icon::QueueList.image(17.0, COLOR_TEXT_PRIMARY));
                ui.label(
                    RichText::new("DANH SÁCH TẬP")
                        .size(13.5)
                        .strong()
                        .color(COLOR_TEXT_PRIMARY),
                );
                ui.label(
                    RichText::new(format!("({} tập)", playlist.total_in_current_group()))
                        .size(12.5)
                        .color(Color32::from_rgb(0x88, 0x88, 0x88)),
                );

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    if header_icon_btn(ui, Icon::XMark, "Thu gọn danh sách (Phím B)") {
                        action = Some(SidebarAction::CloseSidebar);
                    }
                    if header_icon_btn(ui, Icon::FolderOpen, "Chọn thư mục phim khác") {
                        action = Some(SidebarAction::ChangeFolder);
                    }
                    if header_icon_btn(ui, Icon::Plus, "Thêm video vào danh sách phát (Add Video)") {
                        action = Some(SidebarAction::AddVideo);
                    }
                });
            });

            // Instant Episode Search Box
            let mut query = playlist.search_query().to_string();
            Frame::NONE
                .fill(COLOR_BG_INPUT)
                .stroke(Stroke::new(1.0_f32, border_subtle()))
                .corner_radius(CornerRadius::same(7))
                .inner_margin(egui::Margin::symmetric(10, 5))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.add(Icon::MagnifyingGlass.image(15.0, COLOR_TEXT_MUTED));
                        let has_text = !query.is_empty();
                        let edit_w = (ui.available_width() - if has_text { 22.0 } else { 0.0 }).max(60.0);
                        let edit = TextEdit::singleline(&mut query)
                            .hint_text("Tìm kiếm tập phim...")
                            .frame(false)
                            .desired_width(edit_w)
                            .font(FontId::proportional(13.0));
                        if ui.add(edit).changed() {
                            playlist.set_search_query(query.clone());
                        }
                        if has_text
                            && ui
                                .add(
                                    egui::Button::image(
                                        Icon::XMark.image(13.0, COLOR_TEXT_SECONDARY),
                                    )
                                    .frame(false),
                                )
                                .on_hover_text("Xóa bộ lọc tìm kiếm")
                                .clicked()
                        {
                            playlist.set_search_query(String::new());
                        }
                    });
                });

            // Subfolder / Movie Group Selector (visible when > 1 group)
            if playlist.group_count() > 1 {
                let groups = playlist.group_names_with_counts();
                let current_grp = playlist.current_group().to_string();
                let current_count = groups
                    .iter()
                    .find(|(g, _)| g == &current_grp)
                    .map(|(_, c)| *c)
                    .unwrap_or(0);
                let mut selected_grp = current_grp.clone();

                ComboBox::from_id_salt("fmp_playlist_group_combo")
                    .width(ui.available_width())
                    .selected_text(format!("{current_grp} ({current_count})"))
                    .show_ui(ui, |ui| {
                        for (grp_name, cnt) in &groups {
                            let label = format!("{grp_name} ({cnt})");
                            ui.selectable_value(&mut selected_grp, grp_name.clone(), label);
                        }
                    });

                if selected_grp != current_grp {
                    playlist.select_group(&selected_grp);
                }
            }

            // Episode Cards List
            let selected_key = playlist.selected_norm_key().map(str::to_string);
            let visible_items: Vec<(PathBuf, String, String)> = playlist
                .filtered_episodes()
                .into_iter()
                .map(|e| (e.path.clone(), e.norm_key.clone(), e.display_name.clone()))
                .collect();

            if visible_items.is_empty() && playlist.total_in_current_group() > 0 {
                ui.add_space(24.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("Không tìm thấy tập phim nào phù hợp.")
                            .size(13.0)
                            .color(COLOR_TEXT_MUTED),
                    );
                });
                return;
            }

            let avail_h = ui.available_height().max(120.0);
            let scroll_out = ScrollArea::vertical()
                .auto_shrink([false, false])
                .max_height(avail_h)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;

                    for (ep_path, norm_key, title) in &visible_items {
                        let is_selected = selected_key.as_deref() == Some(norm_key.as_str());
                        let pct = history.get_pct(ep_path);
                        let thumb_tex = thumb_textures.get(norm_key);

                        let card_w = (ui.available_width() - 2.0).max(220.0);
                        let card_h = 78.0f32;
                        let (rect, resp) =
                            ui.allocate_exact_size(vec2(card_w, card_h), Sense::click());

                        if resp.hovered() {
                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                        }

                        let bg = if is_selected {
                            COLOR_BG_SELECTED_EPISODE
                        } else if resp.hovered() {
                            COLOR_BG_HOVER
                        } else {
                            Color32::from_rgb(0x1B, 0x1B, 0x1B)
                        };
                        let border = if is_selected {
                            Stroke::new(1.2_f32, COLOR_ACCENT)
                        } else {
                            Stroke::new(1.0_f32, border_subtle())
                        };

                        if ui.is_rect_visible(rect) {
                            let painter = ui.painter();
                            painter.rect_filled(rect, CornerRadius::same(8), bg);
                            painter.rect_stroke(
                                rect,
                                CornerRadius::same(8),
                                border,
                                StrokeKind::Inside,
                            );
                            if is_selected {
                                let accent_bar = egui::Rect::from_min_max(
                                    pos2(rect.left() + 1.0, rect.top() + 10.0),
                                    pos2(rect.left() + 4.0, rect.bottom() - 10.0),
                                );
                                painter.rect_filled(accent_bar, CornerRadius::same(2), COLOR_ACCENT);
                            }

                            // 16:9 Thumbnail (`116 x 65`)
                            let thumb_rect = egui::Rect::from_min_size(
                                pos2(rect.left() + 10.0, rect.center().y - 32.5),
                                vec2(116.0, 65.0),
                            );
                            painter.rect_filled(
                                thumb_rect,
                                CornerRadius::same(6),
                                Color32::from_rgb(0x22, 0x22, 0x22),
                            );
                            if let Some(tex) = thumb_tex {
                                painter.image(
                                    tex.id(),
                                    thumb_rect,
                                    egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                                    Color32::WHITE,
                                );
                            } else {
                                paint_icon_with_text(
                                    ui,
                                    thumb_rect,
                                    Icon::Film,
                                    13.0,
                                    "Đang tải...",
                                    FontId::proportional(10.5),
                                    Color32::from_rgb(0x77, 0x77, 0x77),
                                );
                            }

                            // Episode Info Column
                            let info_left = thumb_rect.right() + 10.0;
                            let info_right = (rect.right() - 10.0).max(info_left + 40.0);
                            let info_w = info_right - info_left;

                            // Title (up to 2 lines, clipped neatly)
                            let title_clip = egui::Rect::from_min_max(
                                pos2(info_left, rect.top() + 8.0),
                                pos2(info_right, rect.top() + 44.0),
                            );
                            let mut job = egui::text::LayoutJob::simple(
                                title.clone(),
                                FontId::proportional(12.5),
                                COLOR_TEXT_PRIMARY,
                                info_w,
                            );
                            job.wrap.max_rows = 2;
                            job.wrap.break_anywhere = true;
                            let galley = ui.fonts(|f| f.layout_job(job));
                            painter
                                .with_clip_rect(title_clip)
                                .galley(pos2(info_left, rect.top() + 8.0), galley, COLOR_TEXT_PRIMARY);

                            // Status text & Progress bar
                            let watched = pct >= 90.0;
                            let (status_text, status_col, bar_col) = if watched {
                                ("Đã xem xong".to_string(), COLOR_SUCCESS, COLOR_SUCCESS)
                            } else if pct > 0.0 {
                                (
                                    format!("Đang xem {}%", pct.round() as i32),
                                    COLOR_ACCENT,
                                    COLOR_ACCENT,
                                )
                            } else {
                                (
                                    "Chưa xem".to_string(),
                                    Color32::from_rgb(0x77, 0x77, 0x77),
                                    Color32::from_rgb(0x44, 0x44, 0x44),
                                )
                            };

                            if watched {
                                paint_icon_text_left(
                                    ui,
                                    pos2(info_left, rect.bottom() - 21.0),
                                    Icon::CheckCircle,
                                    13.0,
                                    &status_text,
                                    FontId::proportional(11.0),
                                    status_col,
                                );
                            } else {
                                painter.text(
                                    pos2(info_left, rect.bottom() - 21.0),
                                    egui::Align2::LEFT_CENTER,
                                    status_text,
                                    FontId::proportional(11.0),
                                    status_col,
                                );
                            }

                            let bar_track = egui::Rect::from_min_max(
                                pos2(info_left, rect.bottom() - 10.0),
                                pos2(info_right, rect.bottom() - 6.0),
                            );
                            painter.rect_filled(
                                bar_track,
                                CornerRadius::same(2),
                                Color32::from_rgba_unmultiplied(255, 255, 255, 26),
                            );
                            let fill_ratio = (pct as f32 / 100.0).clamp(0.0, 1.0);
                            if fill_ratio > 0.0 {
                                let bar_fill = egui::Rect::from_min_max(
                                    bar_track.min,
                                    pos2(
                                        bar_track.left() + bar_track.width() * fill_ratio,
                                        bar_track.bottom(),
                                    ),
                                );
                                painter.rect_filled(bar_fill, CornerRadius::same(2), bar_col);
                            }
                        }

                        if resp.clicked() {
                            action = Some(SidebarAction::SelectEpisode(ep_path.clone()));
                        }

                        // Right-Click Fluent Context Menu
                        let file_exists = ep_path.is_file();
                        resp.context_menu(|ui| {
                            ui.set_min_width(195.0);
                            if ui
                                .add_enabled(file_exists, menu_item(Icon::Play, "Open / Play"))
                                .clicked()
                            {
                                action = Some(SidebarAction::SelectEpisode(ep_path.clone()));
                                ui.close_menu();
                            }
                            if ui.add(menu_item(Icon::Plus, "Add Video...")).clicked() {
                                action = Some(SidebarAction::AddVideo);
                                ui.close_menu();
                            }
                            ui.separator();
                            if ui
                                .add_enabled(file_exists, menu_item(Icon::PencilSquare, "Rename..."))
                                .clicked()
                            {
                                action = Some(SidebarAction::RenameVideo(ep_path.clone()));
                                ui.close_menu();
                            }
                            if ui
                                .add(menu_item(Icon::MinusCircle, "Remove from Playlist"))
                                .clicked()
                            {
                                action = Some(SidebarAction::RemoveFromPlaylist(ep_path.clone()));
                                ui.close_menu();
                            }
                            if ui
                                .add_enabled(file_exists, menu_item(Icon::Trash, "Delete..."))
                                .clicked()
                            {
                                action = Some(SidebarAction::DeleteVideo(ep_path.clone()));
                                ui.close_menu();
                            }
                            ui.separator();
                            if ui
                                .add_enabled(
                                    file_exists,
                                    menu_item(Icon::FolderOpen, "Open File Location"),
                                )
                                .clicked()
                            {
                                action = Some(SidebarAction::OpenFileLocation(ep_path.clone()));
                                ui.close_menu();
                            }
                            ui.separator();
                            if ui
                                .add(menu_item(Icon::InformationCircle, "Properties"))
                                .clicked()
                            {
                                action = Some(SidebarAction::ShowProperties(ep_path.clone()));
                                ui.close_menu();
                            }
                        });
                    }

                    // Fill remaining space so right-clicking empty sidebar area also opens `Add Video...`
                    let rem_h = ui.available_height();
                    if rem_h > 20.0 {
                        let (_, empty_resp) = ui.allocate_exact_size(
                            vec2(ui.available_width(), rem_h),
                            Sense::click(),
                        );
                        empty_resp.context_menu(|ui| {
                            ui.set_min_width(170.0);
                            if ui.add(menu_item(Icon::Plus, "Add Video...")).clicked() {
                                action = Some(SidebarAction::AddVideo);
                                ui.close_menu();
                            }
                        });
                    }
                });
            let _ = scroll_out;
        });

    action
}

fn header_icon_btn(ui: &mut Ui, icon: Icon, tooltip: &str) -> bool {
    icon_square_button(ui, icon, 30.0, 16.0, COLOR_TEXT_PRIMARY, border_subtle())
        .on_hover_text(tooltip)
        .clicked()
}

fn menu_item(icon: Icon, text: &str) -> egui::Button<'static> {
    egui::Button::image_and_text(
        icon.image(15.0, COLOR_TEXT_PRIMARY),
        RichText::new(text.to_owned()).size(13.0),
    )
}
