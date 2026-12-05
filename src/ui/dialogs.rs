use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::thread;

use egui::{
    vec2, Align, Color32, Context, CornerRadius, CursorIcon, FontId, Frame, Grid, Id, Key, Layout,
    Order, RichText, ScrollArea, Stroke, TextEdit, TextureHandle, Ui, Window,
};

use crate::player::{extract_video_metadata, VideoMetadataResult};
use crate::ui::icons::{icon_text_button, paint_icon_with_text, Icon, IconButtonStyle};
use crate::ui::theme::{
    border_strong, border_subtle, shadow_popup, COLOR_ACCENT, COLOR_ACCENT_HOVER, COLOR_BG_APP,
    COLOR_BG_CARD, COLOR_BG_ELEVATED, COLOR_BG_INPUT, COLOR_DANGER, COLOR_DANGER_HOVER,
    COLOR_TEXT_MUTED, COLOR_TEXT_PRIMARY, COLOR_TEXT_SECONDARY,
};

#[derive(Debug, Clone)]
pub enum DialogOutcome {
    ConfirmRename {
        old_path: PathBuf,
        new_name_raw: String,
        ext: String,
    },
    ConfirmDeleteRecycle(PathBuf),
    ConfirmDeletePermanent(PathBuf),
    OpenFileLocation(PathBuf),
}

pub struct RenameModal {
    pub old_path: PathBuf,
    pub ext: String,
    pub input_text: String,
    pub just_opened: bool,
}

pub struct DeleteConfirmModal {
    pub target_path: PathBuf,
    pub filename: String,
    pub permanent_fallback_reason: Option<String>,
}

pub struct MessageModal {
    pub title: String,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropertiesTab {
    General,
    Video,
    Audio,
    Subtitles,
}

pub struct PropertiesModal {
    pub file_path: PathBuf,
    pub filename: String,
    pub active_tab: PropertiesTab,
    pub metadata: Option<VideoMetadataResult>,
    pub rx: Receiver<VideoMetadataResult>,
    pub copied_feedback: bool,
}

impl PropertiesModal {
    pub fn spawn(file_path: PathBuf, vlc_dir: PathBuf, ctx: Context) -> Self {
        let filename = file_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Video")
            .to_string();
        let (tx, rx) = mpsc::channel();
        let target_bg = file_path.clone();

        let _ = thread::Builder::new()
            .name("fmp-props-worker".to_string())
            .spawn(move || {
                let res = extract_video_metadata(&target_bg, &vlc_dir);
                let _ = tx.send(res);
                ctx.request_repaint();
            });

        Self {
            file_path,
            filename,
            active_tab: PropertiesTab::General,
            metadata: None,
            rx,
            copied_feedback: false,
        }
    }
}

#[derive(Default)]
pub struct ModalManager {
    pub rename: Option<RenameModal>,
    pub delete_confirm: Option<DeleteConfirmModal>,
    pub message: Option<MessageModal>,
    pub properties: Option<PropertiesModal>,
}

impl ModalManager {
    pub fn any_open(&self) -> bool {
        self.rename.is_some()
            || self.delete_confirm.is_some()
            || self.message.is_some()
            || self.properties.is_some()
    }

    pub fn open_message(&mut self, title: impl Into<String>, message: impl Into<String>) {
        self.message = Some(MessageModal {
            title: title.into(),
            message: message.into(),
        });
    }

    pub fn open_rename(&mut self, file_path: &Path) {
        let stem = file_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        let ext = file_path
            .extension()
            .and_then(|s| s.to_str())
            .map(|e| format!(".{e}"))
            .unwrap_or_default();
        self.rename = Some(RenameModal {
            old_path: file_path.to_path_buf(),
            ext,
            input_text: stem,
            just_opened: true,
        });
    }

    pub fn open_delete_confirm(&mut self, file_path: &Path, permanent_reason: Option<String>) {
        let filename = file_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("video")
            .to_string();
        self.delete_confirm = Some(DeleteConfirmModal {
            target_path: file_path.to_path_buf(),
            filename,
            permanent_fallback_reason: permanent_reason,
        });
    }

