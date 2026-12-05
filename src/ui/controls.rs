use egui::{
    pos2, vec2, Align, Area, Color32, Context, CornerRadius, CursorIcon, FontId, Frame, Id, Layout,
    Order, Pos2, RichText, Sense, Stroke, StrokeKind, TextureHandle, Ui,
};

use crate::player::TrackOption;
use crate::ui::icons::Icon;
use crate::ui::marquee::MarqueeState;
use crate::ui::theme::{
    border_subtle, circle_accent_button, clickable_seek_slider_with_chapters,
    clickable_volume_slider, ghost_bar_button, COLOR_ACCENT, COLOR_TEXT_MUTED, COLOR_TEXT_PRIMARY,
    COLOR_TEXT_SECONDARY,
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
    SelectSubtitleTrack(i32),
    SelectAudioTrack(i32),
    LoadExternalSubtitle,
    AdjustSubtitleDelayMs(i64),
    ResetSubtitleDelay,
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
    pub track_menu_open: bool,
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
    pub subtitle_tracks: &'a [TrackOption],
    pub active_subtitle_id: i32,
    pub audio_tracks: &'a [TrackOption],
    pub active_audio_id: i32,
    pub subtitle_delay_ms: i64,
    pub chapter_pcts: &'a [f32],
}

pub struct ControlsRenderResult {
    pub action: Option<ControlsAction>,
    pub hover_seek_ms: Option<(i64, Pos2, f32)>, // (hover_ms, cursor_pos, slider_top_y)
}

impl ControlsBarState {
    pub fn close_popups(&mut self) {
        self.speed_menu_open = false;
        self.track_menu_open = false;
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
            self.track_menu_open = false;
        }

