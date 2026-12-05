use std::collections::HashMap;
use std::path::PathBuf;

use egui::{
    pos2, vec2, Align, Color32, CornerRadius, CursorIcon, FontId, Frame, Layout,
    RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, TextureHandle, Ui,
};

use crate::history::HistoryService;
use crate::playlist::PlaylistManager;
use crate::ui::icons::{icon_square_button, paint_icon_text_left, paint_icon_with_text, Icon};
use crate::ui::theme::{
    border_subtle, fluent_pill_dropdown, COLOR_ACCENT, COLOR_BG_HOVER, COLOR_BG_INPUT,
    COLOR_BG_SELECTED_EPISODE, COLOR_SUCCESS, COLOR_TEXT_MUTED, COLOR_TEXT_PRIMARY,
    COLOR_TEXT_SECONDARY,
};

fn clean_episode_title(path: &std::path::Path) -> String {
    path.file_stem()
        .or_else(|| path.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or("Video")
        .trim()
        .to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlaylistDensity {
    #[default]
    Comfortable,
    Compact,
}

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
    density: &mut PlaylistDensity,
) -> Option<SidebarAction> {
    let mut action = None;

    let outer_avail_w = ui.available_width().max(204.0);
    let inner_w = (outer_avail_w - 24.0).max(180.0);
    let is_narrow = inner_w < 305.0;

    Frame::NONE
        .fill(Color32::from_rgb(0x14, 0x14, 0x16))
        .stroke(Stroke::new(0.75_f32, border_subtle()))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(inner_w);
            ui.set_max_width(inner_w);
            ui.spacing_mut().item_spacing = vec2(6.0, 9.0);

            // Responsive Header Row: scales title font & collapses actions into a dropdown when narrow
            let header_h = 28.0_f32;
            let (header_rect, _) = ui.allocate_exact_size(vec2(inner_w, header_h), Sense::hover());
            let buttons_w = if is_narrow { 58.0 } else { 118.0 };
            let title_rect = egui::Rect::from_min_max(
                header_rect.min,
                pos2((header_rect.right() - buttons_w - 6.0).max(header_rect.left() + 60.0), header_rect.bottom()),
            );
            let btns_rect = egui::Rect::from_min_max(
                pos2(title_rect.right() + 4.0, header_rect.top()),
                header_rect.max,
            );

            // Left: Icon + Adaptive Title + Count (safely truncated, never pushes buttons off-screen)
            let mut title_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(title_rect)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            title_ui.spacing_mut().item_spacing.x = 5.0;
            let title_font_px = if inner_w < 250.0 {
                12.0
            } else if is_narrow {
                12.5
            } else {
                13.5
            };
            title_ui.add(Icon::QueueList.image(if is_narrow { 14.5 } else { 16.0 }, COLOR_ACCENT));
            let title_str = format!("Danh sách tập ({})", playlist.total_in_current_group());
            title_ui.add(
                egui::Label::new(
                    RichText::new(title_str)
                        .size(title_font_px)
                        .strong()
                        .color(COLOR_TEXT_PRIMARY),
                )
                .truncate(),
            );

            // Right: Full icon buttons when wide, or Dropdown + Close when narrow
            let mut btns_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(btns_rect)
                    .layout(Layout::right_to_left(Align::Center)),
            );
            btns_ui.spacing_mut().item_spacing.x = 4.0;
            if header_icon_btn(&mut btns_ui, Icon::XMark, "Thu gọn danh sách (Phím B)") {
                action = Some(SidebarAction::CloseSidebar);
            }
            if is_narrow {
                let menu_id = egui::Id::new("fmp_sidebar_overflow_menu");
                let menu_open = ui.ctx().memory(|m| m.data.get_temp::<bool>(menu_id).unwrap_or(false));
                let btn_resp = icon_square_button(
                    &mut btns_ui,
                    Icon::BarsArrowDown,
                    26.0,
                    14.5,
                    if menu_open { COLOR_ACCENT } else { COLOR_TEXT_PRIMARY },
                    if menu_open {
                        Color32::from_rgba_unmultiplied(0, 120, 212, 160)
                    } else {
                        border_subtle()
                    },
                )
                .on_hover_text("Tùy chọn danh sách (Chế độ hiển thị, Thêm video, Đổi thư mục)");
                let anchor = btn_resp.rect;
                let mut next_open = menu_open;
                if btn_resp.clicked() {
                    next_open = !menu_open;
                }
                if next_open {
                    let pop_w = 196.0_f32;
                    let screen = ui.ctx().screen_rect();
                    let pop_x = (anchor.right() - pop_w)
                        .clamp(screen.left() + 8.0, (screen.right() - pop_w - 8.0).max(8.0));
                    let pop_y = anchor.bottom() + 6.0;
                    let mut close_now = false;
                    let area_resp = egui::Area::new(egui::Id::new("fmp_sidebar_overflow_popup"))
                        .order(egui::Order::Foreground)
                        .fixed_pos(pos2(pop_x, pop_y))
                        .show(ui.ctx(), |ui| {
                            Frame::NONE
                                .fill(Color32::from_rgb(0x18, 0x18, 0x1B))
                                .stroke(Stroke::new(0.75_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 36)))
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(egui::Margin::same(6))
                                .show(ui, |ui| {
                                    ui.set_min_width(pop_w - 12.0);
                                    let (d_icon, d_lbl) = match *density {
                                        PlaylistDensity::Comfortable => (Icon::Bars3, "Chế độ gọn"),
                                        PlaylistDensity::Compact => (Icon::Squares2x2, "Chế độ đầy đủ"),
                                    };
                                    if ui.add(menu_item(d_icon, d_lbl)).clicked() {
                                        *density = match *density {
                                            PlaylistDensity::Comfortable => PlaylistDensity::Compact,
                                            PlaylistDensity::Compact => PlaylistDensity::Comfortable,
                                        };
                                        close_now = true;
                                    }
                                    ui.separator();
                                    if ui.add(menu_item(Icon::Plus, "Thêm video...")).clicked() {
                                        action = Some(SidebarAction::AddVideo);
                                        close_now = true;
                                    }
                                    if ui.add(menu_item(Icon::FolderOpen, "Đổi thư mục...")).clicked() {
                                        action = Some(SidebarAction::ChangeFolder);
                                        close_now = true;
                                    }
                                });
                        });
                    let clicked_outside = ui.input(|i| i.pointer.any_pressed())
                        && ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| {
                            !area_resp.response.rect.contains(p) && !anchor.contains(p)
                        });
                    if close_now || clicked_outside || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        next_open = false;
                    }
                }
                ui.ctx().memory_mut(|m| m.data.insert_temp(menu_id, next_open));
            } else {
                if header_icon_btn(&mut btns_ui, Icon::FolderOpen, "Chọn thư mục phim khác") {
                    action = Some(SidebarAction::ChangeFolder);
                }
                if header_icon_btn(
                    &mut btns_ui,
                    Icon::Plus,
                    "Thêm video vào danh sách phát (Add Video)",
                ) {
                    action = Some(SidebarAction::AddVideo);
                }
                let (d_icon, d_tip) = match *density {
                    PlaylistDensity::Comfortable => (
                        Icon::Bars3,
                        "Chuyển sang chế độ gọn (hiện nhiều tập hơn)",
                    ),
                    PlaylistDensity::Compact => (
                        Icon::Squares2x2,
                        "Chuyển sang chế độ đầy đủ (thumbnail lớn)",
                    ),
                };
                if header_icon_btn(&mut btns_ui, d_icon, d_tip) {
                    *density = match *density {
                        PlaylistDensity::Comfortable => PlaylistDensity::Compact,
                        PlaylistDensity::Compact => PlaylistDensity::Comfortable,
                    };
                }
            }

            // Pill-style Instant Episode Search Box (matches Library Home)
            let mut query = playlist.search_query().to_string();
            Frame::NONE
                .fill(COLOR_BG_INPUT)
                .stroke(Stroke::new(0.75_f32, border_subtle()))
                .corner_radius(CornerRadius::same(15))
                .inner_margin(egui::Margin::symmetric(12, 6))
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

            // Subfolder / Movie Group Pill Selector (visible when > 1 group)
            if playlist.group_count() > 1 {
                let groups = playlist.group_names_with_counts();
                let current_grp = playlist.current_group().to_string();
                let cur_idx = groups.iter().position(|(g, _)| g == &current_grp).unwrap_or(0);
                let group_opts: Vec<String> = groups
                    .iter()
                    .map(|(g, c)| format!("{g} ({c})"))
                    .collect();
                let cur_lbl = group_opts
                    .get(cur_idx)
                    .map(String::as_str)
                    .unwrap_or(current_grp.as_str());

                if let Some(chosen) = fluent_pill_dropdown(
                    ui,
                    "fmp_playlist_group_dd",
                    Some(Icon::Folder),
                    cur_lbl,
                    ui.available_width(),
                    30.0,
                    &group_opts,
                    Some(cur_idx),
                ) {
                    if let Some((grp_name, _)) = groups.get(chosen) {
                        if grp_name != &current_grp {
                            playlist.select_group(grp_name);
                        }
                    }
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

            ui.add_space(4.0);
            let is_compact = *density == PlaylistDensity::Compact;
            let avail_h = ui.available_height().max(120.0);
            let scroll_out = ScrollArea::vertical()
                .auto_shrink([false, false])
                .max_height(avail_h)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = if is_compact { 5.0 } else { 6.0 };
                    ui.add_space(2.0);

                    for (ep_path, norm_key, _raw_title) in &visible_items {
                        let clean_title = clean_episode_title(ep_path);
                        let is_selected = selected_key.as_deref() == Some(norm_key.as_str());
                        let pct = history.get_pct(ep_path);
                        let thumb_tex = thumb_textures.get(norm_key);

                        let card_w = (ui.available_width() - 10.0).max(160.0);
                        let slim_card = card_w < 255.0;
                        let card_h = if is_compact {
                            48.0f32
                        } else if slim_card {
                            68.0f32
                        } else {
                            78.0f32
                        };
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
                            Color32::from_rgb(0x18, 0x18, 0x1B)
                        };
                        let border = if is_selected {
                            Stroke::new(0.75_f32, Color32::from_rgba_unmultiplied(0, 120, 212, 165))
                        } else if resp.hovered() {
                            Stroke::new(0.75_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 26))
                        } else {
                            Stroke::new(0.75_f32, border_subtle())
                        };

                        if ui.is_rect_visible(rect) {
                            let painter = ui.painter();
                            let card_rad = if is_compact { 8 } else { 10 };
                            painter.rect_filled(rect, CornerRadius::same(card_rad), bg);
                            painter.rect_stroke(
                                rect,
                                CornerRadius::same(card_rad),
                                border,
                                StrokeKind::Inside,
                            );
                            if is_selected {
                                let bar_inset = if is_compact { 8.0 } else { 11.0 };
                                let accent_bar = egui::Rect::from_min_max(
                                    pos2(rect.left() + 1.5, rect.top() + bar_inset),
                                    pos2(rect.left() + 4.5, rect.bottom() - bar_inset),
                                );
                                painter.rect_filled(accent_bar, CornerRadius::same(2), COLOR_ACCENT);
                            }

                            // 16:9 Thumbnail scaled smoothly to available card width
                            let (tw, th) = if is_compact {
                                if slim_card { (56.0, 32.0) } else { (68.0, 38.0) }
                            } else if slim_card {
                                (88.0, 50.0)
                            } else {
                                (110.0, 62.0)
                            };
                            let thumb_inset = if is_compact { 5.0 } else { 6.0 };
                            let thumb_rad = if is_compact { 4 } else { 5 };
                            let thumb_rect = egui::Rect::from_min_size(
                                pos2(rect.left() + thumb_inset + 2.0, rect.center().y - th * 0.5),
                                vec2(tw, th),
                            );
                            painter.rect_filled(
                                thumb_rect,
                                CornerRadius::same(thumb_rad),
                                Color32::from_rgb(0x18, 0x18, 0x1B),
                            );
                            if let Some(tex) = thumb_tex {
                                painter.image(
                                    tex.id(),
                                    thumb_rect,
                                    egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                                    Color32::WHITE,
                                );
                            } else if !is_compact && !slim_card {
                                paint_icon_with_text(
                                    ui,
                                    thumb_rect,
                                    Icon::Film,
                                    13.0,
                                    "Đang tải...",
                                    FontId::proportional(10.0),
                                    Color32::from_rgb(0x77, 0x77, 0x77),
                                );
                            } else {
                                Icon::Film.paint(
                                    ui,
                                    thumb_rect.center(),
                                    14.0,
                                    Color32::from_rgb(0x77, 0x77, 0x77),
                                );
                            }

                            // Episode Info Column (scaled font size when narrow)
                            let info_left = thumb_rect.right() + 8.0;
                            let info_right = (rect.right() - 8.0).max(info_left + 36.0);
                            let info_w = info_right - info_left;

                            let title_font_px = if slim_card {
                                11.3
                            } else if is_compact {
                                12.0
                            } else {
                                12.5
                            };
                            let title_top = rect.top() + if is_compact { 5.0 } else if slim_card { 7.0 } else { 9.0 };
                            let title_bottom = rect.top() + if is_compact { 23.0 } else if slim_card { 38.0 } else { 44.0 };
                            let title_clip = egui::Rect::from_min_max(
                                pos2(info_left, title_top),
                                pos2(info_right, title_bottom),
                            );
                            let mut job = egui::text::LayoutJob::simple(
                                clean_title.clone(),
                                FontId::proportional(title_font_px),
                                COLOR_TEXT_PRIMARY,
                                info_w,
                            );
                            job.wrap.max_rows = if is_compact { 1 } else { 2 };
                            job.wrap.break_anywhere = false;
                            let galley = ui.fonts(|f| f.layout_job(job));
                            painter
                                .with_clip_rect(title_clip)
                                .galley(pos2(info_left, title_top), galley, COLOR_TEXT_PRIMARY);

                            // Status text & Progress bar
                            let watched = pct >= 90.0;
                            let (status_text, status_col, bar_col) = if is_selected {
                                (
                                    if pct > 0.0 {
                                        format!("Đang phát • {}%", pct.round() as i32)
                                    } else {
                                        "Đang phát".to_string()
                                    },
                                    COLOR_ACCENT,
                                    COLOR_ACCENT,
                                )
                            } else if watched {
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
                                    Color32::from_rgb(0x77, 0x77, 0x80),
                                    Color32::from_rgb(0x44, 0x44, 0x4A),
                                )
                            };

                            let status_font_px = if slim_card { 9.8 } else { 10.5 };
                            let status_y = rect.bottom() - if is_compact { 16.5 } else if slim_card { 18.0 } else { 20.5 };
                            if watched {
                                paint_icon_text_left(
                                    ui,
                                    pos2(info_left, status_y),
                                    Icon::CheckCircle,
                                    12.0,
                                    &status_text,
                                    FontId::proportional(status_font_px),
                                    status_col,
                                );
                            } else {
                                painter.text(
                                    pos2(info_left, status_y),
                                    egui::Align2::LEFT_CENTER,
                                    status_text,
                                    FontId::proportional(status_font_px),
                                    status_col,
                                );
                            }

                            let bar_y_bot = rect.bottom() - if is_compact { 5.5 } else { 6.5 };
                            let bar_h = if is_compact { 2.5 } else { 3.5 };
                            let bar_track = egui::Rect::from_min_max(
                                pos2(info_left, bar_y_bot - bar_h),
                                pos2(info_right, bar_y_bot),
                            );
                            painter.rect_filled(
                                bar_track,
                                CornerRadius::same(2),
                                Color32::from_rgba_unmultiplied(255, 255, 255, 24),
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
                        let resp = if is_compact {
                            resp.on_hover_text(&clean_title)
                        } else {
                            resp
                        };

                        // Right-Click Fluent Context Menu (100% localized Vietnamese)
                        let file_exists = ep_path.is_file();
                        resp.context_menu(|ui| {
                            ui.set_min_width(196.0);
                            if ui
                                .add_enabled(file_exists, menu_item(Icon::Play, "Phát tập này"))
                                .clicked()
                            {
                                action = Some(SidebarAction::SelectEpisode(ep_path.clone()));
                                ui.close_menu();
                            }
                            if ui.add(menu_item(Icon::Plus, "Thêm video...")).clicked() {
                                action = Some(SidebarAction::AddVideo);
                                ui.close_menu();
                            }
                            ui.separator();
                            if ui
                                .add_enabled(file_exists, menu_item(Icon::PencilSquare, "Đổi tên..."))
                                .clicked()
                            {
                                action = Some(SidebarAction::RenameVideo(ep_path.clone()));
                                ui.close_menu();
                            }
                            if ui
                                .add(menu_item(Icon::MinusCircle, "Bỏ khỏi danh sách"))
                                .clicked()
                            {
                                action = Some(SidebarAction::RemoveFromPlaylist(ep_path.clone()));
                                ui.close_menu();
                            }
                            if ui
                                .add_enabled(file_exists, menu_item(Icon::Trash, "Xóa vào Thùng rác..."))
                                .clicked()
                            {
                                action = Some(SidebarAction::DeleteVideo(ep_path.clone()));
                                ui.close_menu();
                            }
                            ui.separator();
                            if ui
                                .add_enabled(
                                    file_exists,
                                    menu_item(Icon::FolderOpen, "Mở thư mục chứa tệp"),
                                )
                                .clicked()
                            {
                                action = Some(SidebarAction::OpenFileLocation(ep_path.clone()));
                                ui.close_menu();
                            }
                            if ui
                                .add(menu_item(Icon::InformationCircle, "Thuộc tính video"))
                                .clicked()
                            {
                                action = Some(SidebarAction::ShowProperties(ep_path.clone()));
                                ui.close_menu();
                            }
                        });
                    }

                    // Fill remaining space so right-clicking empty sidebar area also opens `Thêm video...`
                    let rem_h = ui.available_height();
                    if rem_h > 20.0 {
                        let (_, empty_resp) = ui.allocate_exact_size(
                            vec2(ui.available_width(), rem_h),
                            Sense::click(),
                        );
                        empty_resp.context_menu(|ui| {
                            ui.set_min_width(176.0);
                            if ui.add(menu_item(Icon::Plus, "Thêm video...")).clicked() {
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
    icon_square_button(ui, icon, 26.0, 14.5, COLOR_TEXT_PRIMARY, border_subtle())
        .on_hover_text(tooltip)
        .clicked()
}

fn menu_item(icon: Icon, text: &str) -> egui::Button<'static> {
    egui::Button::image_and_text(
        icon.image(15.0, COLOR_TEXT_PRIMARY),
        RichText::new(text.to_owned()).size(13.0),
    )
}