    pub fn render_all(
        &mut self,
        ctx: &Context,
        props_thumb: Option<&TextureHandle>,
    ) -> Option<DialogOutcome> {
        let mut outcome = None;

        if self.any_open() {
            // Subtle dim backdrop behind modal dialogs
            egui::Area::new(Id::new("fmp_modal_backdrop"))
                .order(Order::Middle)
                .fixed_pos(ctx.screen_rect().min)
                .show(ctx, |ui| {
                    let (r, _) =
                        ui.allocate_exact_size(ctx.screen_rect().size(), egui::Sense::click());
                    ui.painter().rect_filled(
                        r,
                        0.0,
                        Color32::from_rgba_unmultiplied(0, 0, 0, 135),
                    );
                });
        }

        // 1. Rename Dialog (Custom borderless Fluent header + 100% Vietnamese labels)
        if let Some(mut modal) = self.rename.take() {
            let mut keep_open = true;
            Window::new("Đổi tên video")
                .id(Id::new("fmp_rename_modal"))
                .order(Order::Foreground)
                .collapsible(false)
                .resizable(false)
                .title_bar(false)
                .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
                .fixed_size(vec2(436.0, 176.0))
                .frame(dialog_frame())
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing.y = 10.0;
                    ui.horizontal(|ui| {
                        ui.add(Icon::PencilSquare.image(18.0, COLOR_ACCENT));
                        ui.label(
                            RichText::new("Đổi tên video")
                                .size(14.5)
                                .strong()
                                .color(COLOR_TEXT_PRIMARY),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::image(
                                        Icon::XMark.image(14.0, COLOR_TEXT_SECONDARY),
                                    )
                                    .frame(false),
                                )
                                .on_hover_text("Đóng (Esc)")
                                .clicked()
                            {
                                keep_open = false;
                            }
                        });
                    });
                    ui.label(
                        RichText::new(format!(
                            "Nhập tên mới cho video (giữ định dạng {}):",
                            modal.ext
                        ))
                        .size(12.5)
                        .color(COLOR_TEXT_SECONDARY),
                    );

                    let edit_id = Id::new("fmp_rename_input");
                    let resp = ui.add(
                        TextEdit::singleline(&mut modal.input_text)
                            .id(edit_id)
                            .desired_width(ui.available_width())
                            .margin(egui::Margin::symmetric(10, 7))
                            .background_color(COLOR_BG_INPUT)
                            .font(FontId::proportional(13.0)),
                    );
                    if modal.just_opened {
                        resp.request_focus();
                        modal.just_opened = false;
                    }

                    let enter_pressed = ui.input(|i| i.key_pressed(Key::Enter));
                    let esc_pressed = ui.input(|i| i.key_pressed(Key::Escape));

