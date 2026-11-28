use egui::{
    pos2, vec2, Align, Area, Color32, Context, CornerRadius, CursorIcon, FontId, Frame, Id, Layout,
    Order, Pos2, RichText, Sense, Stroke, StrokeKind, TextureHandle, Ui,
};

use crate::ui::icons::Icon;
use crate::ui::marquee::MarqueeState;
use crate::ui::theme::{
    border_subtle, circle_accent_button, clickable_seek_slider, clickable_volume_slider,
    ghost_bar_button, COLOR_ACCENT, COLOR_BG_CARD, COLOR_TEXT_PRIMARY,
};
use crate::utils::format_time_ms;

pub const PLAYBACK_SPEEDS: &[f32] = &[0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0];

#[derive(Debug, Clone)]
pub enum ControlsAction {
    TogglePlay,
    PrevEpisode,
    NextEpisode,
    SeekRelative(f64),
    SeekPercentage(f32),
    VolumeChanged(i32),
    ToggleMute,
    SpeedChanged(f32),
    EnterFullscreen,
    OpenPopout,
    TogglePlaylist,
}

#[derive(Default)]
pub struct ControlsBarState {
    pub marquee: MarqueeState,
    pub show_remaining_time: bool,
    pub is_seeking: bool,
    pub speed_menu_open: bool,
}

pub struct ControlsBarProps<'a> {
    pub title: &'a str,
    pub is_playing: bool,
    pub current_ms: i64,
    pub total_ms: i64,
    pub volume: i32,
    pub is_muted: bool,
    pub speed: f32,
    pub is_playlist_visible: bool,
    pub allow_hover_popups: bool,
}

pub struct ControlsRenderResult {
    pub action: Option<ControlsAction>,
    pub hover_seek_ms: Option<(i64, Pos2, f32)>, // (hover_ms, cursor_pos, slider_top_y)
}

impl ControlsBarState {
    pub fn close_popups(&mut self) {
        self.speed_menu_open = false;
    }

    pub fn render(
        &mut self,
        ui: &mut Ui,
        props: &ControlsBarProps<'_>,
    ) -> ControlsRenderResult {
        let mut action = None;
        let mut hover_seek_ms = None;

        if !props.allow_hover_popups {
            self.speed_menu_open = false;
        }

        Frame::NONE
            .fill(COLOR_BG_CARD)
            .stroke(Stroke::new(1.0_f32, border_subtle()))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 5.0);

                // Row 1: Video Title with Horizontal Marquee (never clips or distorts surrounding controls)
                ui.horizontal(|ui| {
                    ui.add(Icon::Film.image(14.0, Color32::from_rgb(0x88, 0x88, 0x88)));
                    let display_title = if props.title.trim().is_empty() {
                        "Chưa phát video"
                    } else {
                        props.title
                    };
                    self.marquee.draw(
                        ui,
                        display_title,
                        FontId::proportional(12.5),
                        Color32::from_rgb(0xE2, 0xE2, 0xE2),
                        Some(COLOR_BG_CARD),
                        20.0,
                    );
                });

                // Row 2: Seek Slider tightly coupled with Current & Total/Remaining Time
                let cur_str = format_time_ms(props.current_ms);
                let tot_str = if self.show_remaining_time {
                    let rem = (props.total_ms - props.current_ms).max(0);
                    format!("-{}", format_time_ms(rem))
                } else {
                    format_time_ms(props.total_ms)
                };
                let pct = if props.total_ms > 0 {
                    (props.current_ms as f32 / props.total_ms as f32).clamp(0.0, 1.0)
                } else {
                    0.0
                };

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    ui.add_sized(
                        vec2(48.0, 20.0),
                        egui::Label::new(
                            RichText::new(&cur_str)
                                .font(FontId::monospace(12.0))
                                .color(Color32::from_rgb(0xD4, 0xD4, 0xD4)),
                        ),
                    );

                    // Reserve right-side width for total/remaining timestamp
                    let right_lbl_w = 54.0f32;
                    let slider_w = (ui.available_width() - right_lbl_w - 10.0).max(40.0);
                    let seek_out = ui
                        .allocate_ui_with_layout(
                            vec2(slider_w, 20.0),
                            Layout::left_to_right(Align::Center),
                            |ui| clickable_seek_slider(ui, pct, 20.0),
                        )
                        .inner;

                    self.is_seeking = seek_out.is_dragging;
                    if let Some(target_pct) = seek_out.seek_to_pct {
                        action = Some(ControlsAction::SeekPercentage(target_pct));
                    }
                    if props.allow_hover_popups && props.total_ms > 0 {
                        if let Some((h_pct, h_pos, top_y)) = seek_out.hover_info {
                            let ms = ((h_pct as f64) * (props.total_ms as f64)).round() as i64;
                            hover_seek_ms = Some((ms, h_pos, top_y));
                        }
                    }

