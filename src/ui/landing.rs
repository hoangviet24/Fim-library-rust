use std::path::PathBuf;

use egui::{
    pos2, vec2, Align, Color32, CornerRadius, CursorIcon, FontId, Frame, Layout, RichText, Stroke,
    StrokeKind, TextureHandle, Ui,
};

use crate::history::WatchProgress;
use crate::ui::icons::{icon_text_button, paint_icon_with_text, Icon, IconButtonStyle};
use crate::ui::theme::{
    border_subtle, COLOR_ACCENT, COLOR_ACCENT_HOVER, COLOR_BG_APP, COLOR_BG_CARD,
    COLOR_TEXT_PRIMARY,
};

#[derive(Debug, Clone)]
pub enum LandingAction {
    OpenFolder,
    OpenFile,
    ResumeVideo(PathBuf),
}

pub fn render_landing_page(
    ui: &mut Ui,
    logo_texture: Option<&TextureHandle>,
    recent_items: &[(PathBuf, WatchProgress)],
    is_hovering_drop: bool,
    storage_warning: Option<&str>,
) -> Option<LandingAction> {
    let mut action = None;

    let avail = ui.available_size();
    let card_w = 540.0f32.min((avail.x - 40.0).max(320.0));
    let card_h = 280.0f32;

    Frame::NONE.fill(COLOR_BG_APP).show(ui, |ui| {
        ui.set_min_size(avail);
        ui.vertical_centered(|ui| {
            let recent_block_h = if recent_items.is_empty() {
                0.0
            } else {
                36.0 + (recent_items.len() as f32) * 48.0
            };
            let warn_h = if storage_warning.is_some() { 54.0 } else { 0.0 };
            let total_h = card_h + recent_block_h + warn_h + 28.0;
            let top_pad = ((avail.y - total_h) * 0.5).max(24.0);
            ui.add_space(top_pad);

            if let Some(warn) = storage_warning {
                Frame::NONE
                    .fill(Color32::from_rgb(0x36, 0x22, 0x12))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0xD8, 0x82, 0x2B)))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(egui::Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_max_width(card_w);
                        ui.horizontal(|ui| {
                            let warn_col = Color32::from_rgb(0xFF, 0xD8, 0xA8);
                            ui.add(Icon::ExclamationTriangle.image(16.0, warn_col));
                            ui.add(
                                egui::Label::new(RichText::new(warn).size(12.0).color(warn_col))
                                    .wrap(),
                            );
                        });
                    });
                ui.add_space(12.0);
            }

            // Hero Drop-Zone Card
            let (card_rect, _) =
                ui.allocate_exact_size(vec2(card_w, card_h), egui::Sense::hover());
            let card_bg = if is_hovering_drop {
                Color32::from_rgb(0x1C, 0x24, 0x30)
            } else {
                COLOR_BG_CARD
            };
            let border_col = if is_hovering_drop {
                COLOR_ACCENT
            } else {
                Color32::from_rgba_unmultiplied(255, 255, 255, 52)
            };

            let painter = ui.painter();
            painter.rect_filled(card_rect, CornerRadius::same(16), card_bg);
            draw_dashed_rounded_border(painter, card_rect, 16.0, Stroke::new(2.0_f32, border_col));

            let mut card_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(card_rect.shrink2(vec2(24.0, 22.0)))
                    .layout(Layout::top_down(Align::Center)),
            );

            card_ui.add_space(14.0);
            if let Some(tex) = logo_texture {
                card_ui.add(
                    egui::Image::new(tex)
                        .fit_to_exact_size(vec2(58.0, 58.0))
                        .corner_radius(CornerRadius::same(10)),
                );
            } else {
                card_ui.add(Icon::Film.image(52.0, COLOR_ACCENT));
            }

            card_ui.add_space(8.0);
            card_ui.label(
                RichText::new("Fluent Media Player")
                    .font(FontId::proportional(24.0))
                    .strong()
                    .color(COLOR_TEXT_PRIMARY),
            );
            card_ui.add_space(4.0);
            card_ui.label(
                RichText::new("Kéo thả thư mục hoặc tệp video vào đây để bắt đầu xem")
                    .font(FontId::proportional(13.0))
                    .color(Color32::from_rgb(0x99, 0x99, 0x99)),
            );
            card_ui.add_space(18.0);

            card_ui.horizontal(|ui| {
                let row_w = 370.0f32.min(ui.available_width());
                let left_pad = ((ui.available_width() - row_w) * 0.5).max(0.0);
                ui.add_space(left_pad);

                let r_folder = icon_text_button(
                    ui,
                    Icon::FolderOpen,
                    "Chọn Thư Mục Phim",
                    vec2(182.0, 40.0),
                    IconButtonStyle::accent(COLOR_ACCENT, COLOR_ACCENT_HOVER),
                );
                if r_folder.clicked() {
                    action = Some(LandingAction::OpenFolder);
                }

                ui.add_space(8.0);

                let r_file = icon_text_button(
                    ui,
                    Icon::Film,
                    "Chọn Tệp Video",
                    vec2(168.0, 40.0),
                    IconButtonStyle {
                        font_px: 13.0,
                        icon_px: 17.0,
                        fill: Color32::from_rgba_unmultiplied(255, 255, 255, 16),
                        ..IconButtonStyle::subtle(COLOR_TEXT_PRIMARY, border_subtle())
                    },
                );
                if r_file.clicked() {
                    action = Some(LandingAction::OpenFile);
                }
            });

            // Recent Watch History Section (up to 3 existing videos)
            if !recent_items.is_empty() {
                ui.add_space(24.0);
                ui.allocate_ui_with_layout(
                    vec2(card_w, recent_block_h),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.horizontal(|ui| {
                            ui.add(Icon::Clock.image(15.0, COLOR_ACCENT));
                            ui.label(
                                RichText::new("TIẾP TỤC XEM GẦN ĐÂY")
                                    .size(12.0)
                                    .strong()
                                    .color(COLOR_ACCENT),
                            );
                        });
                        ui.add_space(6.0);

                        for (file_path, prog) in recent_items.iter().take(3) {
                            let filename = file_path
                                .file_name()
                                .and_then(|s| s.to_str())
                                .unwrap_or("Video");
                            let pct = prog.pct.round() as i32;

                            let (row_rect, row_resp) = ui.allocate_exact_size(
                                vec2(card_w, 42.0),
                                egui::Sense::click(),
                            );
                            let hovered = row_resp.hovered();
                            if hovered {
                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                            }

                            let bg = if hovered {
                                Color32::from_rgb(0x24, 0x24, 0x24)
                            } else {
                                Color32::from_rgb(0x1A, 0x1A, 0x1A)
                            };
                            let st = if hovered {
                                Stroke::new(1.0_f32, COLOR_ACCENT)
                            } else {
                                Stroke::new(1.0_f32, border_subtle())
                            };
                            ui.painter().rect_filled(row_rect, CornerRadius::same(8), bg);
                            ui.painter().rect_stroke(
                                row_rect,
                                CornerRadius::same(8),
                                st,
                                StrokeKind::Inside,
                            );

                            let inner = row_rect.shrink2(vec2(12.0, 6.0));
                            let btn_w = 88.0;
                            let btn_rect = egui::Rect::from_min_max(
                                pos2(inner.right() - btn_w, inner.center().y - 13.0),
                                pos2(inner.right(), inner.center().y + 13.0),
                            );
                            let btn_col = if hovered {
                                COLOR_ACCENT_HOVER
                            } else {
                                COLOR_ACCENT
                            };
                            ui.painter()
                                .rect_filled(btn_rect, CornerRadius::same(5), btn_col);
                            paint_icon_with_text(
                                ui,
                                btn_rect,
                                Icon::Play,
                                12.0,
                                "Tiếp tục",
                                FontId::proportional(11.5),
                                Color32::WHITE,
                            );

                            let text_max_w = (btn_rect.left() - inner.left() - 10.0).max(40.0);
                            let label_text = format!("{filename} ({pct}%)");
                            Icon::Film.paint(
                                ui,
                                pos2(inner.left() + 8.0, inner.center().y),
                                16.0,
                                Color32::from_rgb(0xA0, 0xA0, 0xA0),
                            );
                            let clipped = ui
                                .painter()
                                .with_clip_rect(egui::Rect::from_min_max(
                                    inner.min,
                                    pos2(inner.left() + text_max_w, inner.bottom()),
                                ));
                            clipped.text(
                                pos2(inner.left() + 24.0, inner.center().y),
                                egui::Align2::LEFT_CENTER,
                                label_text,
                                FontId::proportional(13.0),
                                Color32::from_rgb(0xE0, 0xE0, 0xE0),
                            );

                            if row_resp.clicked() {
                                action = Some(LandingAction::ResumeVideo(file_path.clone()));
                            }
                            row_resp.on_hover_text(file_path.to_string_lossy().as_ref());
                            ui.add_space(5.0);
                        }
                    },
                );
            }
        });
    });

    action
}

