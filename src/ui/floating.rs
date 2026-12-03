use std::sync::Arc;

use egui::{
    pos2, vec2, Align, CentralPanel, Color32, Context, CornerRadius, FontId, Frame, IconData,
    Layout, Rect, RichText, Sense, Stroke, StrokeKind, TextureHandle, Ui, ViewportBuilder,
    ViewportId, WindowLevel,
};

use crate::ui::icons::{icon_text_button, Icon, IconButtonStyle};
use crate::ui::overlay::{OverlayAction, OverlayController, OverlayMode};
use crate::ui::theme::{COLOR_ACCENT, COLOR_ACCENT_HOVER};

/// Render the Main Window placeholder card while video is popped out to the Floating Mini Player.
pub fn render_popout_placeholder(ui: &mut Ui) -> bool {
    let mut restore_clicked = false;
    let avail = ui.available_size();
    let (rect, _) = ui.allocate_exact_size(avail, Sense::hover());

    ui.painter().rect_filled(
        rect,
        CornerRadius::same(12),
        Color32::from_rgb(0x14, 0x14, 0x14),
    );
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(12),
        Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 38)),
        StrokeKind::Inside,
    );

    let mut inner_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink(20.0))
            .layout(Layout::top_down(Align::Center)),
    );
    let top_pad = ((rect.height() - 170.0) * 0.5).max(12.0);
    inner_ui.add_space(top_pad);
    inner_ui.add(Icon::Tv.image(42.0, COLOR_ACCENT));
    inner_ui.add_space(8.0);
    inner_ui.label(
        RichText::new("Video đang phát ở chế độ Mini Player (Pop-out)")
            .font(FontId::proportional(15.0))
            .strong()
            .color(Color32::WHITE),
    );
    inner_ui.add_space(4.0);
    inner_ui.label(
        RichText::new(
            "Cửa sổ nổi đang ghim trên các ứng dụng khác. Bấm nút dưới để đưa video về lại đây.",
        )
        .font(FontId::proportional(12.0))
        .color(Color32::from_rgb(0x88, 0x88, 0x88)),
    );
    inner_ui.add_space(14.0);

    let resp = icon_text_button(
        &mut inner_ui,
        Icon::ArrowsPointingIn,
        "Thu Hồi Video Về Đây",
        vec2(176.0, 36.0),
        IconButtonStyle {
            radius: 6,
            ..IconButtonStyle::accent(COLOR_ACCENT, COLOR_ACCENT_HOVER)
        },
    );
    if resp.clicked() {
        restore_clicked = true;
    }

    restore_clicked
}

pub struct PopoutOutput {
    pub overlay_action: Option<OverlayAction>,
    pub volume_wheel_delta: i32,
    pub restore_requested: bool,
}