                    let (tot_rect, tot_resp) =
                        ui.allocate_exact_size(vec2(right_lbl_w, 20.0), Sense::click());
                    if tot_resp.hovered() {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    let tot_col = if tot_resp.hovered() {
                        Color32::WHITE
                    } else {
                        Color32::from_rgb(0x90, 0x90, 0x90)
                    };
                    ui.painter().text(
                        pos2(tot_rect.left(), tot_rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        &tot_str,
                        FontId::monospace(12.0),
                        tot_col,
                    );
                    if tot_resp
                        .on_hover_text(
                            "Bấm để chuyển đổi giữa thời lượng tổng và thời gian còn lại",
                        )
                        .clicked()
                    {
                        self.show_remaining_time = !self.show_remaining_time;
                    }
                });

                // Row 3: 3 Balanced Clusters — Left (Volume) | Center (Transport) | Right (Speed & View)
                ui.add_space(1.0);
                let row_h = 38.0f32;
                let full_w = ui.available_width();
                let (row_rect, _) = ui.allocate_exact_size(vec2(full_w, row_h), Sense::hover());

                let speed_label = format_speed_label(props.speed);
                let speed_galley = ui.fonts(|f| {
                    f.layout_no_wrap(
                        speed_label.clone(),
                        FontId::proportional(12.5),
                        COLOR_TEXT_PRIMARY,
                    )
                });
                // Guarantee speed button never truncates `1.0x`, `1.75x`, `0.75x`, etc.
                let speed_btn_w = (speed_galley.size().x + 22.0).max(56.0);

