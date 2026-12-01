use std::time::{Duration, Instant};

use egui::{
    pos2, vec2, Align, Align2, Color32, Context, CornerRadius, CursorIcon, FontId, Layout, Pos2,
    Rect, RichText, Sense, Stroke, StrokeKind, Ui,
};

use crate::ui::icons::{paint_icon_with_text, Icon};
use crate::ui::marquee::MarqueeState;
use crate::ui::theme::{
    circle_accent_button, clickable_seek_slider, clickable_volume_slider, paint_vertical_gradient,
    COLOR_ACCENT,
};
use crate::utils::format_time_ms;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayMode {
    Main,
    Fullscreen,
    Popout,
}

#[derive(Debug, Clone)]
pub enum OverlayAction {
    TogglePlay,
    PrevEpisode,
    NextEpisode,
    SeekRelative(f64),
    SeekPercentage(f32),
    VolumeChanged(i32),
    ToggleMute,
    EnterFullscreen,
    ExitFullscreen,
    SwitchToPlayerFullscreen,
    RestoreFromPopout,
}

/// Manages auto-hide timers (`2.5s`) and strict Windows Focus / `Alt+Tab` deactivation guards
/// so overlays immediately disappear when switching windows and never reappear without fresh user input.
pub struct OverlayController {
    visible: bool,
    last_activity: Instant,
    was_window_focused: bool,
    awaiting_user_interaction: bool,
    activation_cursor_pos: Option<Pos2>,
    last_pointer_pos: Option<Pos2>,
    pub is_slider_dragging: bool,
    pub fs_marquee: MarqueeState,
}

impl Default for OverlayController {
    fn default() -> Self {
        Self {
            visible: false,
            last_activity: Instant::now(),
            was_window_focused: true,
            awaiting_user_interaction: false,
            activation_cursor_pos: None,
            last_pointer_pos: None,
            is_slider_dragging: false,
            fs_marquee: MarqueeState::default(),
        }
    }
}

impl OverlayController {
    const AUTO_HIDE_DURATION: Duration = Duration::from_millis(2500);

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn hide_immediately(&mut self, mark_deactivated: bool) {
        self.visible = false;
        self.is_slider_dragging = false;
        if mark_deactivated {
            self.awaiting_user_interaction = true;
            self.activation_cursor_pos = None;
        }
    }

    pub fn show_from_explicit_action(&mut self, window_focused: bool) {
        if window_focused {
            self.awaiting_user_interaction = false;
            self.visible = true;
            self.last_activity = Instant::now();
        }
    }