fn draw_dashed_rounded_border(
    painter: &egui::Painter,
    rect: egui::Rect,
    radius: f32,
    stroke: Stroke,
) {
    // Draw subtle outer rounded stroke + clean dashed visual accents along straight edges
    painter.rect_stroke(
        rect,
        CornerRadius::same(radius as u8),
        Stroke::new(1.0_f32, stroke.color.gamma_multiply(0.45)),
        StrokeKind::Inside,
    );
    let dash = 9.0f32;
    let gap = 6.0f32;
    let step = dash + gap;

    let mut x = rect.left() + radius;
    while x + dash <= rect.right() - radius {
        painter.line_segment([pos2(x, rect.top() + 1.0), pos2(x + dash, rect.top() + 1.0)], stroke);
        painter.line_segment(
            [pos2(x, rect.bottom() - 1.0), pos2(x + dash, rect.bottom() - 1.0)],
            stroke,
        );
        x += step;
    }

    let mut y = rect.top() + radius;
    while y + dash <= rect.bottom() - radius {
        painter.line_segment([pos2(rect.left() + 1.0, y), pos2(rect.left() + 1.0, y + dash)], stroke);
        painter.line_segment(
            [pos2(rect.right() - 1.0, y), pos2(rect.right() - 1.0, y + dash)],
            stroke,
        );
        y += step;
    }
}