                    ui.add_space(4.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if icon_text_button(
                            ui,
                            Icon::Check,
                            "Đổi tên",
                            vec2(98.0, 32.0),
                            IconButtonStyle {
                                radius: 16,
                                ..IconButtonStyle::accent(COLOR_ACCENT, COLOR_ACCENT_HOVER)
                            },
                        )
                        .clicked()
                            || enter_pressed
                        {
                            outcome = Some(DialogOutcome::ConfirmRename {
                                old_path: modal.old_path.clone(),
                                new_name_raw: modal.input_text.trim().to_string(),
                                ext: modal.ext.clone(),
                            });
                            keep_open = false;
                        }

                        let btn_cancel = egui::Button::new(
                            RichText::new("Hủy").size(12.5).color(COLOR_TEXT_PRIMARY),
                        )
                        .corner_radius(CornerRadius::same(16))
                        .min_size(vec2(78.0, 32.0));
                        if ui.add(btn_cancel).clicked() || esc_pressed {
                            keep_open = false;
                        }
                    });
                });

            if keep_open {
                self.rename = Some(modal);
            }
        }

        // 2. Delete Confirmation Dialog (Recycle Bin primary + Permanent fallback)
        if let Some(modal) = self.delete_confirm.take() {
            let mut keep_open = true;
            let title = if modal.permanent_fallback_reason.is_some() {
                "Xác nhận xóa vĩnh viễn"
            } else {
                "Chuyển video vào Thùng rác"
            };

            Window::new(title)
                .id(Id::new("fmp_delete_confirm_modal"))
                .order(Order::Foreground)
                .collapsible(false)
                .resizable(false)
                .title_bar(false)
                .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
                .fixed_size(vec2(476.0, 226.0))
                .frame(dialog_frame())
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing.y = 9.0;
                    ui.horizontal(|ui| {
                        ui.add(Icon::Trash.image(18.0, COLOR_DANGER));
                        ui.label(
                            RichText::new(title)
                                .size(14.5)
                                .strong()
                                .color(COLOR_TEXT_PRIMARY),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::image(
                                        Icon::XMark.image(14.0, COLOR_TEXT_SECONDARY),
                                    )
                                    .frame(false),
                                )
                                .on_hover_text("Đóng (Esc)")
                                .clicked()
                            {
                                keep_open = false;
                            }
                        });
                    });

                    if let Some(ref reason) = modal.permanent_fallback_reason {
                        let warn_col = Color32::from_rgb(0xFF, 0xB8, 0x6C);
                        ui.horizontal(|ui| {
                            ui.add(Icon::ExclamationTriangle.image(16.0, warn_col));
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!(
                                        "Không thể đưa tệp vào Thùng rác ({reason})."
                                    ))
                                    .size(12.5)
                                    .strong()
                                    .color(warn_col),
                                )
                                .wrap(),
                            );
                        });
                        ui.label(
                            RichText::new(format!(
                                "Bạn có muốn XÓA VĨNH VIỄN tệp '{}' khỏi ổ đĩa không?",
                                modal.filename
                            ))
                            .size(13.0)
                            .color(COLOR_TEXT_PRIMARY),
                        );
                    } else {
                        ui.horizontal(|ui| {
                            ui.add(Icon::Document.image(15.5, COLOR_TEXT_PRIMARY));
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&modal.filename)
                                        .size(13.0)
                                        .strong()
                                        .color(COLOR_TEXT_PRIMARY),
                                )
                                .truncate(),
                            );
                        });
                        ui.label(
                            RichText::new(format!(
                                "Đường dẫn: {}\n\nLưu ý: Tệp sẽ được chuyển vào Thùng rác Windows (có thể khôi phục). Nếu chỉ muốn ẩn khỏi danh sách, hãy chọn 'Bỏ khỏi danh sách'.",
                                modal.target_path.display()
                            ))
                            .size(12.0)
                            .color(COLOR_TEXT_SECONDARY),
                        );
                    }

                    let esc_pressed = ui.input(|i| i.key_pressed(Key::Escape));
                    ui.add_space(6.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let btn_cancel = egui::Button::new(
                            RichText::new("Hủy").size(12.5).color(COLOR_TEXT_PRIMARY),
                        )
                        .corner_radius(CornerRadius::same(16))
                        .min_size(vec2(80.0, 32.0));
                        if ui.add(btn_cancel).clicked() || esc_pressed {
                            keep_open = false;
                        }

                        let del_label = if modal.permanent_fallback_reason.is_some() {
                            "Xóa vĩnh viễn"
                        } else {
                            "Chuyển vào Thùng rác"
                        };
                        let del_w = if modal.permanent_fallback_reason.is_some() {
                            126.0
                        } else {
                            164.0
                        };
                        if icon_text_button(
                            ui,
                            Icon::Trash,
                            del_label,
                            vec2(del_w, 32.0),
                            IconButtonStyle {
                                radius: 16,
                                ..IconButtonStyle::accent(COLOR_DANGER, COLOR_DANGER_HOVER)
                            },
                        )
                        .clicked()
                        {
                            outcome = Some(if modal.permanent_fallback_reason.is_some() {
                                DialogOutcome::ConfirmDeletePermanent(modal.target_path.clone())
                            } else {
                                DialogOutcome::ConfirmDeleteRecycle(modal.target_path.clone())
                            });
                            keep_open = false;
                        }
                    });
                });

            if keep_open {
                self.delete_confirm = Some(modal);
            }
        }

        // 3. Warning / Info Modal
        if let Some(modal) = self.message.take() {
            let mut keep_open = true;
            Window::new(&modal.title)
                .id(Id::new("fmp_message_modal"))
                .order(Order::Foreground)
                .collapsible(false)
                .resizable(false)
                .title_bar(false)
                .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
                .fixed_size(vec2(436.0, 168.0))
                .frame(dialog_frame())
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing.y = 10.0;
                    ui.horizontal(|ui| {
                        ui.add(Icon::InformationCircle.image(18.0, COLOR_ACCENT));
                        ui.label(
                            RichText::new(&modal.title)
                                .size(14.5)
                                .strong()
                                .color(COLOR_TEXT_PRIMARY),
                        );
                    });
                    ui.add(
                        egui::Label::new(
                            RichText::new(&modal.message)
                                .size(12.5)
                                .color(COLOR_TEXT_SECONDARY),
                        )
                        .wrap(),
                    );
                    let dismiss =
                        ui.input(|i| i.key_pressed(Key::Escape) || i.key_pressed(Key::Enter));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let btn = egui::Button::new(
                            RichText::new("Đóng")
                                .size(12.5)
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(COLOR_ACCENT)
                        .corner_radius(CornerRadius::same(16))
                        .min_size(vec2(84.0, 32.0));
                        if ui.add(btn).clicked() || dismiss {
                            keep_open = false;
                        }
                    });
                });

            if keep_open {
                self.message = Some(modal);
            }
        }

        // 4. Video Properties 4-Tab Dialog
        if let Some(mut props) = self.properties.take() {
            if let Ok(ready) = props.rx.try_recv() {
                props.metadata = Some(ready);
            }
            let mut keep_open = true;
            let short_title_name: String = if props.filename.chars().count() > 42 {
                let prefix: String = props.filename.chars().take(39).collect();
                format!("{prefix}...")
            } else {
                props.filename.clone()
            };
            let win_title = format!("Thuộc tính — {short_title_name}");
            let screen_rect = ctx.screen_rect();
            let (dialog_w, pane_h) = compute_properties_dialog_layout(screen_rect.size());
            let inner_content_w = (dialog_w - 30.0).max(320.0);

            Window::new(win_title)
                .id(Id::new("fmp_video_properties_modal_v2"))
                .order(Order::Foreground)
                .collapsible(false)
                .resizable(false)
                .constrain_to(screen_rect.shrink(12.0))
                .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
                .default_size(vec2(inner_content_w, pane_h + 248.0))
                .min_width(inner_content_w)
                .max_width(inner_content_w)
                .frame(properties_dialog_frame())
                .show(ctx, |ui| {
                    ui.set_min_width(inner_content_w);
                    ui.set_max_width(inner_content_w);
                    ui.spacing_mut().item_spacing.y = 8.0;

                    // Header Card (114x64 Thumbnail + Filename + 5 Priority Badges)
                    Frame::NONE
                        .fill(COLOR_BG_CARD)
                        .stroke(Stroke::new(1.0_f32, border_subtle()))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(egui::Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width((inner_content_w - 22.0).max(280.0));
                            ui.horizontal(|ui| {
                                let (t_rect, _) =
                                    ui.allocate_exact_size(vec2(114.0, 64.0), egui::Sense::hover());
                                ui.painter().rect_filled(
                                    t_rect,
                                    CornerRadius::same(6),
                                    Color32::from_rgb(0x1C, 0x1C, 0x1C),
                                );
                                if let Some(tex) = props_thumb {
                                    ui.painter().image(
                                        tex.id(),
                                        t_rect,
                                        egui::Rect::from_min_max(
                                            egui::pos2(0.0, 0.0),
                                            egui::pos2(1.0, 1.0),
                                        ),
                                        Color32::WHITE,
                                    );
                                } else {
                                    Icon::Film.paint(ui, t_rect.center(), 24.0, COLOR_TEXT_MUTED);
                                }

                                ui.add_space(6.0);
                                let info_w = ui.available_width().max(120.0);
                                ui.allocate_ui_with_layout(
                                    vec2(info_w, 64.0),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&props.filename)
                                                    .size(13.5)
                                                    .strong()
                                                    .color(COLOR_TEXT_PRIMARY),
                                            )
                                            .truncate(),
                                        )
                                        .on_hover_text(&props.filename);
                                        ui.add_space(4.0);
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                                            if let Some(ref md) = props.metadata {
                                                let q = if md.video.video_quality != "Unavailable" {
                                                    md.video.video_quality.as_str()
                                                } else {
                                                    "Video"
                                                };
                                                render_badge(ui, None, q, true);
                                                render_badge(
                                                    ui,
                                                    Some(Icon::ComputerDesktop),
                                                    &md.video.resolution,
                                                    false,
                                                );
                                                render_badge(
                                                    ui,
                                                    Some(Icon::Film),
                                                    &md.video.frame_rate,
                                                    false,
                                                );
                                                render_badge(
                                                    ui,
                                                    Some(Icon::Clock),
                                                    &md.video.duration,
                                                    false,
                                                );
                                                render_badge(
                                                    ui,
                                                    Some(Icon::CircleStack),
                                                    &md.general.file_size_short,
                                                    false,
                                                );
                                            } else {
                                                render_badge(ui, None, "Đang đọc...", true);
                                            }
                                        });
                                    },
                                );
                            });
                        });

                    // Tab Bar: Chung | Video | Âm thanh (N) | Phụ đề (N)
                    let audio_cnt = props
                        .metadata
                        .as_ref()
                        .map(|m| m.audio_streams.len())
                        .unwrap_or(0);
                    let sub_cnt = props
                        .metadata
                        .as_ref()
                        .map(|m| m.subtitle_streams.len())
                        .unwrap_or(0);

                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        tab_btn(
                            ui,
                            &mut props.active_tab,
                            PropertiesTab::General,
                            "Chung",
                        );
                        tab_btn(ui, &mut props.active_tab, PropertiesTab::Video, "Video");
                        tab_btn(
                            ui,
                            &mut props.active_tab,
                            PropertiesTab::Audio,
                            &format!("Âm thanh ({audio_cnt})"),
                        );
                        tab_btn(
                            ui,
                            &mut props.active_tab,
                            PropertiesTab::Subtitles,
                            &format!("Phụ đề ({sub_cnt})"),
                        );
                    });

                    // Tab Content Pane (strictly viewport-bounded height; never derived from available_height)
                    let pane_inner_w = (inner_content_w - 26.0).max(280.0);
                    Frame::NONE
                        .fill(COLOR_BG_CARD)
                        .stroke(Stroke::new(0.75_f32, border_subtle()))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(egui::Margin::same(12))
                        .show(ui, |ui| {
                            ui.set_min_size(vec2(pane_inner_w, pane_h));
                            ui.set_max_size(vec2(pane_inner_w, pane_h));
                            ScrollArea::vertical()
                                .max_height(pane_h)
                                .min_scrolled_height(pane_h)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.set_width((pane_inner_w - 10.0).max(240.0));
                                    match &props.metadata {
                                    None => {
                                        ui.horizontal(|ui| {
                                            ui.add(Icon::ArrowPath.image(15.0, COLOR_TEXT_SECONDARY));
                                            ui.label(
                                                RichText::new("Đang phân tích thông tin tệp video...")
                                                    .color(COLOR_TEXT_SECONDARY),
                                            );
                                        });
                                    }
                                    Some(md) => match props.active_tab {
                                        PropertiesTab::General => {
                                            Grid::new("fmp_props_gen_grid")
                                                .num_columns(2)
                                                .spacing([16.0, 10.0])
                                                .show(ui, |ui| {
                                                    kv_row(ui, "Tên tệp:", &md.general.file_name);
                                                    kv_row(ui, "Loại tệp:", &md.general.file_type);
                                                    kv_row(
                                                        ui,
                                                        "Thư mục chứa:",
                                                        &md.general.file_location,
                                                    );
                                                    kv_row(ui, "Dung lượng:", &md.general.file_size);
                                                    kv_row(
                                                        ui,
                                                        "Ngày tạo:",
                                                        &md.general.created_date,
                                                    );
                                                    kv_row(
                                                        ui,
                                                        "Ngày sửa đổi:",
                                                        &md.general.modified_date,
                                                    );
                                                    kv_row(
                                                        ui,
                                                        "Truy cập gần nhất:",
                                                        &md.general.accessed_date,
                                                    );
                                                });
                                        }
                                        PropertiesTab::Video => {
                                            Grid::new("fmp_props_vid_grid")
                                                .num_columns(2)
                                                .spacing([16.0, 10.0])
                                                .show(ui, |ui| {
                                                    kv_row(ui, "Độ phân giải:", &md.video.resolution);
                                                    kv_row(
                                                        ui,
                                                        "Chất lượng:",
                                                        &md.video.video_quality,
                                                    );
                                                    kv_row(
                                                        ui,
                                                        "Tốc độ khung hình:",
                                                        &md.video.frame_rate,
                                                    );
                                                    kv_row(ui, "Thời lượng:", &md.video.duration);
                                                    kv_row(
                                                        ui,
                                                        "Chuẩn nén Video:",
                                                        &md.video.video_codec,
                                                    );
                                                    kv_row(ui, "Bitrate:", &md.video.bitrate);
                                                    kv_row(
                                                        ui,
                                                        "Tỷ lệ khung hình:",
                                                        &md.video.aspect_ratio,
                                                    );
                                                    kv_row(
                                                        ui,
                                                        "Định dạng điểm ảnh:",
                                                        &md.video.pixel_format,
                                                    );
                                                });
                                        }
                                        PropertiesTab::Audio => {
                                            if md.audio_streams.is_empty() {
                                                empty_stream_state(
                                                    ui,
                                                    Icon::SpeakerXMark,
                                                    "Không tìm thấy kênh âm thanh",
                                                    "Tệp video này không chứa luồng âm thanh nào.",
                                                );
                                            } else {
                                                for stream in &md.audio_streams {
                                                    Frame::NONE
                                                        .fill(COLOR_BG_ELEVATED)
                                                        .stroke(Stroke::new(0.75_f32, border_subtle()))
                                                        .corner_radius(CornerRadius::same(8))
                                                        .inner_margin(egui::Margin::same(12))
                                                        .show(ui, |ui| {
                                                            ui.label(
                                                                RichText::new(format!(
                                                                    "Kênh âm thanh #{} — {}",
                                                                    stream.stream_index,
                                                                    stream.title
                                                                ))
                                                                .strong()
                                                                .color(COLOR_ACCENT),
                                                            );
                                                            ui.add_space(4.0);
                                                            Grid::new((
                                                                "fmp_audio_grid",
                                                                stream.stream_index,
                                                            ))
                                                            .num_columns(2)
                                                            .spacing([14.0, 6.0])
                                                            .show(ui, |ui| {
                                                                kv_row(
                                                                    ui,
                                                                    "Chuẩn nén:",
                                                                    &stream.codec,
                                                                );
                                                                kv_row(
                                                                    ui,
                                                                    "Bitrate:",
                                                                    &stream.bitrate,
                                                                );
                                                                kv_row(
                                                                    ui,
                                                                    "Tần số lấy mẫu:",
                                                                    &stream.sample_rate,
                                                                );
                                                                kv_row(
                                                                    ui,
                                                                    "Số kênh:",
                                                                    &stream.channels,
                                                                );
                                                                kv_row(
                                                                    ui,
                                                                    "Ngôn ngữ:",
                                                                    &stream.language,
                                                                );
                                                            });
                                                        });
                                                    ui.add_space(8.0);
                                                }
                                            }
                                        }
                                        PropertiesTab::Subtitles => {
                                            if md.subtitle_streams.is_empty() {
                                                empty_stream_state(
                                                    ui,
                                                    Icon::ChatBubble,
                                                    "Không có phụ đề",
                                                    "Không tìm thấy phụ đề nhúng hoặc tệp phụ đề rời (.srt, .ass, .vtt) đi kèm.",
                                                );
                                            } else {
                                                for sub in &md.subtitle_streams {
                                                    Frame::NONE
                                                        .fill(COLOR_BG_ELEVATED)
                                                        .stroke(Stroke::new(0.75_f32, border_subtle()))
                                                        .corner_radius(CornerRadius::same(8))
                                                        .inner_margin(egui::Margin::same(12))
                                                        .show(ui, |ui| {
                                                            ui.label(
                                                                RichText::new(format!(
                                                                    "Kênh phụ đề #{} — {}",
                                                                    sub.stream_index, sub.title
                                                                ))
                                                                .strong()
                                                                .color(COLOR_ACCENT),
                                                            );
                                                            ui.add_space(4.0);
                                                            Grid::new((
                                                                "fmp_sub_grid",
                                                                sub.stream_index,
                                                            ))
                                                            .num_columns(2)
                                                            .spacing([14.0, 6.0])
                                                            .show(ui, |ui| {
                                                                kv_row(
                                                                    ui,
                                                                    "Định dạng:",
                                                                    &sub.codec,
                                                                );
                                                                kv_row(
                                                                    ui,
                                                                    "Ngôn ngữ:",
                                                                    &sub.language,
                                                                );
                                                                kv_row(
                                                                    ui,
                                                                    "Nguồn:",
                                                                    &sub.source,
                                                                );
                                                            });
                                                        });
                                                    ui.add_space(8.0);
                                                }
                                            }
                                        }
                                    }
                                    }
                                });
                        });

                    // Footer Row
                    let esc_pressed = ui.input(|i| i.key_pressed(Key::Escape));
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let subtle_btn = IconButtonStyle {
                            font_px: 12.0,
                            icon_px: 14.0,
                            radius: 15,
                            ..IconButtonStyle::subtle(COLOR_TEXT_PRIMARY, border_subtle())
                        };
                        let (copy_icon, copy_lbl) = if props.copied_feedback {
                            (Icon::Check, "Đã sao chép!")
                        } else {
                            (Icon::ClipboardDocument, "Sao chép đường dẫn")
                        };

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let ok_btn = egui::Button::new(
                                RichText::new("Đóng")
                                    .size(12.5)
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(COLOR_ACCENT)
                            .corner_radius(CornerRadius::same(15))
                            .min_size(vec2(72.0, 30.0));
                            if ui.add(ok_btn).clicked() || esc_pressed {
                                keep_open = false;
                            }

                            if icon_text_button(
                                ui,
                                copy_icon,
                                copy_lbl,
                                vec2(142.0, 30.0),
                                subtle_btn,
                            )
                            .clicked()
                            {
                                ui.ctx().copy_text(props.file_path.to_string_lossy().into_owned());
                                props.copied_feedback = true;
                            }

                            let can_open = props
                                .metadata
                                .as_ref()
                                .map(|m| m.exists)
                                .unwrap_or(props.file_path.is_file());
                            if ui
                                .add_enabled_ui(can_open, |ui| {
                                    icon_text_button(
                                        ui,
                                        Icon::FolderOpen,
                                        "Mở vị trí tệp",
                                        vec2(114.0, 30.0),
                                        subtle_btn,
                                    )
                                })
                                .inner
                                .clicked()
                            {
                                outcome = Some(DialogOutcome::OpenFileLocation(
                                    props.file_path.clone(),
                                ));
                            }

                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                match &props.metadata {
                                    None => {
                                        ui.add(Icon::ArrowPath.image(13.0, COLOR_TEXT_MUTED));
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new("Đang đọc...")
                                                    .size(11.5)
                                                    .color(COLOR_TEXT_MUTED),
                                            )
                                            .truncate(),
                                        );
                                    }
                                    Some(md) if md.exists => {
                                        ui.add(Icon::CheckCircle.image(13.0, COLOR_TEXT_MUTED));
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(format!("Giải mã bởi {}", md.engine))
                                                    .size(11.5)
                                                    .color(COLOR_TEXT_MUTED),
                                            )
                                            .truncate(),
                                        );
                                    }
                                    Some(md) => {
                                        ui.add(
                                            Icon::ExclamationTriangle.image(13.0, COLOR_DANGER),
                                        );
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(
                                                    md.error
                                                        .as_deref()
                                                        .unwrap_or("Không thể đọc tệp"),
                                                )
                                                .size(11.5)
                                                .color(COLOR_DANGER),
                                            )
                                            .truncate(),
                                        );
                                    }
                                }
                            });
                        });
                    });
                });

            if keep_open {
                self.properties = Some(props);
            }
        }

        outcome
    }
}