                // Left Cluster: Volume
                let left_w = 114.0f32.min(full_w * 0.28);
                let left_rect = egui::Rect::from_min_max(
                    row_rect.min,
                    pos2(row_rect.left() + left_w, row_rect.bottom()),
                );
                let mut left_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(left_rect)
                        .layout(Layout::left_to_right(Align::Center)),
                );
                left_ui.spacing_mut().item_spacing.x = 4.0;
                let vol_icon = if props.is_muted || props.volume == 0 {
                    Icon::SpeakerXMark
                } else {
                    Icon::SpeakerWave
                };
                if ghost_bar_button(&mut left_ui, vol_icon, None, vec2(32.0, 32.0), false)
                    .on_hover_text("Tắt/Bật tiếng (M)")
                    .clicked()
                {
                    action = Some(ControlsAction::ToggleMute);
                }
                let vol_slider_w = (left_ui.available_width()).clamp(42.0, 72.0);
                if let Some(new_vol) = clickable_volume_slider(&mut left_ui, props.volume, vol_slider_w)
                {
                    action = Some(ControlsAction::VolumeChanged(new_vol));
                }

                // Right Cluster: Speed + Divider + Popout + Playlist + Fullscreen
                let right_w = speed_btn_w + 12.0 + 32.0 * 3.0 + 12.0;
                let right_rect = egui::Rect::from_min_max(
                    pos2((row_rect.right() - right_w).max(left_rect.right()), row_rect.top()),
                    row_rect.max,
                );
                let speed_btn_screen_rect: Option<egui::Rect>;
                {
                    let mut right_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(right_rect)
                            .layout(Layout::right_to_left(Align::Center)),
                    );
                    right_ui.spacing_mut().item_spacing.x = 3.0;

                    if ghost_bar_button(
                        &mut right_ui,
                        Icon::ArrowsPointingOut,
                        None,
                        vec2(32.0, 32.0),
                        false,
                    )
                    .on_hover_text("Toàn màn hình (F / Đúp chuột)")
                    .clicked()
                    {
                        action = Some(ControlsAction::EnterFullscreen);
                    }
                    if ghost_bar_button(
                        &mut right_ui,
                        Icon::QueueList,
                        None,
                        vec2(32.0, 32.0),
                        props.is_playlist_visible,
                    )
                    .on_hover_text("Bật/Tắt khung danh sách tập (B)")
                    .clicked()
                    {
                        action = Some(ControlsAction::TogglePlaylist);
                    }
                    if ghost_bar_button(
                        &mut right_ui,
                        Icon::ArrowTopRightOnSquare,
                        None,
                        vec2(32.0, 32.0),
                        false,
                    )
                    .on_hover_text("Mở cửa sổ video thu nhỏ nổi (Mini Player)")
                    .clicked()
                    {
                        action = Some(ControlsAction::OpenPopout);
                    }

                    // Subtle vertical divider
                    let (div_r, _) =
                        right_ui.allocate_exact_size(vec2(6.0, 18.0), Sense::hover());
                    right_ui.painter().line_segment(
                        [
                            pos2(div_r.center().x, div_r.top()),
                            pos2(div_r.center().x, div_r.bottom()),
                        ],
                        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 30)),
                    );

                    // Flexible non-clipping Speed Button
                    let (spd_rect, spd_resp) =
                        right_ui.allocate_exact_size(vec2(speed_btn_w, 30.0), Sense::click());
                    speed_btn_screen_rect = Some(spd_rect);
                    if spd_resp.hovered() {
                        right_ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    let spd_bg = if spd_resp.hovered() || self.speed_menu_open {
                        Color32::from_rgba_unmultiplied(255, 255, 255, 34)
                    } else {
                        Color32::from_rgba_unmultiplied(255, 255, 255, 16)
                    };
                    let spd_border = if spd_resp.hovered() || self.speed_menu_open {
                        Color32::from_rgba_unmultiplied(255, 255, 255, 58)
                    } else {
                        Color32::from_rgba_unmultiplied(255, 255, 255, 26)
                    };
                    right_ui
                        .painter()
                        .rect_filled(spd_rect, CornerRadius::same(8), spd_bg);
                    right_ui.painter().rect_stroke(
                        spd_rect,
                        CornerRadius::same(8),
                        Stroke::new(1.0_f32, spd_border),
                        StrokeKind::Inside,
                    );
                    right_ui.painter().text(
                        spd_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        &speed_label,
                        FontId::proportional(12.5),
                        Color32::from_rgb(0xEA, 0xEA, 0xEA),
                    );
                    if spd_resp.on_hover_text("Tốc độ phát ([ / ])").clicked() {
                        self.speed_menu_open = !self.speed_menu_open;
                    }
                }

                // Center Cluster: Primary Transport Controls (Backward, -5s, Play/Pause, +5s, Forward)
                let center_cluster_w = 32.0 + 54.0 + 38.0 + 54.0 + 32.0 + 16.0;
                let center_left = (row_rect.center().x - center_cluster_w * 0.5)
                    .max(left_rect.right() + 4.0);
                let center_right = (center_left + center_cluster_w).min(right_rect.left() - 4.0);
                if center_right > center_left + 80.0 {
                    let center_rect = egui::Rect::from_min_max(
                        pos2(center_left, row_rect.top()),
                        pos2(center_right, row_rect.bottom()),
                    );
                    let mut c_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(center_rect)
                            .layout(Layout::left_to_right(Align::Center)),
                    );
                    c_ui.spacing_mut().item_spacing.x = 4.0;

                    if ghost_bar_button(&mut c_ui, Icon::Backward, None, vec2(32.0, 32.0), false)
                        .on_hover_text("Tập trước (Ctrl+← / P)")
                        .clicked()
                    {
                        action = Some(ControlsAction::PrevEpisode);
                    }
                    if ghost_bar_button(
                        &mut c_ui,
                        Icon::ArrowUturnLeft,
                        Some("5s"),
                        vec2(54.0, 32.0),
                        false,
                    )
                    .on_hover_text("Tua lùi 5 giây (←)")
                    .clicked()
                    {
                        action = Some(ControlsAction::SeekRelative(-5.0));
                    }
                    let play_icon = if props.is_playing { Icon::Pause } else { Icon::Play };
                    if circle_accent_button(&mut c_ui, play_icon, 38.0, 18.0, 0)
                        .on_hover_text("Phát / Tạm dừng (Space)")
                        .clicked()
                    {
                        action = Some(ControlsAction::TogglePlay);
                    }
                    if ghost_bar_button(
                        &mut c_ui,
                        Icon::ArrowUturnRight,
                        Some("5s"),
                        vec2(54.0, 32.0),
                        false,
                    )
                    .on_hover_text("Tua tiến 5 giây (→)")
                    .clicked()
                    {
                        action = Some(ControlsAction::SeekRelative(5.0));
                    }
                    if ghost_bar_button(&mut c_ui, Icon::Forward, None, vec2(32.0, 32.0), false)
                        .on_hover_text("Tập tiếp theo (Ctrl+→ / N)")
                        .clicked()
                    {
                        action = Some(ControlsAction::NextEpisode);
                    }
                }

                // Speed Selector Popup Menu
                if let (true, Some(spd_btn_rect)) = (self.speed_menu_open, speed_btn_screen_rect) {
                    let popup_pos = pos2(
                        spd_btn_rect.left() - 18.0,
                        (spd_btn_rect.top() - 216.0).max(8.0),
                    );
                    let area_resp = Area::new(Id::new("fmp_speed_popup"))
                        .order(Order::Foreground)
                        .fixed_pos(popup_pos)
                        .show(ui.ctx(), |ui| {
                            Frame::NONE
                                .fill(Color32::from_rgb(0x20, 0x20, 0x20))
                                .stroke(Stroke::new(
                                    1.0_f32,
                                    Color32::from_rgba_unmultiplied(255, 255, 255, 38),
                                ))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(egui::Margin::same(5))
                                .show(ui, |ui| {
                                    ui.set_min_width(92.0);
                                    for &spd in PLAYBACK_SPEEDS {
                                        let selected = (spd - props.speed).abs() < 0.01;
                                        let (r, resp) = ui.allocate_exact_size(
                                            vec2(86.0, 26.0),
                                            Sense::click(),
                                        );
                                        if resp.hovered() {
                                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                        }
                                        let bg = if selected {
                                            COLOR_ACCENT
                                        } else if resp.hovered() {
                                            Color32::from_rgba_unmultiplied(255, 255, 255, 26)
                                        } else {
                                            Color32::TRANSPARENT
                                        };
                                        ui.painter().rect_filled(r, CornerRadius::same(5), bg);
                                        if selected {
                                            Icon::Check.paint(
                                                ui,
                                                pos2(r.left() + 15.0, r.center().y),
                                                14.0,
                                                Color32::WHITE,
                                            );
                                        }
                                        ui.painter().text(
                                            pos2(r.left() + 30.0, r.center().y),
                                            egui::Align2::LEFT_CENTER,
                                            format_speed_label(spd),
                                            FontId::proportional(12.5),
                                            Color32::WHITE,
                                        );
                                        if resp.clicked() {
                                            action = Some(ControlsAction::SpeedChanged(spd));
                                            self.speed_menu_open = false;
                                        }
                                    }
                                });
                        });

                    if ui.input(|i| i.pointer.any_pressed())
                        && !area_resp.response.hovered()
                        && !spd_btn_rect.contains(
                            ui.input(|i| i.pointer.interact_pos().unwrap_or_default()),
                        )
                    {
                        self.speed_menu_open = false;
                    }
                }
            });

        ControlsRenderResult {
            action,
            hover_seek_ms,
        }
    }
}

