use std::time::{Duration, Instant};

use egui::{
    pos2, vec2, Align, Align2, Color32, Context, CornerRadius, CursorIcon, FontId, Layout, Pos2,
    Rect, RichText, Sense, Stroke, StrokeKind, TextureHandle, Ui,
};

use crate::player::SegmentPrompt;
use crate::ui::controls::{format_speed_label, PLAYBACK_SPEEDS};
use crate::ui::icons::{paint_icon_with_text, Icon};
use crate::ui::marquee::MarqueeState;
use crate::ui::theme::{
    border_strong, circle_accent_button, clickable_seek_slider,
    clickable_seek_slider_with_chapters, clickable_volume_slider, paint_vertical_gradient,
    shadow_popup, COLOR_ACCENT, COLOR_ACCENT_HOVER, COLOR_TEXT_PRIMARY,
};
use crate::utils::format_time_ms;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SegmentPromptAction {
    SkipToMs(i64),
    PlayNextEpisode,
    Dismiss,
}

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
    SpeedChanged(f32),
    CycleSubtitle,
    ToggleLoop,
    TakeScreenshot,
    EnterFullscreen,
    ExitFullscreen,
    SwitchToPlayerFullscreen,
    RestoreFromPopout,
}

/// Sleek top-center OSD feedback pill (`1.2s` hold + `0.25s` smooth fade) for volume, speed,
/// subtitle delay, seek, fit/fill, loop, and screenshot notifications.
#[derive(Default)]
pub struct OsdToast {
    icon: Option<Icon>,
    text: String,
    shown_at: Option<Instant>,
    hold_secs: f32,
}

impl OsdToast {
    pub fn show(&mut self, icon: Icon, text: impl Into<String>) {
        self.show_for(icon, text, 1.20);
    }

    pub fn show_for(&mut self, icon: Icon, text: impl Into<String>, hold_secs: f32) {
        self.icon = Some(icon);
        self.text = text.into();
        self.shown_at = Some(Instant::now());
        self.hold_secs = hold_secs.max(0.4);
    }