        Frame::NONE
            .fill(Color32::from_rgb(0x14, 0x14, 0x16))
            .stroke(Stroke::new(0.75_f32, border_subtle()))
            .corner_radius(CornerRadius::same(14))
            .inner_margin(egui::Margin::symmetric(16, 10))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 5.0);

                // Row 1: Video Title (calm neutral icon & hover-activated marquee so it never distracts below subtitles)
                ui.horizontal(|ui| {
                    ui.add(Icon::Film.image(14.0, COLOR_TEXT_SECONDARY));
                    let display_title = if props.title.trim().is_empty() {
                        "Chưa phát video"
                    } else {
                        props.title
                    };
                    self.marquee.draw(
                        ui,
                        display_title,
                        FontId::proportional(13.0),
                        COLOR_TEXT_PRIMARY,
                        Some(Color32::from_rgb(0x14, 0x14, 0x16)),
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
                            |ui| {
                                clickable_seek_slider_with_chapters(
                                    ui,
                                    pct,
                                    20.0,
                                    props.chapter_pcts,
                                )
                            },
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
                // Fixed minimum 62px width guarantees zero horizontal jitter on adjacent buttons when toggling 1.0x <-> 1.75x
                let speed_btn_w = (speed_galley.size().x + 22.0).max(62.0);

                // Left Cluster: Volume + Percentage Readout
                let left_w = 152.0f32.min(full_w * 0.30);
                let left_rect = egui::Rect::from_min_max(
                    row_rect.min,
                    pos2(row_rect.left() + left_w, row_rect.bottom()),
                );
                let mut left_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(left_rect)
                        .layout(Layout::left_to_right(Align::Center)),
                );
                left_ui.spacing_mut().item_spacing.x = 5.0;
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
                let vol_slider_w = (left_ui.available_width() - 36.0).clamp(44.0, 74.0);
                if let Some(new_vol) = clickable_volume_slider(&mut left_ui, props.volume, vol_slider_w)
                {
                    action = Some(ControlsAction::VolumeChanged(new_vol));
                }
                let vol_display = if props.is_muted { 0 } else { props.volume.clamp(0, 100) };
                left_ui.label(
                    RichText::new(format!("{vol_display}%"))
                        .font(FontId::monospace(11.0))
                        .color(Color32::from_rgb(0x8C, 0x8C, 0x94)),
                );

                // Right Cluster: Subtitles/Audio + Speed + Divider + Popout + Playlist + Fullscreen
                let right_w = 32.0 + 4.0 + speed_btn_w + 12.0 + 32.0 * 3.0 + 12.0;
                let right_rect = egui::Rect::from_min_max(
                    pos2((row_rect.right() - right_w).max(left_rect.right()), row_rect.top()),
                    row_rect.max,
                );
                let speed_btn_screen_rect: Option<egui::Rect>;
                let track_btn_screen_rect: Option<egui::Rect>;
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
                    .on_hover_text("Toàn màn hình video (F / Đúp chuột) • Toàn màn hình kèm danh sách (Shift+F)")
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

                    // Flexible non-clipping Speed Pill Button (highlighted when speed != 1.0x)
                    let (spd_rect, spd_resp) =
                        right_ui.allocate_exact_size(vec2(speed_btn_w, 30.0), Sense::click());
                    speed_btn_screen_rect = Some(spd_rect);
                    if spd_resp.hovered() {
                        right_ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    let is_boosted = (props.speed - 1.0).abs() > 0.01;
                    let spd_bg = if self.speed_menu_open {
                        COLOR_ACCENT
                    } else if is_boosted {
                        if spd_resp.hovered() {
                            Color32::from_rgba_unmultiplied(0, 120, 212, 165)
                        } else {
                            Color32::from_rgba_unmultiplied(0, 120, 212, 110)
                        }
                    } else if spd_resp.hovered() {
                        Color32::from_rgba_unmultiplied(255, 255, 255, 26)
                    } else {
                        Color32::from_rgba_unmultiplied(255, 255, 255, 12)
                    };
                    let spd_border = if self.speed_menu_open || is_boosted {
                        Color32::from_rgba_unmultiplied(0, 120, 212, 160)
                    } else if spd_resp.hovered() {
                        Color32::from_rgba_unmultiplied(255, 255, 255, 36)
                    } else {
                        border_subtle()
                    };
                    right_ui
                        .painter()
                        .rect_filled(spd_rect, CornerRadius::same(15), spd_bg);
                    right_ui.painter().rect_stroke(
                        spd_rect,
                        CornerRadius::same(15),
                        Stroke::new(0.75_f32, spd_border),
                        StrokeKind::Inside,
                    );
                    right_ui.painter().text(
                        spd_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        &speed_label,
                        FontId::proportional(12.5),
                        Color32::WHITE,
                    );
                    if spd_resp.on_hover_text("Tốc độ phát ([ / ])").clicked() {
                        self.speed_menu_open = !self.speed_menu_open;
                        if self.speed_menu_open {
                            self.track_menu_open = false;
                        }
                    }

                    // Subtitles & Audio Tracks Button
                    let sub_active = props.active_subtitle_id >= 0 || self.track_menu_open;
                    let track_resp = ghost_bar_button(
                        &mut right_ui,
                        Icon::ChatBubble,
                        None,
                        vec2(32.0, 32.0),
                        sub_active,
                    )
                    .on_hover_text("Phụ đề & Kênh âm thanh (G / H chỉnh độ trễ phụ đề)");
                    track_btn_screen_rect = Some(track_resp.rect);
                    if track_resp.clicked() {
                        self.track_menu_open = !self.track_menu_open;
                        if self.track_menu_open {
                            self.speed_menu_open = false;
                        }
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
                    let row_h = 28.0_f32;
                    let row_gap = 2.0_f32;
                    let popup_w = 104.0_f32;
                    let popup_h = (PLAYBACK_SPEEDS.len() as f32) * row_h
                        + ((PLAYBACK_SPEEDS.len().saturating_sub(1)) as f32) * row_gap
                        + 12.0;
                    let screen = ui.ctx().screen_rect();
                    let popup_x = (spd_btn_rect.center().x - popup_w * 0.5)
                        .clamp(screen.left() + 8.0, (screen.right() - popup_w - 8.0).max(8.0));
                    let popup_y = (spd_btn_rect.top() - popup_h - 6.0).max(screen.top() + 8.0);
                    let popup_pos = pos2(popup_x, popup_y);

                    let mut speed_picked = false;
                    let mut row_interacted = false;
                    let area_resp = Area::new(Id::new("fmp_speed_popup"))
                        .order(Order::Foreground)
                        .fixed_pos(popup_pos)
                        .show(ui.ctx(), |ui| {
                            Frame::NONE
                                .fill(Color32::from_rgb(0x18, 0x18, 0x1B))
                                .stroke(Stroke::new(0.75_f32, border_subtle()))
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(egui::Margin::same(6))
                                .shadow(egui::Shadow {
                                    offset: [0, 6],
                                    blur: 18,
                                    spread: 0,
                                    color: Color32::from_rgba_unmultiplied(0, 0, 0, 150),
                                })
                                .show(ui, |ui| {
                                    ui.set_min_width(popup_w - 12.0);
                                    ui.spacing_mut().item_spacing.y = row_gap;
                                    for &spd in PLAYBACK_SPEEDS {
                                        let selected = (spd - props.speed).abs() < 0.01;
                                        let (r, resp) = ui.allocate_exact_size(
                                            vec2(popup_w - 12.0, row_h),
                                            Sense::click(),
                                        );
                                        if resp.hovered() || resp.is_pointer_button_down_on() {
                                            row_interacted = true;
                                        }
                                        if resp.hovered() {
                                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                        }
                                        let bg = if selected {
                                            COLOR_ACCENT
                                        } else if resp.hovered() {
                                            Color32::from_rgba_unmultiplied(255, 255, 255, 28)
                                        } else {
                                            Color32::TRANSPARENT
                                        };
                                        ui.painter().rect_filled(r, CornerRadius::same(6), bg);
                                        if selected {
                                            Icon::Check.paint(
                                                ui,
                                                pos2(r.left() + 15.0, r.center().y),
                                                14.0,
                                                Color32::WHITE,
                                            );
                                        }
                                        ui.painter().text(
                                            pos2(r.left() + 32.0, r.center().y),
                                            egui::Align2::LEFT_CENTER,
                                            format_speed_label(spd),
                                            FontId::proportional(12.5),
                                            Color32::WHITE,
                                        );
                                        if resp.clicked() {
                                            action = Some(ControlsAction::SpeedChanged(spd));
                                            speed_picked = true;
                                            self.speed_menu_open = false;
                                        }
                                    }
                                });
                        });

                    if !speed_picked && !row_interacted {
                        let esc_pressed = ui.input(|i| i.key_pressed(egui::Key::Escape));
                        let popup_rect = area_resp.response.rect;
                        let clicked_outside = ui.input(|i| {
                            i.pointer.any_pressed()
                                && i.pointer
                                    .interact_pos()
                                    .is_some_and(|p| !popup_rect.contains(p) && !spd_btn_rect.contains(p))
                        });
                        if esc_pressed || clicked_outside {
                            self.speed_menu_open = false;
                        }
                    }
                }

                // Subtitles & Audio Tracks Selector Popup Menu
                if let (true, Some(t_btn_rect)) = (self.track_menu_open, track_btn_screen_rect) {
                    let pop_w = 272.0_f32;
                    let sub_rows = props.subtitle_tracks.len().max(1).min(6);
                    let aud_rows = props.audio_tracks.len().max(1).min(5);
                    let est_h = 128.0 + (sub_rows + aud_rows) as f32 * 28.0;
                    let screen = ui.ctx().screen_rect();
                    let pop_x = (t_btn_rect.center().x - pop_w * 0.5)
                        .clamp(screen.left() + 8.0, (screen.right() - pop_w - 8.0).max(8.0));
                    let pop_y = (t_btn_rect.top() - est_h - 8.0).max(screen.top() + 8.0);

                    let mut close_track_menu = false;
                    let mut row_interacted = false;
                    let area_resp = Area::new(Id::new("fmp_track_popup"))
                        .order(Order::Foreground)
                        .fixed_pos(pos2(pop_x, pop_y))
                        .show(ui.ctx(), |ui| {
                            Frame::NONE
                                .fill(Color32::from_rgb(0x16, 0x16, 0x19))
                                .stroke(Stroke::new(0.75_f32, border_subtle()))
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(egui::Margin::same(10))
                                .shadow(egui::Shadow {
                                    offset: [0, 6],
                                    blur: 18,
                                    spread: 0,
                                    color: Color32::from_rgba_unmultiplied(0, 0, 0, 165),
                                })
                                .show(ui, |ui| {
                                    let inner_w = pop_w - 20.0;
                                    ui.set_width(inner_w);
                                    ui.spacing_mut().item_spacing.y = 4.0;

                                    // Section 1: Subtitles
                                    ui.horizontal(|ui| {
                                        ui.add(Icon::ChatBubble.image(14.0, COLOR_ACCENT));
                                        ui.label(
                                            RichText::new("Phụ đề")
                                                .size(12.5)
                                                .strong()
                                                .color(Color32::WHITE),
                                        );
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            let load_btn = ui.add(
                                                egui::Button::new(
                                                    RichText::new("+ Tải tệp...")
                                                        .size(11.0)
                                                        .color(COLOR_ACCENT),
                                                )
                                                .frame(false),
                                            );
                                            if load_btn.hovered() {
                                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                                row_interacted = true;
                                            }
                                            if load_btn
                                                .on_hover_text("Nạp tệp phụ đề ngoài (.srt, .ass, .vtt)")
                                                .clicked()
                                            {
                                                action = Some(ControlsAction::LoadExternalSubtitle);
                                                close_track_menu = true;
                                            }
                                        });
                                    });

                                    if props.subtitle_tracks.is_empty() {
                                        ui.label(
                                            RichText::new("Không có phụ đề nhúng (kéo thả .srt/.ass vào video)")
                                                .size(11.0)
                                                .color(COLOR_TEXT_MUTED),
                                        );
                                    } else {
                                        egui::ScrollArea::vertical()
                                            .id_salt("fmp_sub_tracks_scroll")
                                            .max_height(145.0)
                                            .show(ui, |ui| {
                                                for tr in props.subtitle_tracks {
                                                    let sel = tr.id == props.active_subtitle_id;
                                                    if track_option_row(ui, inner_w, &tr.name, sel, &mut row_interacted) {
                                                        action = Some(ControlsAction::SelectSubtitleTrack(tr.id));
                                                        close_track_menu = true;
                                                    }
                                                }
                                            });
                                    }

                                    // Compact Subtitle Delay Controls
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 5.0;
                                        ui.label(
                                            RichText::new(format!(
                                                "Độ trễ: {:+}ms",
                                                props.subtitle_delay_ms
                                            ))
                                            .size(11.0)
                                            .color(COLOR_TEXT_MUTED),
                                        );
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            if small_sync_btn(ui, "+100", &mut row_interacted) {
                                                action = Some(ControlsAction::AdjustSubtitleDelayMs(100));
                                            }
                                            if props.subtitle_delay_ms != 0
                                                && small_sync_btn(ui, "0", &mut row_interacted)
                                            {
                                                action = Some(ControlsAction::ResetSubtitleDelay);
                                            }
                                            if small_sync_btn(ui, "-100", &mut row_interacted) {
                                                action = Some(ControlsAction::AdjustSubtitleDelayMs(-100));
                                            }
                                        });
                                    });

                                    ui.separator();

                                    // Section 2: Audio Tracks
                                    ui.horizontal(|ui| {
                                        ui.add(Icon::SpeakerWave.image(14.0, COLOR_ACCENT));
                                        ui.label(
                                            RichText::new("Kênh âm thanh")
                                                .size(12.5)
                                                .strong()
                                                .color(Color32::WHITE),
                                        );
                                    });
                                    if props.audio_tracks.is_empty() {
                                        ui.label(
                                            RichText::new("Mặc định")
                                                .size(11.0)
                                                .color(COLOR_TEXT_MUTED),
                                        );
                                    } else {
                                        egui::ScrollArea::vertical()
                                            .id_salt("fmp_audio_tracks_scroll")
                                            .max_height(120.0)
                                            .show(ui, |ui| {
                                                for tr in props.audio_tracks {
                                                    let sel = tr.id == props.active_audio_id;
                                                    if track_option_row(ui, inner_w, &tr.name, sel, &mut row_interacted) {
                                                        action = Some(ControlsAction::SelectAudioTrack(tr.id));
                                                        close_track_menu = true;
                                                    }
                                                }
                                            });
                                    }
                                });
                        });

                    if close_track_menu {
                        self.track_menu_open = false;
                    } else if !row_interacted {
                        let popup_rect = area_resp.response.rect;
                        let esc_pressed = ui.input(|i| i.key_pressed(egui::Key::Escape));
                        let clicked_outside = ui.input(|i| {
                            i.pointer.any_pressed()
                                && i.pointer
                                    .interact_pos()
                                    .is_some_and(|p| !popup_rect.contains(p) && !t_btn_rect.contains(p))
                        });
                        if esc_pressed || clicked_outside {
                            self.track_menu_open = false;
                        }
                    }
                }
            });

        ControlsRenderResult {
            action,
            hover_seek_ms,
        }
    }
}