fn dialog_frame() -> Frame {
    Frame::NONE
        .fill(COLOR_BG_APP)
        .stroke(Stroke::new(0.75_f32, border_strong()))
        .corner_radius(CornerRadius::same(16))
        .inner_margin(egui::Margin::same(18))
        .shadow(shadow_popup())
}

fn properties_dialog_frame() -> Frame {
    Frame::NONE
        .fill(COLOR_BG_APP)
        .stroke(Stroke::new(0.75_f32, border_strong()))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(egui::Margin::symmetric(14, 10))
        .shadow(shadow_popup())
}

/// Computes `(dialog_width, scroll_pane_inner_height)` strictly from the viewport size so the
/// Video Properties modal keeps its comfortable ~580pt horizontal width while never overflowing
/// vertically or drifting taller across frames on compact or High-DPI displays.
pub fn compute_properties_dialog_layout(screen_size: egui::Vec2) -> (f32, f32) {
    let dialog_w = (screen_size.x - 32.0).clamp(420.0, 580.0);
    // Fixed vertical chrome outside the scrollable tab pane (title bar + frame margins + header card
    // + tab bar + content frame padding + footer row + spacings) totals ~280pt.
    let chrome_h = 284.0_f32;
    let max_outer_h = (screen_size.y - 44.0)
        .min(screen_size.y * 0.88)
        .min(504.0);
    let pane_h = (max_outer_h - chrome_h).clamp(96.0, 218.0);
    (dialog_w, pane_h)
}