pub fn format_speed_label(speed: f32) -> String {
    let r = (speed * 100.0).round() / 100.0;
    let fract = (r.fract() * 100.0).round() as i32;
    if fract == 0 {
        format!("{:.1}x", r)
    } else if fract % 10 == 0 {
        format!("{:.1}x", r)
    } else {
        format!("{:.2}x", r)
    }
}

/// Render YouTube-style Seekbar Hover Thumbnail Preview card (`160x90` + timestamp), clamped inside viewport bounds.
pub fn render_seek_preview_popup(
    ctx: &Context,
    hover_ms: i64,
    cursor_x: f32,
    slider_top_y: f32,
    preview_tex: Option<&TextureHandle>,
) {
    let screen = ctx.screen_rect();
    let card_w = 174.0f32;
    let card_h = 122.0f32;

    let x = (cursor_x - card_w * 0.5).clamp(screen.left() + 8.0, (screen.right() - card_w - 8.0).max(8.0));
    let mut y = slider_top_y - card_h - 10.0;
    if y < screen.top() + 8.0 {
        y = slider_top_y + 28.0;
    }

    Area::new(Id::new("fmp_seek_preview_popup"))
        .order(Order::Tooltip)
        .interactable(false)
        .fixed_pos(pos2(x, y))
        .show(ctx, |ui| {
            Frame::NONE
                .fill(Color32::from_rgb(0x18, 0x18, 0x18))
                .stroke(Stroke::new(1.0_f32,
                    Color32::from_rgba_unmultiplied(255, 255, 255, 56),
                ))
                .corner_radius(CornerRadius::same(9))
                .inner_margin(egui::Margin::same(6))
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        let (img_rect, _) =
                            ui.allocate_exact_size(vec2(160.0, 90.0), Sense::hover());
                        ui.painter().rect_filled(
                            img_rect,
                            CornerRadius::same(6),
                            Color32::from_rgb(0x0E, 0x0E, 0x0E),
                        );
                        if let Some(tex) = preview_tex {
                            ui.painter().image(
                                tex.id(),
                                img_rect,
                                egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                                Color32::WHITE,
                            );
                        } else {
                            ui.painter().text(
                                img_rect.center(),
                                egui::Align2::CENTER_CENTER,
                                "Đang tải...",
                                FontId::proportional(11.5),
                                Color32::from_rgb(0x88, 0x88, 0x88),
                            );
                        }
                        ui.painter().rect_stroke(
                            img_rect,
                            CornerRadius::same(6),
                            Stroke::new(1.0_f32, border_subtle()),
                            StrokeKind::Inside,
                        );
                        ui.add_space(3.0);
                        ui.label(
                            RichText::new(format_time_ms(hover_ms))
                                .font(FontId::monospace(12.0))
                                .strong()
                                .color(Color32::WHITE),
                        );
                    });
                });
        });
}