    /// Synchronize focus/minimize state on every frame and update hover visibility + auto-hide timeout.
    pub fn update_frame(
        &mut self,
        ctx: &Context,
        window_focused: bool,
        video_rect: Rect,
        mode: OverlayMode,
    ) -> bool {
        if !window_focused {
            if self.was_window_focused || self.visible {
                self.hide_immediately(true);
            }
            self.was_window_focused = false;
            return false;
        }

        let cur_ptr = ctx.input(|i| i.pointer.latest_pos());
        if !self.was_window_focused {
            // Window just regained focus (e.g., via Alt+Tab): keep overlays hidden until fresh interaction!
            self.was_window_focused = true;
            self.activation_cursor_pos = cur_ptr;
            self.last_pointer_pos = cur_ptr;
            return false;
        }

        // Consume `awaiting_user_interaction` only when cursor moves >= 2px after refocus
        if self.awaiting_user_interaction {
            if let Some(p) = cur_ptr {
                match self.activation_cursor_pos {
                    None => {
                        self.activation_cursor_pos = Some(p);
                    }
                    Some(origin) => {
                        if (p.x - origin.x).abs() + (p.y - origin.y).abs() >= 2.0 {
                            self.awaiting_user_interaction = false;
                        }
                    }
                }
            }
        }

        // Detect pointer movement inside `video_rect`
        let moved = match (cur_ptr, self.last_pointer_pos) {
            (Some(a), Some(b)) => (a - b).length_sq() > 0.25,
            (Some(_), None) => true,
            _ => false,
        };
        self.last_pointer_pos = cur_ptr;

        let pointer_inside = cur_ptr.map(|p| video_rect.contains(p)).unwrap_or(false);

        if mode == OverlayMode::Main && !pointer_inside && !self.is_slider_dragging {
            self.visible = false;
        } else if pointer_inside && moved && !self.awaiting_user_interaction {
            self.visible = true;
            self.last_activity = Instant::now();
        }

        if self.visible {
            if self.is_slider_dragging {
                self.last_activity = Instant::now();
            } else {
                let elapsed = self.last_activity.elapsed();
                if elapsed >= Self::AUTO_HIDE_DURATION {
                    self.visible = false;
                } else {
                    ctx.request_repaint_after(Self::AUTO_HIDE_DURATION - elapsed);
                }
            }
        }

        // Hide mouse cursor in Fullscreen when overlay auto-hides and pointer rests over video
        if mode == OverlayMode::Fullscreen && pointer_inside && !self.visible {
            ctx.set_cursor_icon(CursorIcon::None);
        }

        window_focused && !self.awaiting_user_interaction
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render_on_video(
        &mut self,
        ui: &mut Ui,
        video_rect: Rect,
        mode: OverlayMode,
        title: &str,
        is_playing: bool,
        current_ms: i64,
        total_ms: i64,
        volume: i32,
        is_muted: bool,
    ) -> (Option<OverlayAction>, Option<(i64, Pos2, f32)>) {
        let fade_id = egui::Id::new((
            "fmp_overlay_fade",
            match mode {
                OverlayMode::Main => 0u8,
                OverlayMode::Fullscreen => 1u8,
                OverlayMode::Popout => 2u8,
            },
        ));
        let alpha_t = ui.ctx().animate_bool_with_time(fade_id, self.visible, 0.16);
        if alpha_t <= 0.01 {
            return (None, None);
        }

        let mut action = None;
        let mut hover_seek = None;

        // Touch activity timer if user interacts with overlay buttons
        let pad = match mode {
            OverlayMode::Fullscreen => vec2(38.0, 26.0),
            OverlayMode::Popout => vec2(12.0, 10.0),
            OverlayMode::Main => vec2(16.0, 14.0),
        };
        let inner_rect = video_rect.shrink2(pad);
        if inner_rect.width() < 80.0 || inner_rect.height() < 60.0 {
            return (None, None);
        }

        let mut ov_ui = ui.new_child(egui::UiBuilder::new().max_rect(video_rect));
        ov_ui.multiply_opacity(alpha_t);
        let ui = &mut ov_ui;

        // Smooth GPU-interpolated top & bottom cinematic vignettes in Fullscreen
        if mode == OverlayMode::Fullscreen {
            let top_vig = Rect::from_min_max(
                video_rect.min,
                pos2(video_rect.right(), video_rect.top() + 110.0),
            );
            paint_vertical_gradient(
                ui.painter(),
                top_vig,
                Color32::from_rgba_unmultiplied(0, 0, 0, 195),
                Color32::from_rgba_unmultiplied(0, 0, 0, 0),
            );
            let bot_vig = Rect::from_min_max(
                pos2(video_rect.left(), video_rect.bottom() - 140.0),
                video_rect.max,
            );
            paint_vertical_gradient(
                ui.painter(),
                bot_vig,
                Color32::from_rgba_unmultiplied(0, 0, 0, 0),
                Color32::from_rgba_unmultiplied(0, 0, 0, 215),
            );
        }

        // Top Bar
        match mode {
            OverlayMode::Main => {
                // Sleek compact circular Fullscreen icon button in top-right corner on hover
                let btn_size = vec2(36.0, 36.0);
                let btn_rect = Rect::from_min_size(
                    pos2(inner_rect.right() - btn_size.x, inner_rect.top()),
                    btn_size,
                );
                let resp = ui.interact(btn_rect, ui.id().with("fmp_main_fs_btn"), Sense::click());
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                let bg = if resp.hovered() {
                    COLOR_ACCENT
                } else {
                    Color32::from_rgba_unmultiplied(16, 16, 18, 185)
                };
                ui.painter().circle_filled(btn_rect.center(), 18.0, bg);
                ui.painter().circle_stroke(
                    btn_rect.center(),
                    18.0,
                    Stroke::new(
                        0.75_f32,
                        if resp.hovered() {
                            COLOR_ACCENT
                        } else {
                            Color32::from_rgba_unmultiplied(255, 255, 255, 28)
                        },
                    ),
                );
                Icon::ArrowsPointingOut.paint(ui, btn_rect.center(), 16.0, Color32::WHITE);
                if resp.on_hover_text("Toàn màn hình (F / Đúp chuột)").clicked() {
                    self.last_activity = Instant::now();
                    action = Some(OverlayAction::EnterFullscreen);
                }
            }
            OverlayMode::Fullscreen => {
                let top_h = 38.0;
                let exit_w = 136.0;
                let exit_rect = Rect::from_min_size(
                    pos2(inner_rect.right() - exit_w, inner_rect.top()),
                    vec2(exit_w, top_h),
                );
                if pill_overlay_button(ui, exit_rect, Some(Icon::ArrowsPointingIn), "Thu nhỏ (Esc)", 13.0) {
                    self.last_activity = Instant::now();
                    action = Some(OverlayAction::ExitFullscreen);
                }

                let pl_w = 148.0;
                let pl_rect = Rect::from_min_size(
                    pos2(exit_rect.left() - pl_w - 10.0, inner_rect.top()),
                    vec2(pl_w, top_h),
                );
                if pill_overlay_button(ui, pl_rect, Some(Icon::QueueList), "Danh sách (Shift+F)", 12.0) {
                    self.last_activity = Instant::now();
                    action = Some(OverlayAction::SwitchToPlayerFullscreen);
                }

                let pill_max_w = (pl_rect.left() - inner_rect.left() - 20.0).clamp(140.0, 560.0);
                let pill_rect =
                    Rect::from_min_size(inner_rect.min, vec2(pill_max_w, top_h));
                ui.painter().rect_filled(
                    pill_rect,
                    CornerRadius::same(19),
                    Color32::from_rgba_unmultiplied(16, 16, 18, 180),
                );
                ui.painter().rect_stroke(
                    pill_rect,
                    CornerRadius::same(19),
                    Stroke::new(0.75_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 22)),
                    StrokeKind::Inside,
                );
                let mut pill_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(pill_rect.shrink2(vec2(14.0, 6.0)))
                        .layout(Layout::left_to_right(Align::Center)),
                );
                pill_ui.add(Icon::Film.image(16.0, Color32::WHITE));
                let disp = if title.is_empty() {
                    "Fluent Media Player"
                } else {
                    title
                };
                self.fs_marquee.draw(
                    &mut pill_ui,
                    disp,
                    FontId::proportional(14.0),
                    Color32::WHITE,
                    None,
                    24.0,
                );
            }
            OverlayMode::Popout => {
                let pill_rect =
                    Rect::from_min_size(inner_rect.min, vec2(106.0, 24.0));
                ui.painter().rect_filled(
                    pill_rect,
                    CornerRadius::same(6),
                    Color32::from_rgba_unmultiplied(15, 15, 15, 185),
                );
                paint_icon_with_text(
                    ui,
                    pill_rect,
                    Icon::Film,
                    13.0,
                    "Mini Player",
                    FontId::proportional(11.0),
                    Color32::from_rgba_unmultiplied(255, 255, 255, 230),
                );

                let restore_rect = Rect::from_min_size(
                    pos2(inner_rect.right() - 86.0, inner_rect.top()),
                    vec2(86.0, 26.0),
                );
                if pill_overlay_button(ui, restore_rect, Some(Icon::ArrowsPointingIn), "Thu hồi", 11.5) {
                    self.last_activity = Instant::now();
                    action = Some(OverlayAction::RestoreFromPopout);
                }
            }
        }