/// Render the Always-On-Top Floating Mini Player OS viewport (`520 x 292`).
#[allow(clippy::too_many_arguments)]
pub fn show_floating_mini_player(
    ctx: &Context,
    icon: Option<Arc<IconData>>,
    video_tex: Option<&TextureHandle>,
    video_aspect: f32,
    overlay: &mut OverlayController,
    title: &str,
    is_playing: bool,
    current_ms: i64,
    total_ms: i64,
    volume: i32,
    is_muted: bool,
) -> PopoutOutput {
    let mut out = PopoutOutput {
        overlay_action: None,
        volume_wheel_delta: 0,
        restore_requested: false,
    };

    let viewport_id = ViewportId::from_hash_of("fmp_floating_mini_player");
    let mut builder = ViewportBuilder::default()
        .with_title("Mini Player - Fluent Media Player")
        .with_inner_size([520.0, 292.0])
        .with_min_inner_size([320.0, 180.0])
        .with_window_level(WindowLevel::AlwaysOnTop);

    if let Some(ic) = icon {
        builder = builder.with_icon(ic);
    }

    ctx.show_viewport_immediate(viewport_id, builder, |vp_ctx, _class| {
        if vp_ctx.input(|i| i.viewport().close_requested()) {
            out.restore_requested = true;
            return;
        }

        let focused = vp_ctx.input(|i| i.focused);
        let minimized = vp_ctx.input(|i| i.viewport().minimized.unwrap_or(false));

        CentralPanel::default()
            .frame(Frame::NONE.fill(Color32::BLACK))
            .show(vp_ctx, |ui| {
                let full_rect = ui.max_rect();
                let resp = ui.allocate_rect(full_rect, Sense::click());

                draw_aspect_fitted_video(ui, full_rect, video_tex, video_aspect);

                if resp.double_clicked() {
                    out.restore_requested = true;
                }

                let scroll_y = ui.input(|i| i.smooth_scroll_delta.y);
                if scroll_y.abs() > 0.5 {
                    out.volume_wheel_delta = if scroll_y > 0.0 { 5 } else { -5 };
                }

                overlay.update_frame(
                    vp_ctx,
                    focused && !minimized,
                    full_rect,
                    OverlayMode::Popout,
                );

                let (act, _) = overlay.render_on_video(
                    ui,
                    full_rect,
                    OverlayMode::Popout,
                    title,
                    is_playing,
                    current_ms,
                    total_ms,
                    volume,
                    is_muted,
                    1.0,
                    false,
                    false,
                    &[],
                );
                if let Some(OverlayAction::RestoreFromPopout) = act {
                    out.restore_requested = true;
                } else {
                    out.overlay_action = act;
                }
            });
    });

    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VideoFitMode {
    #[default]
    Fit,
    Fill,
}

/// Draw a decoded video texture centered inside `container` with exact aspect-ratio letterboxing.
pub fn draw_aspect_fitted_video(
    ui: &mut Ui,
    container: Rect,
    video_tex: Option<&TextureHandle>,
    aspect_ratio: f32,
) {
    draw_video_with_fit_mode(ui, container, video_tex, aspect_ratio, VideoFitMode::Fit);
}

/// Draw a decoded video texture in either `Fit` (letterboxed) or `Fill` (edge-to-edge center crop).
pub fn draw_video_with_fit_mode(
    ui: &mut Ui,
    container: Rect,
    video_tex: Option<&TextureHandle>,
    aspect_ratio: f32,
    fit_mode: VideoFitMode,
) {
    ui.painter().rect_filled(container, 0.0, Color32::BLACK);
    let Some(tex) = video_tex else {
        return;
    };

    let ar = if aspect_ratio.is_finite() && aspect_ratio > 0.05 {
        aspect_ratio
    } else {
        16.0 / 9.0
    };

    let cw = container.width().max(1.0);
    let ch = container.height().max(1.0);
    let container_ar = cw / ch;

    match fit_mode {
        VideoFitMode::Fit => {
            let target = if (container_ar - ar).abs() < 0.015 {
                container
            } else {
                let (draw_w, draw_h) = if container_ar > ar {
                    (ch * ar, ch)
                } else {
                    (cw, cw / ar)
                };
                Rect::from_center_size(container.center(), vec2(draw_w, draw_h))
            };
            ui.painter().image(
                tex.id(),
                target,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        VideoFitMode::Fill => {
            let (uv_w, uv_h) = if container_ar > ar {
                (1.0, (ar / container_ar).clamp(0.1, 1.0))
            } else {
                ((container_ar / ar).clamp(0.1, 1.0), 1.0)
            };
            let u0 = (0.5 - uv_w * 0.5).clamp(0.0, 0.49);
            let v0 = (0.5 - uv_h * 0.5).clamp(0.0, 0.49);
            ui.painter().image(
                tex.id(),
                container,
                Rect::from_min_max(pos2(u0, v0), pos2(1.0 - u0, 1.0 - v0)),
                Color32::WHITE,
            );
        }
    }
}