    pub fn render(&self, ui: &mut Ui, video_rect: Rect) {
        let (Some(shown_at), Some(icon)) = (self.shown_at, self.icon) else {
            return;
        };
        let elapsed = shown_at.elapsed().as_secs_f32();
        let hold = if self.hold_secs > 0.0 { self.hold_secs } else { 1.20 };
        let total = hold + 0.25_f32;
        if elapsed >= total || self.text.is_empty() {
            return;
        }
        let alpha = if elapsed < 0.12 {
            elapsed / 0.12
        } else if elapsed > hold {
            ((total - elapsed) / 0.25).clamp(0.0, 1.0)
        } else {
            1.0
        };
        ui.ctx().request_repaint_after(Duration::from_millis(16));

        let font = FontId::proportional(13.0);
        let tw = ui
            .painter()
            .layout_no_wrap(self.text.clone(), font.clone(), Color32::WHITE)
            .size()
            .x;
        let pill_w = (tw + 46.0).clamp(96.0, (video_rect.width() - 32.0).max(96.0));
        let pill_h = 34.0_f32;
        let pill_rect = Rect::from_center_size(
            pos2(video_rect.center().x, video_rect.top() + 42.0),
            vec2(pill_w, pill_h),
        );
        let a_bg = (224.0 * alpha).round() as u8;
        let a_bd = (34.0 * alpha).round() as u8;
        let a_fg = (255.0 * alpha).round() as u8;

        ui.painter().rect_filled(
            pill_rect,
            CornerRadius::same(17),
            Color32::from_rgba_unmultiplied(16, 16, 20, a_bg),
        );
        ui.painter().rect_stroke(
            pill_rect,
            CornerRadius::same(17),
            Stroke::new(0.75_f32, Color32::from_rgba_unmultiplied(255, 255, 255, a_bd)),
            StrokeKind::Inside,
        );
        paint_icon_with_text(
            ui,
            pill_rect,
            icon,
            15.0,
            &self.text,
            font,
            Color32::from_rgba_unmultiplied(255, 255, 255, a_fg),
        );
    }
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
    pub speed_menu_open: bool,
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
            speed_menu_open: false,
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
        self.speed_menu_open = false;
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
            if self.is_slider_dragging || self.speed_menu_open {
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
        speed: f32,
        has_active_sub: bool,
        is_looping: bool,
        chapter_pcts: &[f32],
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
            let seek_out =
                clickable_seek_slider_with_chapters(&mut bot_ui, pct, 20.0, chapter_pcts);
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
                    ui.spacing_mut().item_spacing.x = 8.0;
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
                        .add(egui::Button::image(v_icon.image(17.0, Color32::WHITE)).frame(false))
                        .on_hover_text("Tắt/Bật tiếng (M)")
                        .clicked()
                    {
                        self.last_activity = Instant::now();
                        action = Some(OverlayAction::ToggleMute);
                    }

                    // Fullscreen Speed Selector Pill (matches Windowed ControlsBar popup 1:1)
                    let spd_lbl = format_speed_label(speed);
                    let (sr, sresp) = ui.allocate_exact_size(vec2(56.0, 24.0), Sense::click());
                    if sresp.hovered() {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    let boosted = (speed - 1.0).abs() > 0.01;
                    ui.painter().rect_filled(
                        sr,
                        CornerRadius::same(12),
                        if self.speed_menu_open {
                            COLOR_ACCENT
                        } else if boosted {
                            Color32::from_rgba_unmultiplied(0, 120, 212, 130)
                        } else if sresp.hovered() {
                            Color32::from_rgba_unmultiplied(255, 255, 255, 32)
                        } else {
                            Color32::from_rgba_unmultiplied(255, 255, 255, 16)
                        },
                    );
                    ui.painter().text(
                        sr.center(),
                        Align2::CENTER_CENTER,
                        spd_lbl,
                        FontId::proportional(11.5),
                        Color32::WHITE,
                    );
                    if sresp.on_hover_text("Chọn tốc độ phát ([ / ])").clicked() {
                        self.last_activity = Instant::now();
                        self.speed_menu_open = !self.speed_menu_open;
                    }
                    if self.speed_menu_open {
                        let pop_w = 104.0_f32;
                        let pop_h = (PLAYBACK_SPEEDS.len() as f32) * 28.0 + 16.0;
                        let screen = ui.ctx().screen_rect();
                        let pop_x = (sr.center().x - pop_w * 0.5)
                            .clamp(screen.left() + 8.0, (screen.right() - pop_w - 8.0).max(8.0));
                        let pop_y = (sr.top() - pop_h - 12.0).max(screen.top() + 8.0);
                        let mut close_pop = false;
                        let area_resp = egui::Area::new(egui::Id::new("fmp_fs_speed_popup"))
                            .order(egui::Order::Foreground)
                            .fixed_pos(pos2(pop_x, pop_y))
                            .show(ui.ctx(), |ui| {
                                egui::Frame::NONE
                                    .fill(Color32::from_rgb(0x17, 0x17, 0x1A))
                                    .stroke(Stroke::new(0.75_f32, border_strong()))
                                    .corner_radius(CornerRadius::same(12))
                                    .inner_margin(egui::Margin::same(6))
                                    .shadow(shadow_popup())
                                    .show(ui, |ui| {
                                        ui.set_width(pop_w - 12.0);
                                        ui.spacing_mut().item_spacing.y = 2.0;
                                        for &spd in PLAYBACK_SPEEDS {
                                            let is_cur = (speed - spd).abs() < 0.01;
                                            let (r_it, it_resp) = ui.allocate_exact_size(
                                                vec2(ui.available_width(), 26.0),
                                                Sense::click(),
                                            );
                                            if it_resp.hovered() {
                                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                            }
                                            let row_bg = if is_cur {
                                                Color32::from_rgba_unmultiplied(0, 120, 212, 52)
                                            } else if it_resp.hovered() {
                                                Color32::from_rgba_unmultiplied(255, 255, 255, 20)
                                            } else {
                                                Color32::TRANSPARENT
                                            };
                                            if row_bg != Color32::TRANSPARENT {
                                                ui.painter().rect_filled(
                                                    r_it,
                                                    CornerRadius::same(7),
                                                    row_bg,
                                                );
                                            }
                                            if is_cur {
                                                Icon::Check.paint(
                                                    ui,
                                                    pos2(r_it.right() - 12.0, r_it.center().y),
                                                    12.0,
                                                    COLOR_ACCENT_HOVER,
                                                );
                                            }
                                            ui.painter().text(
                                                pos2(r_it.left() + 10.0, r_it.center().y),
                                                Align2::LEFT_CENTER,
                                                format_speed_label(spd),
                                                FontId::proportional(12.0),
                                                if is_cur {
                                                    Color32::WHITE
                                                } else {
                                                    COLOR_TEXT_PRIMARY
                                                },
                                            );
                                            if it_resp.clicked() {
                                                self.last_activity = Instant::now();
                                                action = Some(OverlayAction::SpeedChanged(spd));
                                                close_pop = true;
                                            }
                                        }
                                    });
                            });
                        let clicked_outside = ui.input(|i| i.pointer.any_pressed())
                            && ui.input(|i| i.pointer.interact_pos()).is_some_and(|pt| {
                                !area_resp.response.rect.contains(pt) && !sr.contains(pt)
                            });
                        if close_pop
                            || clicked_outside
                            || ui.input(|i| i.key_pressed(egui::Key::Escape))
                        {
                            self.speed_menu_open = false;
                        }
                    }

                    // Fullscreen Subtitle Track Cycle Button
                    let sub_col = if has_active_sub { COLOR_ACCENT } else { Color32::WHITE };
                    if ui
                        .add(egui::Button::image(Icon::ChatBubble.image(16.5, sub_col)).frame(false))
                        .on_hover_text("Chuyển nhanh phụ đề (G/H chỉnh độ trễ)")
                        .clicked()
                    {
                        self.last_activity = Instant::now();
                        action = Some(OverlayAction::CycleSubtitle);
                    }

                    // Fullscreen Loop Toggle
                    let loop_col = if is_looping { COLOR_ACCENT } else { Color32::WHITE };
                    if ui
                        .add(egui::Button::image(Icon::ArrowPath.image(16.0, loop_col)).frame(false))
                        .on_hover_text("Lặp lại tập hiện tại (R)")
                        .clicked()
                    {
                        self.last_activity = Instant::now();
                        action = Some(OverlayAction::ToggleLoop);
                    }

                    // Fullscreen Clean Screenshot Button
                    if ui
                        .add(
                            egui::Button::image(Icon::ComputerDesktop.image(16.0, Color32::WHITE))
                                .frame(false),
                        )
                        .on_hover_text("Chụp ảnh khung hình gốc (F12)")
                        .clicked()
                    {
                        self.last_activity = Instant::now();
                        action = Some(OverlayAction::TakeScreenshot);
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

/// Renders a sleek, non-intrusive floating Skip Opening / Skip Ending / Post-Credits-Safe
/// Next Episode Card in the bottom-right corner of the video stage.
#[allow(clippy::too_many_arguments)]
pub fn render_segment_prompt(
    ui: &mut Ui,
    video_rect: Rect,
    prompt: SegmentPrompt,
    next_ep_title: Option<&str>,
    next_ep_thumb: Option<&TextureHandle>,
    bottom_clearance: f32,
) -> Option<SegmentPromptAction> {
    if prompt == SegmentPrompt::None || video_rect.width() < 260.0 || video_rect.height() < 160.0 {
        return None;
    }

    let mut result = None;
    let margin_r = 22.0_f32;
    let margin_b = bottom_clearance.max(18.0);

    match prompt {
        SegmentPrompt::None => {}
        SegmentPrompt::SkipOpening { target_ms } => {
            let btn_w = 154.0_f32;
            let btn_h = 38.0_f32;
            let rect = Rect::from_min_size(
                pos2(
                    video_rect.right() - margin_r - btn_w,
                    video_rect.bottom() - margin_b - btn_h,
                ),
                vec2(btn_w, btn_h),
            );
            let resp = ui.interact(rect, ui.id().with("fmp_skip_op_btn"), Sense::click());
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            let bg = if resp.hovered() {
                COLOR_ACCENT
            } else {
                Color32::from_rgba_unmultiplied(16, 16, 20, 224)
            };
            let border = if resp.hovered() {
                COLOR_ACCENT
            } else {
                Color32::from_rgba_unmultiplied(0, 120, 212, 185)
            };
            ui.painter().rect_filled(rect, CornerRadius::same(19), bg);
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(19),
                Stroke::new(0.9_f32, border),
                StrokeKind::Inside,
            );
            paint_icon_with_text(
                ui,
                rect,
                Icon::Forward,
                15.0,
                "Bỏ qua Mở đầu",
                FontId::proportional(13.0),
                Color32::WHITE,
            );
            if resp.on_hover_text("Nhảy thẳng qua đoạn nhạc mở đầu").clicked() {
                result = Some(SegmentPromptAction::SkipToMs(target_ms));
            }
        }
        SegmentPrompt::SkipEndingWithPostCredits {
            target_ms,
            has_next,
        } => {
            // Dual-button bar: Primary "Bỏ qua Kết thúc" (preserves post-credits!) + Secondary "Tập tiếp theo"
            let skip_w = 150.0_f32;
            let next_w = if has_next { 126.0_f32 } else { 0.0 };
            let gap = if has_next { 8.0_f32 } else { 0.0 };
            let btn_h = 38.0_f32;
            let total_w = skip_w + gap + next_w;
            let start_x = video_rect.right() - margin_r - total_w;
            let y = video_rect.bottom() - margin_b - btn_h;

            let skip_rect = Rect::from_min_size(pos2(start_x, y), vec2(skip_w, btn_h));
            let s_resp = ui.interact(skip_rect, ui.id().with("fmp_skip_ed_btn"), Sense::click());
            if s_resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            ui.painter().rect_filled(
                skip_rect,
                CornerRadius::same(19),
                if s_resp.hovered() {
                    COLOR_ACCENT_HOVER
                } else {
                    COLOR_ACCENT
                },
            );
            paint_icon_with_text(
                ui,
                skip_rect,
                Icon::Forward,
                14.5,
                "Bỏ qua Kết thúc",
                FontId::proportional(12.5),
                Color32::WHITE,
            );
            if s_resp
                .on_hover_text("Nhảy qua Ending để xem cảnh hậu truyện (Post-Credits)")
                .clicked()
            {
                result = Some(SegmentPromptAction::SkipToMs(target_ms));
            }

            if has_next {
                let next_rect =
                    Rect::from_min_size(pos2(skip_rect.right() + gap, y), vec2(next_w, btn_h));
                let n_resp =
                    ui.interact(next_rect, ui.id().with("fmp_skip_ed_next_btn"), Sense::click());
                if n_resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                let bg = if n_resp.hovered() {
                    COLOR_ACCENT
                } else {
                    Color32::from_rgba_unmultiplied(16, 16, 20, 224)
                };
                ui.painter().rect_filled(next_rect, CornerRadius::same(19), bg);
                ui.painter().rect_stroke(
                    next_rect,
                    CornerRadius::same(19),
                    Stroke::new(0.75_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 34)),
                    StrokeKind::Inside,
                );
                paint_icon_with_text(
                    ui,
                    next_rect,
                    Icon::Play,
                    13.5,
                    "Tập tiếp theo",
                    FontId::proportional(12.0),
                    Color32::WHITE,
                );
                if n_resp.clicked() {
                    result = Some(SegmentPromptAction::PlayNextEpisode);
                }
            }
        }
        SegmentPrompt::NextEpisodeAtEnding | SegmentPrompt::NextEpisodeNearEnd => {
            // Sleek floating Next Episode Card (`296 x 80`) with thumbnail, clean title, Play CTA & Dismiss
            let card_w = 296.0_f32.min(video_rect.width() - 32.0);
            let card_h = 80.0_f32;
            let card_rect = Rect::from_min_size(
                pos2(
                    video_rect.right() - margin_r - card_w,
                    video_rect.bottom() - margin_b - card_h,
                ),
                vec2(card_w, card_h),
            );
            let p = ui.painter();
            p.rect_filled(
                card_rect,
                CornerRadius::same(14),
                Color32::from_rgba_unmultiplied(16, 16, 20, 236),
            );
            p.rect_stroke(
                card_rect,
                CornerRadius::same(14),
                Stroke::new(0.75_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 28)),
                StrokeKind::Inside,
            );

            // Thumbnail on left
            let thumb_r = Rect::from_min_size(
                pos2(card_rect.left() + 10.0, card_rect.center().y - 28.0),
                vec2(96.0, 56.0),
            );
            p.rect_filled(thumb_r, CornerRadius::same(8), Color32::from_rgb(0x1E, 0x1E, 0x22));
            if let Some(tex) = next_ep_thumb {
                p.image(
                    tex.id(),
                    thumb_r,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            } else {
                Icon::Film.paint(ui, thumb_r.center(), 18.0, Color32::from_rgb(0x88, 0x88, 0x90));
            }

            // Dismiss `×` top-right
            let close_r = Rect::from_min_size(
                pos2(card_rect.right() - 26.0, card_rect.top() + 6.0),
                vec2(20.0, 20.0),
            );
            let close_resp =
                ui.interact(close_r, ui.id().with("fmp_next_ep_dismiss"), Sense::click());
            if close_resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                p.circle_filled(
                    close_r.center(),
                    10.0,
                    Color32::from_rgba_unmultiplied(255, 255, 255, 28),
                );
            }
            Icon::XMark.paint(ui, close_r.center(), 12.0, Color32::from_rgb(0xC0, 0xC0, 0xC8));
            if close_resp.on_hover_text("Ẩn gợi ý này").clicked() {
                return Some(SegmentPromptAction::Dismiss);
            }

            let info_l = thumb_r.right() + 10.0;
            let info_r = card_rect.right() - 10.0;
            p.text(
                pos2(info_l, card_rect.top() + 16.0),
                Align2::LEFT_CENTER,
                "TẬP TIẾP THEO",
                FontId::proportional(9.5),
                COLOR_ACCENT,
            );
            let ep_name = next_ep_title.unwrap_or("Tập tiếp theo");
            let title_clip = Rect::from_min_max(
                pos2(info_l, card_rect.top() + 23.0),
                pos2(info_r - 16.0, card_rect.top() + 43.0),
            );
            p.with_clip_rect(title_clip).text(
                pos2(info_l, card_rect.top() + 33.0),
                Align2::LEFT_CENTER,
                ep_name,
                FontId::proportional(12.0),
                Color32::WHITE,
            );

            // Fluent Accent Play Next Pill CTA (unified primary accent, zero night-glare)
            let play_r = Rect::from_min_size(
                pos2(info_l, card_rect.bottom() - 32.0),
                vec2(106.0, 24.0),
            );
            let play_resp =
                ui.interact(play_r, ui.id().with("fmp_next_ep_play_btn"), Sense::click());
            if play_resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            p.rect_filled(
                play_r,
                CornerRadius::same(12),
                if play_resp.hovered() {
                    COLOR_ACCENT_HOVER
                } else {
                    COLOR_ACCENT
                },
            );
            paint_icon_with_text(
                ui,
                play_r,
                Icon::Play,
                11.5,
                "Phát ngay",
                FontId::proportional(11.5),
                Color32::WHITE,
            );
            if play_resp.clicked() {
                result = Some(SegmentPromptAction::PlayNextEpisode);
            }
        }
    }

    result
}