fn render_badge(ui: &mut Ui, icon: Option<Icon>, text: &str, accent: bool) {
    let (bg, fg) = if accent {
        (COLOR_ACCENT, Color32::WHITE)
    } else {
        (COLOR_BG_ELEVATED, COLOR_TEXT_SECONDARY)
    };
    let font = FontId::proportional(11.0);
    let text_w = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), fg)
        .size()
        .x;
    let icon_px = 12.0_f32;
    let extra_w = if icon.is_some() { icon_px + 4.5 } else { 0.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(text_w + extra_w + 14.0, 20.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(4), bg);
    if !accent {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(4),
            Stroke::new(1.0_f32, border_subtle()),
            egui::StrokeKind::Inside,
        );
    }
    match icon {
        Some(ic) => paint_icon_with_text(ui, rect, ic, icon_px, text, font, fg),
        None => {
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                text,
                font,
                fg,
            );
        }
    }
}

fn tab_btn(ui: &mut Ui, current: &mut PropertiesTab, target: PropertiesTab, label: &str) {
    let active = *current == target;
    let bg = if active {
        COLOR_BG_CARD
    } else {
        Color32::from_rgb(0x14, 0x14, 0x14)
    };
    let stroke = if active {
        Stroke::new(1.5_f32, COLOR_ACCENT)
    } else {
        Stroke::new(1.0_f32, border_subtle())
    };
    let btn = egui::Button::new(
        RichText::new(label).size(12.5).color(if active {
            Color32::WHITE
        } else {
            COLOR_TEXT_SECONDARY
        }),
    )
    .fill(bg)
    .stroke(stroke)
    .corner_radius(CornerRadius::same(6))
    .min_size(vec2(96.0, 30.0));
    let r = ui.add(btn);
    if r.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if r.clicked() {
        *current = target;
    }
}