        // Center Transport Cluster
        let (side_sz, seek_sz, play_d, spacing, font_side, font_play, seek_lbl) =
            match mode {
                OverlayMode::Fullscreen => (
                    vec2(56.0, 56.0),
                    vec2(76.0, 60.0),
                    84.0,
                    22.0,
                    16.5,
                    32.0,
                    "5s",
                ),
                OverlayMode::Popout => (
                    vec2(36.0, 36.0),
                    vec2(36.0, 36.0),
                    46.0,
                    10.0,
                    12.5,
                    20.0,
                    "",
                ),
                OverlayMode::Main => (
                    vec2(46.0, 46.0),
                    vec2(64.0, 50.0),
                    66.0,
                    16.0,
                    14.0,
                    26.0,
                    "5s",
                ),
            };

        let cluster_w = side_sz.x * 2.0 + seek_sz.x * 2.0 + play_d + spacing * 4.0;
        if inner_rect.width() >= cluster_w {
            let cy = video_rect.center().y;
            let cluster_rect = Rect::from_center_size(
                pos2(video_rect.center().x, cy),
                vec2(cluster_w, play_d),
            );
            let mut c_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(cluster_rect)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            c_ui.spacing_mut().item_spacing.x = spacing;

            if dark_circle_btn(&mut c_ui, Icon::Backward, "", side_sz, font_side) {
                self.last_activity = Instant::now();
                action = Some(OverlayAction::PrevEpisode);
            }
            if dark_circle_btn(&mut c_ui, Icon::ArrowUturnLeft, seek_lbl, seek_sz, font_side) {
                self.last_activity = Instant::now();
                action = Some(OverlayAction::SeekRelative(-5.0));
            }
            let play_icon = if is_playing { Icon::Pause } else { Icon::Play };
            if circle_accent_button(&mut c_ui, play_icon, play_d, font_play, 95).clicked() {
                self.last_activity = Instant::now();
                action = Some(OverlayAction::TogglePlay);
            }
            if dark_circle_btn(&mut c_ui, Icon::ArrowUturnRight, seek_lbl, seek_sz, font_side) {
                self.last_activity = Instant::now();
                action = Some(OverlayAction::SeekRelative(5.0));
            }
            if dark_circle_btn(&mut c_ui, Icon::Forward, "", side_sz, font_side) {
                self.last_activity = Instant::now();
                action = Some(OverlayAction::NextEpisode);
            }
        }