fn track_option_row(
    ui: &mut Ui,
    width: f32,
    label: &str,
    selected: bool,
    row_interacted: &mut bool,
) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(width, 26.0), Sense::click());
    if resp.hovered() || resp.is_pointer_button_down_on() {
        *row_interacted = true;
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let bg = if selected {
        COLOR_ACCENT
    } else if resp.hovered() {
        Color32::from_rgba_unmultiplied(255, 255, 255, 24)
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(r, CornerRadius::same(6), bg);
    if selected {
        Icon::Check.paint(ui, pos2(r.left() + 13.0, r.center().y), 13.0, Color32::WHITE);
    }
    let text_clip = egui::Rect::from_min_max(pos2(r.left() + 26.0, r.top()), pos2(r.right() - 6.0, r.bottom()));
    ui.painter().with_clip_rect(text_clip).text(
        pos2(r.left() + 28.0, r.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.0),
        Color32::WHITE,
    );
    resp.clicked()
}

fn small_sync_btn(ui: &mut Ui, label: &str, row_interacted: &mut bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(34.0, 20.0), Sense::click());
    if resp.hovered() || resp.is_pointer_button_down_on() {
        *row_interacted = true;
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let bg = if resp.hovered() {
        Color32::from_rgba_unmultiplied(255, 255, 255, 32)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 14)
    };
    ui.painter().rect_filled(r, CornerRadius::same(5), bg);
    ui.painter().text(
        r.center(),
        egui::Align2::CENTER_CENTER,
        label,
        FontId::monospace(10.0),
        Color32::WHITE,
    );
    resp.clicked()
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

/// Render YouTube-style Seekbar Hover Thumbnail Preview card (`168x94` + timestamp + optional chapter name).
pub fn render_seek_preview_popup(
    ctx: &Context,
    hover_ms: i64,
    cursor_x: f32,
    slider_top_y: f32,
    preview_tex: Option<&TextureHandle>,
    chapter_label: Option<&str>,
) {
    let screen = ctx.screen_rect();
    let img_w = 168.0_f32;
    let img_h = 94.0_f32;
    let card_w = img_w + 12.0;
    let has_chapter = chapter_label.is_some_and(|s| !s.trim().is_empty());
    let card_h = img_h + if has_chapter { 50.0 } else { 34.0 };

    let x = (cursor_x - card_w * 0.5)
        .clamp(screen.left() + 8.0, (screen.right() - card_w - 8.0).max(8.0));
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
                .fill(Color32::from_rgb(0x16, 0x16, 0x16))
                .stroke(Stroke::new(
                    1.0_f32,
                    Color32::from_rgba_unmultiplied(255, 255, 255, 52),
                ))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(egui::Margin::same(6))
                .shadow(egui::Shadow {
                    offset: [0, 6],
                    blur: 18,
                    spread: 0,
                    color: Color32::from_rgba_unmultiplied(0, 0, 0, 165),
                })
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        let (img_rect, _) =
                            ui.allocate_exact_size(vec2(img_w, img_h), Sense::hover());
                        ui.painter().rect_filled(
                            img_rect,
                            CornerRadius::same(6),
                            Color32::from_rgb(0x0C, 0x0C, 0x0C),
                        );
                        if let Some(tex) = preview_tex {
                            ui.painter().image(
                                tex.id(),
                                img_rect,
                                egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                                Color32::WHITE,
                            );
                        } else {
                            Icon::Film.paint(
                                ui,
                                pos2(img_rect.center().x, img_rect.center().y - 8.0),
                                20.0,
                                Color32::from_rgb(0x66, 0x66, 0x66),
                            );
                            ui.painter().text(
                                pos2(img_rect.center().x, img_rect.center().y + 14.0),
                                egui::Align2::CENTER_CENTER,
                                "Đang tải...",
                                FontId::proportional(11.0),
                                Color32::from_rgb(0x88, 0x88, 0x88),
                            );
                        }
                        ui.painter().rect_stroke(
                            img_rect,
                            CornerRadius::same(6),
                            Stroke::new(1.0_f32, border_subtle()),
                            StrokeKind::Inside,
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format_time_ms(hover_ms))
                                .font(FontId::monospace(12.0))
                                .strong()
                                .color(Color32::WHITE),
                        );
                        if let Some(ch) = chapter_label.filter(|s| !s.trim().is_empty()) {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(ch)
                                        .size(10.5)
                                        .color(Color32::from_rgb(0xB4, 0xB8, 0xC4)),
                                )
                                .truncate(),
                            );
                        }
                    });
                });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_menu_click_selects_every_speed_option() {
        let ctx = Context::default();
        egui_extras::install_image_loaders(&ctx);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(960.0, 600.0));

        for &target_spd in &[0.5_f32, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0] {
            let mut state = ControlsBarState {
                speed_menu_open: true,
                ..Default::default()
            };
            let current_spd = if (target_spd - 2.0).abs() < 0.01 { 1.0 } else { 2.0 };
            let props = ControlsBarProps {
                title: "Test Video.mp4",
                is_playing: true,
                current_ms: 10_000,
                total_ms: 60_000,
                volume: 80,
                is_muted: false,
                speed: current_spd,
                is_playlist_visible: true,
                allow_hover_popups: true,
                subtitle_tracks: &[],
                active_subtitle_id: -1,
                audio_tracks: &[],
                active_audio_id: -1,
                subtitle_delay_ms: 0,
                chapter_pcts: &[],
            };

            // Warmup frames so TopBottomPanel settles its height before reading popup_rect
            for _ in 0..2 {
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::TopBottomPanel::bottom("test_bar").show(ctx, |ui| {
                            state.render(ui, &props);
                        });
                    },
                );
            }

            let popup_rect = ctx
                .memory(|m| m.area_rect(Id::new("fmp_speed_popup")))
                .expect("speed popup rect");
            let idx = PLAYBACK_SPEEDS
                .iter()
                .position(|&s| (s - target_spd).abs() < 0.01)
                .expect("speed index");
            let click_pos = pos2(
                popup_rect.center().x,
                popup_rect.top() + 6.0 + (idx as f32) * 30.0 + 14.0,
            );

            // Frame 2: pointer down on target speed row (must NOT prematurely close popup!)
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events: vec![
                        egui::Event::PointerMoved(click_pos),
                        egui::Event::PointerButton {
                            pos: click_pos,
                            button: egui::PointerButton::Primary,
                            pressed: true,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                |ctx| {
                    egui::TopBottomPanel::bottom("test_bar").show(ctx, |ui| {
                        state.render(ui, &props);
                    });
                },
            );
            assert!(
                state.speed_menu_open,
                "popup closed prematurely on pointer-down for speed {target_spd}x"
            );

            // Frame 3: pointer up -> must emit `SpeedChanged(target_spd)` and close popup
            let mut got_action = None;
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events: vec![
                        egui::Event::PointerMoved(click_pos),
                        egui::Event::PointerButton {
                            pos: click_pos,
                            button: egui::PointerButton::Primary,
                            pressed: false,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                |ctx| {
                    egui::TopBottomPanel::bottom("test_bar").show(ctx, |ui| {
                        let out = state.render(ui, &props);
                        got_action = out.action;
                    });
                },
            );

            match got_action {
                Some(ControlsAction::SpeedChanged(s)) => {
                    assert!(
                        (s - target_spd).abs() < 0.01,
                        "expected {target_spd}x, got {s}x"
                    );
                }
                other => panic!("expected SpeedChanged({target_spd}x), got {other:?}"),
            }
            assert!(!state.speed_menu_open, "popup should close after selecting speed");
        }
    }
}