fn kv_row(ui: &mut Ui, key: &str, val: &str) {
    ui.label(
        RichText::new(key)
            .size(12.5)
            .color(COLOR_TEXT_SECONDARY),
    );
    ui.add(
        egui::Label::new(
            RichText::new(val)
                .size(12.5)
                .strong()
                .color(COLOR_TEXT_PRIMARY),
        )
        .selectable(true)
        .wrap(),
    );
    ui.end_row();
}

fn empty_stream_state(ui: &mut Ui, icon: Icon, title: &str, subtitle: &str) {
    ui.add_space(28.0);
    ui.vertical_centered(|ui| {
        ui.add(icon.image(30.0, COLOR_TEXT_MUTED));
        ui.add_space(6.0);
        ui.label(
            RichText::new(title)
                .size(13.0)
                .strong()
                .color(COLOR_TEXT_PRIMARY),
        );
        ui.add_space(2.0);
        ui.label(
            RichText::new(subtitle)
                .size(12.0)
                .color(COLOR_TEXT_MUTED),
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::{
        AudioStreamInfo, GeneralMetadata, SubtitleStreamInfo, VideoMetadataResult, VideoStreamInfo,
    };

    fn sample_metadata() -> VideoMetadataResult {
        VideoMetadataResult {
            exists: true,
            error: None,
            engine: "libVLC".into(),
            general: GeneralMetadata {
                file_name: "Sample_Episode_01_1080p_HEVC_Very_Long_Filename_Test_1234567890.mkv".into(),
                file_type: "Matroska Video (.mkv)".into(),
                file_location: r"D:\Videos\Season 1".into(),
                full_path: r"D:\Videos\Season 1\Sample_Episode_01.mkv".into(),
                file_size: "1.42 GB (1,524,883,456 bytes)".into(),
                file_size_short: "1.42 GB".into(),
                created_date: "2026-01-01 12:00:00".into(),
                modified_date: "2026-01-02 12:00:00".into(),
                accessed_date: "2026-01-03 12:00:00".into(),
            },
            video: VideoStreamInfo {
                resolution: "1920 × 1080".into(),
                width: 1920,
                height: 1080,
                video_quality: "1080p (Full HD)".into(),
                frame_rate: "23.976 FPS".into(),
                video_codec: "H.265 / HEVC".into(),
                bitrate: "4,500 kbps".into(),
                duration: "00:45:12".into(),
                aspect_ratio: "16:9".into(),
                pixel_format: "yuv420p10le".into(),
            },
            audio_streams: (1..=6)
                .map(|i| AudioStreamInfo {
                    stream_index: i,
                    codec: "AAC (Advanced Audio Coding)".into(),
                    bitrate: "192 kbps".into(),
                    sample_rate: "48,000 Hz (48.0 kHz)".into(),
                    channels: "2 channels (Stereo)".into(),
                    language: "Vietnamese (Tiếng Việt)".into(),
                    title: format!("Audio Track #{i}"),
                })
                .collect(),
            subtitle_streams: (1..=8)
                .map(|i| SubtitleStreamInfo {
                    stream_index: i,
                    codec: "SubRip (SRT)".into(),
                    language: "Vietnamese (Tiếng Việt)".into(),
                    title: format!("Subtitle #{i}"),
                    source: "Embedded".into(),
                })
                .collect(),
        }
    }

    #[test]
    fn properties_dialog_stays_within_viewport_and_never_grows_across_frames() {
        for screen_sz in [
            vec2(1180.0, 780.0), // Default window @ 100% DPI
            vec2(1280.0, 650.0), // 1920x1080 @ 150% DPI laptop
            vec2(850.0, 550.0),  // Minimum allowed window size
        ] {
            let ctx = Context::default();
            egui_extras::install_image_loaders(&ctx);
            let (_tx, rx) = mpsc::channel();
            let mut modals = ModalManager {
                properties: Some(PropertiesModal {
                    file_path: PathBuf::from(r"D:\Videos\Sample_Episode_01.mkv"),
                    filename: "Sample_Episode_01_1080p_HEVC_Very_Long_Filename_Test_1234567890.mkv"
                        .into(),
                    active_tab: PropertiesTab::Audio,
                    metadata: Some(sample_metadata()),
                    rx,
                    copied_feedback: false,
                }),
                ..Default::default()
            };

            let mut stabilized_h = None;
            for frame_idx in 0..15 {
                let raw = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, screen_sz)),
                    ..Default::default()
                };
                let _ = ctx.run(raw, |ctx| {
                    modals.render_all(ctx, None);
                });

                let area_rect = ctx
                    .memory(|m| m.area_rect(Id::new("fmp_video_properties_modal_v2")))
                    .expect("properties modal area rect");

                assert!(
                    area_rect.top() >= 10.0,
                    "top overflow on {screen_sz:?} frame {frame_idx}: {area_rect:?}"
                );
                assert!(
                    area_rect.bottom() <= screen_sz.y - 10.0,
                    "bottom overflow on {screen_sz:?} frame {frame_idx}: {area_rect:?}"
                );
                assert!(
                    (area_rect.width() - 580.0).abs() <= 4.0,
                    "unexpected width on {screen_sz:?}: {}",
                    area_rect.width()
                );

                if frame_idx == 2 {
                    stabilized_h = Some(area_rect.height());
                } else if let Some(h0) = stabilized_h {
                    assert!(
                        (area_rect.height() - h0).abs() < 0.5,
                        "vertical drift detected on {screen_sz:?}: frame 2={h0}, frame {frame_idx}={}",
                        area_rect.height()
                    );
                }
            }
        }
    }
}