        // Bottom Bar for Fullscreen & Popout
        let pct = if total_ms > 0 {
            (current_ms as f32 / total_ms as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };

        if mode == OverlayMode::Fullscreen {
            let bot_h = 66.0;
            let bot_rect = Rect::from_min_max(
                pos2(inner_rect.left(), inner_rect.bottom() - bot_h),
                inner_rect.max,
            );
            ui.painter().rect_filled(
                bot_rect,
                CornerRadius::same(16),
                Color32::from_rgba_unmultiplied(16, 16, 18, 210),
            );
            ui.painter().rect_stroke(
                bot_rect,
                CornerRadius::same(16),
                Stroke::new(0.75_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 22)),
                StrokeKind::Inside,
            );

            let mut bot_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(bot_rect.shrink2(vec2(18.0, 10.0)))
                    .layout(Layout::top_down(Align::Min)),
            );
            let seek_out = clickable_seek_slider(&mut bot_ui, pct, 20.0);
            self.is_slider_dragging = seek_out.is_dragging;
            if let Some(target_pct) = seek_out.seek_to_pct {
                self.last_activity = Instant::now();
                action = Some(OverlayAction::SeekPercentage(target_pct));
            }
            if total_ms > 0 {
                if let Some((h_pct, h_pos, top_y)) = seek_out.hover_info {
                    let ms = ((h_pct as f64) * (total_ms as f64)).round() as i64;
                    hover_seek = Some((ms, h_pos, top_y));
                }
            }

            bot_ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format_time_ms(current_ms))
                        .font(FontId::monospace(13.0))
                        .strong()
                        .color(Color32::WHITE),
                );
                ui.label(RichText::new("/").color(Color32::from_rgb(0x66, 0x66, 0x66)));
                ui.label(
                    RichText::new(format_time_ms(total_ms))
                        .font(FontId::monospace(13.0))
                        .color(Color32::from_rgb(0xAA, 0xAA, 0xAA)),
                );

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(v) = clickable_volume_slider(ui, volume, 84.0) {
                        self.last_activity = Instant::now();
                        action = Some(OverlayAction::VolumeChanged(v));
                    }
                    let v_icon = if is_muted || volume == 0 {
                        Icon::SpeakerXMark
                    } else {
                        Icon::SpeakerWave
                    };
                    if ui
                        .add(egui::Button::image(v_icon.image(18.0, Color32::WHITE)).frame(false))
                        .clicked()
                    {
                        self.last_activity = Instant::now();
                        action = Some(OverlayAction::ToggleMute);
                    }
                });
            });
        } else if mode == OverlayMode::Popout {
            let bot_h = 38.0;
            let bot_rect = Rect::from_min_max(
                pos2(inner_rect.left(), inner_rect.bottom() - bot_h),
                inner_rect.max,
            );
            ui.painter().rect_filled(
                bot_rect.expand2(vec2(4.0, 2.0)),
                CornerRadius::same(8),
                Color32::from_rgba_unmultiplied(12, 12, 12, 195),
            );
            let mut bot_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(bot_rect)
                    .layout(Layout::top_down(Align::Center)),
            );
            let seek_out = clickable_seek_slider(&mut bot_ui, pct, 16.0);
            self.is_slider_dragging = seek_out.is_dragging;
            if let Some(target_pct) = seek_out.seek_to_pct {
                self.last_activity = Instant::now();
                action = Some(OverlayAction::SeekPercentage(target_pct));
            }
            let time_txt = format!(
                "{} / {}",
                format_time_ms(current_ms),
                format_time_ms(total_ms)
            );
            bot_ui.label(
                RichText::new(time_txt)
                    .font(FontId::monospace(11.0))
                    .color(Color32::from_rgb(0xCC, 0xCC, 0xCC)),
            );
        }

        (action, hover_seek)
    }
}

fn pill_overlay_button(
    ui: &mut Ui,
    rect: Rect,
    icon: Option<Icon>,
    text: &str,
    font_px: f32,
) -> bool {
    let resp = ui.interact(rect, ui.id().with(text), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let bg = if resp.hovered() {
        COLOR_ACCENT
    } else {
        Color32::from_rgba_unmultiplied(16, 16, 18, 195)
    };
    let border = if resp.hovered() {
        COLOR_ACCENT
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 24)
    };
    let rad = (rect.height() * 0.5).min(19.0) as u8;
    ui.painter().rect_filled(rect, CornerRadius::same(rad), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(rad),
        Stroke::new(0.75_f32, border),
        StrokeKind::Inside,
    );
    match icon {
        Some(ic) => paint_icon_with_text(
            ui,
            rect,
            ic,
            font_px + 3.0,
            text,
            FontId::proportional(font_px),
            Color32::WHITE,
        ),
        None => {
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                text,
                FontId::proportional(font_px),
                Color32::WHITE,
            );
        }
    }
    resp.clicked()
}

fn dark_circle_btn(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    size: egui::Vec2,
    font_px: f32,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let bg = if resp.hovered() {
        COLOR_ACCENT
    } else {
        Color32::from_rgba_unmultiplied(16, 16, 18, 185)
    };
    let border = if resp.hovered() {
        COLOR_ACCENT
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 24)
    };
    let r = (size.y * 0.5) as u8;
    ui.painter().rect_filled(rect, CornerRadius::same(r), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(r),
        Stroke::new(0.75_f32, border),
        StrokeKind::Inside,
    );
    let icon_px = if label.is_empty() {
        font_px * 1.35
    } else {
        font_px * 1.15
    };
    paint_icon_with_text(
        ui,
        rect,
        icon,
        icon_px,
        label,
        FontId::proportional(font_px * 0.85),
        Color32::WHITE,
    );
    resp.clicked()
}
