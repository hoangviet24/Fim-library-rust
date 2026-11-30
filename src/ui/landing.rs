use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Frame, Id, Layout,
    Order, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, TextureHandle, Ui,
    Window,
};

use crate::history::{HistoryService, WatchProgress};
use crate::ui::icons::{
    icon_square_button, icon_text_button, paint_icon_with_text, Icon, IconButtonStyle,
};
use crate::ui::theme::{
    border_focus, border_strong, border_subtle, shadow_popup, ANIM_FAST, ANIM_NORMAL,
    ANIM_SLIDE_FADE, COLOR_ACCENT, COLOR_ACCENT_HOVER, COLOR_BG_APP, COLOR_BG_CARD,
    COLOR_BG_ELEVATED, COLOR_BG_INPUT, COLOR_DANGER, COLOR_SUCCESS, COLOR_TEXT_MUTED,
    COLOR_TEXT_PRIMARY, COLOR_TEXT_SECONDARY, FONT_BADGE, FONT_BODY, FONT_CARD_TITLE,
    FONT_HERO_TITLE, FONT_META, FONT_SECTION, RADIUS_LG, RADIUS_MD, RADIUS_SM, RADIUS_XL,
    SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XL,
};
use crate::updater::{ReleaseInfo, UpdateManager, UpdateState, CURRENT_VERSION, RELEASES_PAGE_URL};
use crate::utils::{format_file_size_short, format_time_ms};

#[derive(Debug, Clone)]
pub struct LibraryVideoItem {
    pub path: PathBuf,
    pub norm_key: String,
    pub display_name: String,
    pub group_name: String,
    pub root_folder: PathBuf,
    pub file_size: u64,
    pub format_label: String,
    pub created_ts: f64,
    pub modified_ts: f64,
    pub duration_ms: Option<i64>,
    pub resolution: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LibraryFilter {
    #[default]
    All,
    InProgress,
    Unwatched,
    Watched,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LibrarySort {
    #[default]
    NameAsc,
    FileSizeDesc,
    DurationDesc,
    DateAddedDesc,
    LastModifiedDesc,
    RecentlyWatched,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LibraryViewMode {
    #[default]
    Grid,
    List,
}

pub struct LibraryViewState {
    pub search_query: String,
    pub filter: LibraryFilter,
    pub sort: LibrarySort,
    pub view_mode: LibraryViewMode,
    pub selected_group: Option<String>,
    // Hero slideshow animation state
    pub slide_index: usize,
    pub prev_slide_index: Option<usize>,
    pub slide_changed_at: Instant,
    pub slide_started_at: Instant,
}

impl Default for LibraryViewState {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            search_query: String::new(),
            filter: LibraryFilter::All,
            sort: LibrarySort::NameAsc,
            view_mode: LibraryViewMode::Grid,
            selected_group: None,
            slide_index: 0,
            prev_slide_index: None,
            slide_changed_at: now - Duration::from_secs(2),
            slide_started_at: now,
        }
    }
}

impl LibraryViewState {
    fn advance_slide(&mut self, next_idx: usize) {
        if next_idx == self.slide_index {
            return;
        }
        self.prev_slide_index = Some(self.slide_index);
        self.slide_index = next_idx;
        let now = Instant::now();
        self.slide_changed_at = now;
        self.slide_started_at = now;
    }
}

#[derive(Debug, Clone)]
pub enum LandingAction {
    OpenFolder,
    OpenFile,
    RefreshLibrary,
    RemoveLibraryFolder(PathBuf),
    PlayVideo(PathBuf),
    RenameVideo(PathBuf),
    RemoveFromLibrary(PathBuf),
    DeleteVideo(PathBuf),
    OpenFileLocation(PathBuf),
    ShowProperties(PathBuf),
    CheckForUpdates,
    OpenUpdateModal,
    DownloadUpdate(ReleaseInfo),
    ApplyUpdate(PathBuf),
    OpenReleasesUrl(String),
}

#[allow(clippy::too_many_arguments)]
pub fn render_library_home(
    ui: &mut Ui,
    state: &mut LibraryViewState,
    logo_texture: Option<&TextureHandle>,
    saved_folders: &[PathBuf],
    library_items: &[LibraryVideoItem],
    history: &HistoryService,
    thumb_textures: &HashMap<String, TextureHandle>,
    recent_items: &[(PathBuf, WatchProgress)],
    updater: &UpdateManager,
    is_hovering_drop: bool,
    storage_warning: Option<&str>,
) -> Option<LandingAction> {
    if library_items.is_empty() && saved_folders.is_empty() {
        return render_empty_welcome(
            ui,
            logo_texture,
            recent_items,
            updater,
            is_hovering_drop,
            storage_warning,
        );
    }

    let mut action = None;
    let ctx = ui.ctx().clone();

    Frame::NONE
        .fill(COLOR_BG_APP)
        .inner_margin(egui::Margin::symmetric(SPACE_XL as i8, 14))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(SPACE_MD, SPACE_MD);

            // ---------------- 1. TOP TOOLBAR (Primary vs Secondary Hierarchy) ----------------
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                if let Some(tex) = logo_texture {
                    ui.add(
                        egui::Image::new(tex)
                            .fit_to_exact_size(vec2(26.0, 26.0))
                            .corner_radius(CornerRadius::same(RADIUS_SM)),
                    );
                } else {
                    ui.add(Icon::Film.image(22.0, COLOR_ACCENT));
                }
                ui.label(
                    RichText::new("Film Library")
                        .size(17.5)
                        .strong()
                        .color(COLOR_TEXT_PRIMARY),
                );
                ui.label(
                    RichText::new(format!("{} phim", library_items.len()))
                        .size(12.0)
                        .color(COLOR_TEXT_MUTED),
                );

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = SPACE_SM;

                    // Secondary utility group: Update + Refresh
                    if let Some(rel) = updater.has_available_update() {
                        if icon_text_button(
                            ui,
                            Icon::Sparkles,
                            &format!("Cập nhật {}", rel.version_label),
                            vec2(124.0, 32.0),
                            IconButtonStyle {
                                font_px: 12.0,
                                icon_px: 15.0,
                                radius: RADIUS_MD,
                                ..IconButtonStyle::accent(
                                    COLOR_SUCCESS,
                                    Color32::from_rgb(0x16, 0x94, 0x4E),
                                )
                            },
                        )
                        .on_hover_text("Có phiên bản mới trên GitHub — bấm để cập nhật")
                        .clicked()
                        {
                            action = Some(LandingAction::OpenUpdateModal);
                        }
                    } else {
                        let tip = match &updater.state {
                            UpdateState::Checking => "Đang kiểm tra cập nhật...".to_string(),
                            UpdateState::UpToDate { checked_version } => {
                                format!("Đã là bản mới nhất (v{checked_version}) — bấm để kiểm tra lại")
                            }
                            _ => format!("Kiểm tra cập nhật (v{CURRENT_VERSION})"),
                        };
                        if icon_square_button(
                            ui,
                            Icon::ArrowDownTray,
                            32.0,
                            16.0,
                            COLOR_TEXT_SECONDARY,
                            border_subtle(),
                        )
                        .on_hover_text(tip)
                        .clicked()
                        {
                            action = Some(LandingAction::OpenUpdateModal);
                        }
                    }

                    if icon_square_button(
                        ui,
                        Icon::ArrowPath,
                        32.0,
                        16.0,
                        COLOR_TEXT_SECONDARY,
                        border_subtle(),
                    )
                    .on_hover_text("Quét lại thư viện phim")
                    .clicked()
                    {
                        action = Some(LandingAction::RefreshLibrary);
                    }

                    // Subtle vertical divider separating utility actions from primary actions
                    let (div_r, _) = ui.allocate_exact_size(vec2(6.0, 18.0), Sense::hover());
                    ui.painter().line_segment(
                        [
                            pos2(div_r.center().x, div_r.top()),
                            pos2(div_r.center().x, div_r.bottom()),
                        ],
                        Stroke::new(1.0_f32, border_subtle()),
                    );

                    // Primary group: Open File, Add Folder, Search
                    let subtle = IconButtonStyle {
                        font_px: FONT_BODY,
                        icon_px: 15.0,
                        radius: RADIUS_MD,
                        ..IconButtonStyle::subtle(COLOR_TEXT_PRIMARY, border_subtle())
                    };
                    if icon_text_button(ui, Icon::Film, "Mở tệp", vec2(92.0, 32.0), subtle)
                        .on_hover_text("Mở và phát ngay một tệp video lẻ (Phím O)")
                        .clicked()
                    {
                        action = Some(LandingAction::OpenFile);
                    }

                    if icon_text_button(
                        ui,
                        Icon::Plus,
                        "Thêm thư mục",
                        vec2(128.0, 32.0),
                        IconButtonStyle {
                            font_px: FONT_BODY,
                            icon_px: 15.0,
                            radius: RADIUS_MD,
                            ..IconButtonStyle::accent(COLOR_ACCENT, COLOR_ACCENT_HOVER)
                        },
                    )
                    .on_hover_text("Thêm thư mục phim vào thư viện (Ctrl+O)")
                    .clicked()
                    {
                        action = Some(LandingAction::OpenFolder);
                    }

                    // Search box with crisp focus ring
                    let search_w = (ui.available_width() - 10.0).clamp(150.0, 270.0);
                    let search_id = Id::new("fmp_lib_search_input");
                    let search_focused = ctx.memory(|m| m.has_focus(search_id));
                    Frame::NONE
                        .fill(COLOR_BG_INPUT)
                        .stroke(Stroke::new(
                            1.0_f32,
                            if search_focused {
                                border_focus()
                            } else {
                                border_subtle()
                            },
                        ))
                        .corner_radius(CornerRadius::same(RADIUS_MD))
                        .inner_margin(egui::Margin::symmetric(10, 5))
                        .show(ui, |ui| {
                            ui.set_width(search_w);
                            ui.horizontal(|ui| {
                                ui.add(Icon::MagnifyingGlass.image(
                                    15.0,
                                    if search_focused {
                                        COLOR_ACCENT_HOVER
                                    } else {
                                        COLOR_TEXT_MUTED
                                    },
                                ));
                                let has_q = !state.search_query.is_empty();
                                let edit_w = (search_w - if has_q { 44.0 } else { 24.0 }).max(60.0);
                                ui.add(
                                    TextEdit::singleline(&mut state.search_query)
                                        .id(search_id)
                                        .hint_text("Tìm phim theo tên hoặc thư mục...")
                                        .frame(false)
                                        .desired_width(edit_w)
                                        .font(FontId::proportional(FONT_BODY)),
                                );
                                if has_q
                                    && ui
                                        .add(
                                            egui::Button::image(
                                                Icon::XMark.image(13.0, COLOR_TEXT_SECONDARY),
                                            )
                                            .frame(false),
                                        )
                                        .on_hover_text("Xóa từ khóa tìm kiếm")
                                        .clicked()
                                {
                                    state.search_query.clear();
                                }
                            });
                        });
                });
            });

            if let Some(warn) = storage_warning {
                Frame::NONE
                    .fill(Color32::from_rgb(0x36, 0x22, 0x12))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0xD8, 0x82, 0x2B)))
                    .corner_radius(CornerRadius::same(RADIUS_MD))
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let warn_col = Color32::from_rgb(0xFF, 0xD8, 0xA8);
                            ui.add(Icon::ExclamationTriangle.image(15.0, warn_col));
                            ui.add(
                                egui::Label::new(RichText::new(warn).size(12.0).color(warn_col))
                                    .wrap(),
                            );
                        });
                    });
            }

            if is_hovering_drop {
                Frame::NONE
                    .fill(Color32::from_rgba_unmultiplied(0, 120, 212, 32))
                    .stroke(Stroke::new(1.5_f32, COLOR_ACCENT))
                    .corner_radius(CornerRadius::same(RADIUS_LG))
                    .inner_margin(egui::Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.add(Icon::FolderOpen.image(18.0, COLOR_ACCENT));
                            ui.label(
                                RichText::new(
                                    "Thả thư mục để thêm vào Thư viện, hoặc thả tệp video để phát ngay",
                                )
                                .size(13.0)
                                .strong()
                                .color(Color32::WHITE),
                            );
                        });
                    });
            }

            // ---------------- MAIN SCROLLABLE LIBRARY BODY ----------------
            ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = SPACE_LG;

                    // 2. REFINED COMPACT HERO BANNER (25-35% shorter; compact fallback when artwork unavailable)
                    let featured = build_featured_slides(library_items, history, thumb_textures, 6);
                    if !featured.is_empty() && state.search_query.trim().is_empty() {
                        if let Some(act) = render_hero_slideshow(
                            ui,
                            state,
                            &featured,
                            history,
                            thumb_textures,
                        ) {
                            action = Some(act);
                        }
                    }

                    // 3. CONTINUE WATCHING ROW (in-progress videos)
                    let continue_list: Vec<&LibraryVideoItem> = library_items
                        .iter()
                        .filter(|it| {
                            let pct = history.get_pct(&it.path);
                            pct > 1.0 && pct < 90.0
                        })
                        .collect();
                    if !continue_list.is_empty() && state.search_query.trim().is_empty() {
                        let mut sorted_cw = continue_list;
                        sorted_cw.sort_by(|a, b| {
                            let ta = history.get(&a.path).map(|p| p.updated_at).unwrap_or(0.0);
                            let tb = history.get(&b.path).map(|p| p.updated_at).unwrap_or(0.0);
                            tb.partial_cmp(&ta).unwrap_or(std::cmp::Ordering::Equal)
                        });
                        if let Some(act) = render_continue_watching_strip(
                            ui,
                            &sorted_cw,
                            history,
                            thumb_textures,
                        ) {
                            action = Some(act);
                        }
                    }

                    // Compute filtered & sorted list BEFORE drawing the browsing toolbar so result count is exact
                    let q_lower = state.search_query.trim().to_ascii_lowercase();
                    let mut visible: Vec<&LibraryVideoItem> = library_items
                        .iter()
                        .filter(|it| {
                            if let Some(ref g) = state.selected_group {
                                if &it.group_name != g {
                                    return false;
                                }
                            }
                            if !q_lower.is_empty()
                                && !it.display_name.to_ascii_lowercase().contains(&q_lower)
                                && !it.group_name.to_ascii_lowercase().contains(&q_lower)
                                && !it.format_label.to_ascii_lowercase().contains(&q_lower)
                            {
                                return false;
                            }
                            let pct = history.get_pct(&it.path);
                            match state.filter {
                                LibraryFilter::All => true,
                                LibraryFilter::InProgress => pct > 1.0 && pct < 90.0,
                                LibraryFilter::Unwatched => pct <= 1.0,
                                LibraryFilter::Watched => pct >= 90.0,
                            }
                        })
                        .collect();

                    match state.sort {
                        LibrarySort::NameAsc => {
                            visible.sort_by(|a, b| {
                                a.display_name
                                    .to_ascii_lowercase()
                                    .cmp(&b.display_name.to_ascii_lowercase())
                            });
                        }
                        LibrarySort::FileSizeDesc => {
                            visible.sort_by(|a, b| b.file_size.cmp(&a.file_size));
                        }
                        LibrarySort::DurationDesc => {
                            visible.sort_by(|a, b| {
                                b.duration_ms
                                    .unwrap_or(0)
                                    .cmp(&a.duration_ms.unwrap_or(0))
                                    .then_with(|| b.file_size.cmp(&a.file_size))
                            });
                        }
                        LibrarySort::DateAddedDesc => {
                            visible.sort_by(|a, b| {
                                b.created_ts
                                    .partial_cmp(&a.created_ts)
                                    .unwrap_or(std::cmp::Ordering::Equal)
                            });
                        }
                        LibrarySort::LastModifiedDesc => {
                            visible.sort_by(|a, b| {
                                b.modified_ts
                                    .partial_cmp(&a.modified_ts)
                                    .unwrap_or(std::cmp::Ordering::Equal)
                            });
                        }
                        LibrarySort::RecentlyWatched => {
                            visible.sort_by(|a, b| {
                                let ta = history.get(&a.path).map(|p| p.updated_at).unwrap_or(-1.0);
                                let tb = history.get(&b.path).map(|p| p.updated_at).unwrap_or(-1.0);
                                tb.partial_cmp(&ta).unwrap_or(std::cmp::Ordering::Equal)
                            });
                        }
                    }

                    // 4. COHESIVE FILTER, SORT, VIEW TOGGLE & RESULT COUNT TOOLBAR
                    Frame::NONE
                        .fill(COLOR_BG_CARD)
                        .stroke(Stroke::new(1.0_f32, border_subtle()))
                        .corner_radius(CornerRadius::same(RADIUS_LG))
                        .inner_margin(egui::Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 8.0;

                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                                    for (f, label) in [
                                        (LibraryFilter::All, "Tất cả"),
                                        (LibraryFilter::InProgress, "Đang xem"),
                                        (LibraryFilter::Unwatched, "Chưa xem"),
                                        (LibraryFilter::Watched, "Đã xem"),
                                    ] {
                                        if filter_chip(ui, label, state.filter == f) {
                                            state.filter = f;
                                        }
                                    }

                                    ui.add_space(6.0);

                                    // Folder / Group filter when > 1 group
                                    let mut groups: Vec<String> = Vec::new();
                                    for it in library_items {
                                        if !groups.contains(&it.group_name) {
                                            groups.push(it.group_name.clone());
                                        }
                                    }
                                    if groups.len() > 1 {
                                        let cur_grp_lbl = state
                                            .selected_group
                                            .as_deref()
                                            .unwrap_or("Tất cả thư mục");
                                        egui::ComboBox::from_id_salt("fmp_lib_group_filter")
                                            .selected_text(cur_grp_lbl)
                                            .width(156.0)
                                            .show_ui(ui, |ui| {
                                                if ui
                                                    .selectable_label(
                                                        state.selected_group.is_none(),
                                                        "Tất cả thư mục",
                                                    )
                                                    .clicked()
                                                {
                                                    state.selected_group = None;
                                                }
                                                for g in &groups {
                                                    let is_sel = state.selected_group.as_deref()
                                                        == Some(g.as_str());
                                                    if ui.selectable_label(is_sel, g).clicked() {
                                                        state.selected_group = Some(g.clone());
                                                    }
                                                }
                                            });
                                    }

                                    // Sort dropdown (Name, File size, Duration, Date added, Modified, Recently watched)
                                    let sort_lbl = match state.sort {
                                        LibrarySort::NameAsc => "Tên A–Z",
                                        LibrarySort::FileSizeDesc => "Dung lượng",
                                        LibrarySort::DurationDesc => "Thời lượng",
                                        LibrarySort::DateAddedDesc => "Ngày thêm",
                                        LibrarySort::LastModifiedDesc => "Ngày sửa đổi",
                                        LibrarySort::RecentlyWatched => "Xem gần đây",
                                    };
                                    egui::ComboBox::from_id_salt("fmp_lib_sort_combo")
                                        .selected_text(format!("Sắp xếp: {sort_lbl}"))
                                        .width(162.0)
                                        .show_ui(ui, |ui| {
                                            ui.selectable_value(
                                                &mut state.sort,
                                                LibrarySort::NameAsc,
                                                "Tên A–Z",
                                            );
                                            ui.selectable_value(
                                                &mut state.sort,
                                                LibrarySort::FileSizeDesc,
                                                "Dung lượng (lớn nhất)",
                                            );
                                            ui.selectable_value(
                                                &mut state.sort,
                                                LibrarySort::DurationDesc,
                                                "Thời lượng (dài nhất)",
                                            );
                                            ui.selectable_value(
                                                &mut state.sort,
                                                LibrarySort::DateAddedDesc,
                                                "Ngày thêm (mới nhất)",
                                            );
                                            ui.selectable_value(
                                                &mut state.sort,
                                                LibrarySort::LastModifiedDesc,
                                                "Ngày sửa đổi",
                                            );
                                            ui.selectable_value(
                                                &mut state.sort,
                                                LibrarySort::RecentlyWatched,
                                                "Xem gần đây",
                                            );
                                        });

                                    // Right-aligned Grid/List segmented toggle + Result count
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        if view_mode_toggle_btn(
                                            ui,
                                            Icon::Bars3,
                                            state.view_mode == LibraryViewMode::List,
                                            "Chế độ Danh sách (List View)",
                                        ) {
                                            state.view_mode = LibraryViewMode::List;
                                        }
                                        if view_mode_toggle_btn(
                                            ui,
                                            Icon::Squares2x2,
                                            state.view_mode == LibraryViewMode::Grid,
                                            "Chế độ Lưới (Grid View)",
                                        ) {
                                            state.view_mode = LibraryViewMode::Grid;
                                        }

                                        ui.add_space(4.0);
                                        let count_txt = if visible.len() == library_items.len() {
                                            format!("{} phim", visible.len())
                                        } else {
                                            format!("Hiển thị {} / {} phim", visible.len(), library_items.len())
                                        };
                                        ui.label(
                                            RichText::new(count_txt)
                                                .size(FONT_META)
                                                .color(COLOR_TEXT_MUTED),
                                        );
                                    });
                                });

                                // Saved library folders removable source chips
                                if !saved_folders.is_empty() {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                                        ui.label(
                                            RichText::new("Thư mục nguồn:")
                                                .size(FONT_META)
                                                .color(COLOR_TEXT_MUTED),
                                        );
                                        for folder in saved_folders {
                                            let short_name = folder
                                                .file_name()
                                                .and_then(|s| s.to_str())
                                                .filter(|s| !s.is_empty())
                                                .map(str::to_string)
                                                .unwrap_or_else(|| {
                                                    folder.to_string_lossy().to_string()
                                                });
                                            Frame::NONE
                                                .fill(COLOR_BG_ELEVATED)
                                                .stroke(Stroke::new(1.0_f32, border_subtle()))
                                                .corner_radius(CornerRadius::same(RADIUS_SM))
                                                .inner_margin(egui::Margin::symmetric(8, 2))
                                                .show(ui, |ui| {
                                                    ui.horizontal(|ui| {
                                                        ui.spacing_mut().item_spacing.x = 5.0;
                                                        ui.add(Icon::Folder.image(
                                                            12.5,
                                                            COLOR_TEXT_SECONDARY,
                                                        ));
                                                        ui.label(
                                                            RichText::new(&short_name)
                                                                .size(FONT_META)
                                                                .color(COLOR_TEXT_SECONDARY),
                                                        )
                                                        .on_hover_text(
                                                            folder.to_string_lossy().as_ref(),
                                                        );
                                                        if ui
                                                            .add(
                                                                egui::Button::image(
                                                                    Icon::XMark.image(
                                                                        11.0,
                                                                        COLOR_TEXT_MUTED,
                                                                    ),
                                                                )
                                                                .frame(false),
                                                            )
                                                            .on_hover_text(
                                                                "Gỡ thư mục khỏi thư viện (không xóa file trên đĩa)",
                                                            )
                                                            .clicked()
                                                        {
                                                            action = Some(
                                                                LandingAction::RemoveLibraryFolder(
                                                                    folder.clone(),
                                                                ),
                                                            );
                                                        }
                                                    });
                                                });
                                        }
                                    });
                                }
                            });
                        });

                    // 5. RESPONSIVE MEDIA GRID OR LIST VIEW
                    if visible.is_empty() {
                        Frame::NONE
                            .fill(COLOR_BG_CARD)
                            .stroke(Stroke::new(1.0_f32, border_subtle()))
                            .corner_radius(CornerRadius::same(RADIUS_XL))
                            .inner_margin(egui::Margin::symmetric(24, 36))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.vertical_centered(|ui| {
                                    ui.add(Icon::Film.image(36.0, COLOR_TEXT_MUTED));
                                    ui.add_space(8.0);
                                    ui.label(
                                        RichText::new(
                                            "Không tìm thấy phim phù hợp với bộ lọc hiện tại.",
                                        )
                                        .size(13.5)
                                        .strong()
                                        .color(COLOR_TEXT_PRIMARY),
                                    );
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new(
                                            "Thử xóa từ khóa tìm kiếm hoặc chuyển bộ lọc sang \"Tất cả\".",
                                        )
                                        .size(12.0)
                                        .color(COLOR_TEXT_MUTED),
                                    );
                                });
                            });
                    } else {
                        match state.view_mode {
                            LibraryViewMode::Grid => {
                                let avail_w = ui.available_width().max(260.0);
                                let gap = 14.0_f32;
                                // Responsive columns: comfortable cards (min ~218px, max 5 columns)
                                let cols = ((avail_w + gap) / 232.0).floor().clamp(2.0, 5.0) as usize;
                                let card_w = ((avail_w - gap * (cols as f32 - 1.0)) / cols as f32)
                                    .max(180.0);

                                for row_chunk in visible.chunks(cols) {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = gap;
                                        for item in row_chunk {
                                            if let Some(act) = render_media_card(
                                                ui,
                                                &ctx,
                                                item,
                                                card_w,
                                                history.get_pct(&item.path),
                                                thumb_textures.get(&item.norm_key),
                                                "grid",
                                            ) {
                                                action = Some(act);
                                            }
                                        }
                                    });
                                }
                            }
                            LibraryViewMode::List => {
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 6.0;
                                    for item in &visible {
                                        if let Some(act) = render_media_list_row(
                                            ui,
                                            &ctx,
                                            item,
                                            history.get_pct(&item.path),
                                            thumb_textures.get(&item.norm_key),
                                        ) {
                                            action = Some(act);
                                        }
                                    }
                                });
                            }
                        }
                    }

                    ui.add_space(16.0);
                });
        });

    action
}

fn view_mode_toggle_btn(ui: &mut Ui, icon: Icon, active: bool, tooltip: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(30.0, 28.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let bg = if active {
        COLOR_ACCENT
    } else if resp.hovered() {
        Color32::from_rgba_unmultiplied(255, 255, 255, 24)
    } else {
        COLOR_BG_ELEVATED
    };
    let fg = if active || resp.hovered() {
        Color32::WHITE
    } else {
        COLOR_TEXT_SECONDARY
    };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(RADIUS_SM), bg);
    if !active {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(RADIUS_SM),
            Stroke::new(1.0_f32, border_subtle()),
            StrokeKind::Inside,
        );
    }
    icon.paint(ui, rect.center(), 15.0, fg);
    resp.on_hover_text(tooltip).clicked()
}

fn build_featured_slides<'a>(
    items: &'a [LibraryVideoItem],
    history: &HistoryService,
    thumbs: &HashMap<String, TextureHandle>,
    max_slides: usize,
) -> Vec<&'a LibraryVideoItem> {
    let mut ranked: Vec<(&LibraryVideoItem, i32)> = items
        .iter()
        .map(|it| {
            let has_thumb = thumbs.contains_key(&it.norm_key);
            let pct = history.get_pct(&it.path);
            let mut score = 0;
            if has_thumb {
                score += 100;
            }
            if pct > 1.0 && pct < 90.0 {
                score += 50;
            } else if pct == 0.0 {
                score += 20;
            }
            (it, score)
        })
        .collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1));
    ranked
        .into_iter()
        .take(max_slides)
        .map(|(it, _)| it)
        .collect()
}

/// Compact Cinematic Hero Banner (~30% shorter than v3.1.0 initial draft;
/// collapses to a sleek 112px banner when no slide artwork is ready yet).
fn render_hero_slideshow(
    ui: &mut Ui,
    state: &mut LibraryViewState,
    slides: &[&LibraryVideoItem],
    history: &HistoryService,
    thumbs: &HashMap<String, TextureHandle>,
) -> Option<LandingAction> {
    let mut action = None;
    let count = slides.len();
    if count == 0 {
        return None;
    }
    if state.slide_index >= count {
        state.slide_index = 0;
    }

    let cur_item = slides[state.slide_index];
    let cur_tex = thumbs.get(&cur_item.norm_key);
    let any_artwork = slides.iter().any(|s| thumbs.contains_key(&s.norm_key));

    let banner_w = ui.available_width().max(320.0);
    let viewport_h = ui.ctx().screen_rect().height().max(480.0);
    // Cinematic Netflix-style hero occupying ~85% of the content viewport height (compact fallback if no artwork yet)
    let banner_h = if any_artwork {
        ((viewport_h - 62.0) * 0.85).clamp(320.0, 820.0)
    } else {
        150.0
    };
    let (rect, banner_resp) =
        ui.allocate_exact_size(vec2(banner_w, banner_h), Sense::hover());

    let slide_interval = Duration::from_millis(6500);
    if count > 1 && !banner_resp.hovered() {
        let elapsed = state.slide_started_at.elapsed();
        if elapsed >= slide_interval {
            state.advance_slide((state.slide_index + 1) % count);
        } else {
            ui.ctx()
                .request_repaint_after((slide_interval - elapsed).min(Duration::from_millis(250)));
        }
    }

    let fade_t = (state.slide_changed_at.elapsed().as_secs_f32() / ANIM_SLIDE_FADE).clamp(0.0, 1.0);
    let smooth_t = fade_t * fade_t * (3.0 - 2.0 * fade_t);
    if fade_t < 1.0 {
        ui.ctx().request_repaint();
    }
    let ken_burns =
        1.0 + (state.slide_started_at.elapsed().as_secs_f32() / 6.5).clamp(0.0, 1.0) * 0.035;

    let painter = ui.painter().with_clip_rect(rect);
    let radius = CornerRadius::same(RADIUS_XL);
    painter.rect_filled(rect, radius, COLOR_BG_CARD);

    let prev_tex = state
        .prev_slide_index
        .and_then(|i| slides.get(i))
        .and_then(|it| thumbs.get(&it.norm_key));

    if fade_t < 1.0 {
        if let Some(ptex) = prev_tex {
            let alpha = ((1.0 - smooth_t) * 255.0).round() as u8;
            paint_cover_image(
                &painter,
                rect,
                ptex,
                1.035,
                Color32::from_rgba_unmultiplied(255, 255, 255, alpha),
            );
        }
    }
    if let Some(ctex) = cur_tex {
        let alpha = (smooth_t * 255.0).round() as u8;
        paint_cover_image(
            &painter,
            rect,
            ctex,
            ken_burns,
            Color32::from_rgba_unmultiplied(255, 255, 255, alpha),
        );
    }

    // Subtle dark scrim for crisp text legibility without washing out artwork
    if any_artwork {
        let bands = 12usize;
        for i in 0..bands {
            let frac = i as f32 / bands as f32;
            let x0 = rect.left() + rect.width() * (frac * 0.68);
            let x1 = rect.left() + rect.width() * (((i + 1) as f32 / bands as f32) * 0.68);
            let alpha = ((1.0 - frac).powf(1.45) * 222.0) as u8;
            painter.rect_filled(
                Rect::from_min_max(pos2(x0, rect.top()), pos2(x1, rect.bottom())),
                0.0,
                Color32::from_rgba_unmultiplied(11, 12, 15, alpha),
            );
        }
        for i in 0..6usize {
            let frac = i as f32 / 6.0;
            let y0 = rect.bottom() - rect.height() * 0.45 * (1.0 - frac);
            let y1 = rect.bottom() - rect.height() * 0.45 * (1.0 - (i + 1) as f32 / 6.0);
            let alpha = (frac.powf(1.3) * 185.0) as u8;
            painter.rect_filled(
                Rect::from_min_max(pos2(rect.left(), y0), pos2(rect.right(), y1)),
                0.0,
                Color32::from_rgba_unmultiplied(11, 12, 15, alpha),
            );
        }
    }
    painter.rect_stroke(rect, radius, Stroke::new(1.0_f32, border_subtle()), StrokeKind::Inside);

    let pct = history.get_pct(&cur_item.path);
    let badge_text = if pct > 1.0 && pct < 90.0 {
        format!("ĐANG XEM • {}%", pct.round() as i32)
    } else if pct >= 90.0 {
        "ĐÃ XEM XONG".to_string()
    } else {
        "NỔI BẬT".to_string()
    };

    let content_rect = Rect::from_min_max(
        pos2(rect.left() + 34.0, rect.top() + 24.0),
        pos2(rect.left() + (rect.width() * 0.68).max(300.0), rect.bottom() - 36.0),
    );
    let mut content_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(content_rect)
            .layout(Layout::bottom_up(Align::Min)),
    );
    content_ui.spacing_mut().item_spacing.y = 10.0;

    // Action Buttons row (consistent 38px height)
    content_ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let play_lbl = if pct > 1.0 && pct < 90.0 {
            "Tiếp tục xem"
        } else {
            "Phát ngay"
        };
        if icon_text_button(
            ui,
            Icon::Play,
            play_lbl,
            vec2(142.0, 38.0),
            IconButtonStyle {
                font_px: 13.5,
                icon_px: 17.0,
                radius: RADIUS_MD,
                ..IconButtonStyle::accent(COLOR_ACCENT, COLOR_ACCENT_HOVER)
            },
        )
        .clicked()
        {
            action = Some(LandingAction::PlayVideo(cur_item.path.clone()));
        }

        if icon_text_button(
            ui,
            Icon::InformationCircle,
            "Thuộc tính",
            vec2(118.0, 38.0),
            IconButtonStyle {
                fill: Color32::from_rgba_unmultiplied(255, 255, 255, 24),
                hover_fill: Color32::from_rgba_unmultiplied(255, 255, 255, 42),
                stroke: Stroke::new(1.0_f32, border_strong()),
                fg: Color32::WHITE,
                font_px: 13.0,
                icon_px: 16.0,
                radius: RADIUS_MD,
            },
        )
        .clicked()
        {
            action = Some(LandingAction::ShowProperties(cur_item.path.clone()));
        }
    });

    // Metadata line: Folder • Format • File Size • Resolution/Duration
    let meta_line = build_item_meta_summary(cur_item, true);
    content_ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.add(Icon::Folder.image(14.0, COLOR_TEXT_SECONDARY));
        ui.add(
            egui::Label::new(
                RichText::new(meta_line)
                    .size(13.0)
                    .color(COLOR_TEXT_SECONDARY),
            )
            .truncate(),
        );
    });

    // Clean Movie Title (truncated with tooltip)
    let title_sz = if any_artwork { 28.0 } else { FONT_HERO_TITLE };
    content_ui
        .add(
            egui::Label::new(
                RichText::new(&cur_item.display_name)
                    .size(title_sz)
                    .strong()
                    .color(Color32::WHITE),
            )
            .truncate(),
        )
        .on_hover_text(&cur_item.display_name);

    // Compact status badge
    let badge_bg = if pct >= 90.0 {
        COLOR_SUCCESS
    } else {
        COLOR_ACCENT
    };
    Frame::NONE
        .fill(badge_bg)
        .corner_radius(CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(8, 2))
        .show(&mut content_ui, |ui| {
            ui.label(
                RichText::new(badge_text)
                    .size(FONT_BADGE)
                    .strong()
                    .color(Color32::WHITE),
            );
        });

    // Refined Carousel Controls & Animated Indicators
    if count > 1 {
        let prev_r = Rect::from_center_size(
            pos2(rect.right() - 72.0, rect.bottom() - 24.0),
            vec2(30.0, 30.0),
        );
        let next_r = Rect::from_center_size(
            pos2(rect.right() - 34.0, rect.bottom() - 24.0),
            vec2(30.0, 30.0),
        );
        if slide_nav_btn(ui, prev_r, Icon::ChevronLeft, "fmp_hero_prev", "Slide trước") {
            let next = if state.slide_index == 0 {
                count - 1
            } else {
                state.slide_index - 1
            };
            state.advance_slide(next);
        }
        if slide_nav_btn(ui, next_r, Icon::ChevronRight, "fmp_hero_next", "Slide tiếp theo") {
            state.advance_slide((state.slide_index + 1) % count);
        }

        let total_dots_w: f32 = (0..count)
            .map(|i| if i == state.slide_index { 22.0 } else { 7.0 })
            .sum::<f32>()
            + (count.saturating_sub(1) as f32) * 5.0;
        let mut dx = rect.center().x - total_dots_w * 0.5;
        let dy = rect.bottom() - 14.0;
        for i in 0..count {
            let active = i == state.slide_index;
            let dot_w = ui.ctx().animate_value_with_time(
                Id::new(("fmp_slide_dot_w", i)),
                if active { 22.0 } else { 7.0 },
                ANIM_NORMAL,
            );
            let dot_r = Rect::from_center_size(pos2(dx + dot_w * 0.5, dy), vec2(dot_w, 5.0));
            let resp = ui.interact(dot_r.expand(4.0), Id::new(("fmp_slide_dot", i)), Sense::click());
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            let col = if active {
                COLOR_ACCENT
            } else if resp.hovered() {
                Color32::from_rgba_unmultiplied(255, 255, 255, 190)
            } else {
                Color32::from_rgba_unmultiplied(255, 255, 255, 85)
            };
            ui.painter().rect_filled(dot_r, CornerRadius::same(3), col);
            if resp.clicked() {
                state.advance_slide(i);
            }
            dx += dot_w + 5.0;
        }
    }

    action
}

fn build_item_meta_summary(item: &LibraryVideoItem, include_group: bool) -> String {
    let mut parts = Vec::with_capacity(4);
    if include_group && !item.group_name.is_empty() {
        parts.push(item.group_name.clone());
    }
    if !item.format_label.is_empty() {
        parts.push(item.format_label.clone());
    }
    if item.file_size > 0 {
        parts.push(format_file_size_short(item.file_size));
    }
    if let Some(ref res) = item.resolution {
        parts.push(res.clone());
    }
    if let Some(dur) = item.duration_ms.filter(|&d| d > 0) {
        parts.push(format_time_ms(dur));
    }
    parts.join(" • ")
}

fn slide_nav_btn(ui: &mut Ui, rect: Rect, icon: Icon, id_salt: &str, tooltip: &str) -> bool {
    let resp = ui.interact(rect, Id::new(id_salt), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let bg = if resp.hovered() {
        COLOR_ACCENT
    } else {
        Color32::from_rgba_unmultiplied(18, 18, 22, 195)
    };
    ui.painter().rect_filled(rect, CornerRadius::same(15), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(15),
        Stroke::new(1.0_f32, border_strong()),
        StrokeKind::Inside,
    );
    icon.paint(ui, rect.center(), 15.0, Color32::WHITE);
    resp.on_hover_text(tooltip).clicked()
}

fn paint_cover_image(
    painter: &egui::Painter,
    rect: Rect,
    tex: &TextureHandle,
    zoom: f32,
    tint: Color32,
) {
    let ts = tex.size_vec2();
    let tex_ar = (ts.x / ts.y.max(1.0)).max(0.1);
    let box_ar = rect.width() / rect.height().max(1.0);
    let (uv_w, uv_h) = if box_ar > tex_ar {
        (1.0 / zoom, (tex_ar / box_ar) / zoom)
    } else {
        ((box_ar / tex_ar) / zoom, 1.0 / zoom)
    };
    let u0 = (0.5 - uv_w * 0.5).clamp(0.0, 0.49);
    let v0 = (0.5 - uv_h * 0.5).clamp(0.0, 0.49);
    let uv = Rect::from_min_max(pos2(u0, v0), pos2(1.0 - u0, 1.0 - v0));
    painter.image(tex.id(), rect, uv, tint);
}

fn render_continue_watching_strip(
    ui: &mut Ui,
    items: &[&LibraryVideoItem],
    history: &HistoryService,
    thumbs: &HashMap<String, TextureHandle>,
) -> Option<LandingAction> {
    let mut action = None;
    let ctx = ui.ctx().clone();

    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = SPACE_SM;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.add(Icon::Clock.image(15.0, COLOR_ACCENT));
            ui.label(
                RichText::new("TIẾP TỤC XEM")
                    .size(FONT_SECTION)
                    .strong()
                    .color(COLOR_TEXT_PRIMARY),
            );
            ui.label(
                RichText::new(format!("({})", items.len()))
                    .size(FONT_META)
                    .color(COLOR_TEXT_MUTED),
            );
        });

        ScrollArea::horizontal()
            .id_salt("fmp_continue_watching_scroll")
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = SPACE_MD;
                    for item in items.iter().take(10) {
                        if let Some(act) = render_media_card(
                            ui,
                            &ctx,
                            item,
                            236.0,
                            history.get_pct(&item.path),
                            thumbs.get(&item.norm_key),
                            "cw",
                        ) {
                            action = Some(act);
                        }
                    }
                });
            });
    });

    action
}

/// Redesigned Media Card (Grid View):
/// - Consistent 16:9 thumbnail with subtle hover zoom & contextual Play overlay
/// - Polished fallback placeholder when artwork unavailable
/// - 2-line max title with full-title hover tooltip
/// - Metadata row (format, file size, resolution/duration) & clear watch state
fn render_media_card(
    ui: &mut Ui,
    ctx: &egui::Context,
    item: &LibraryVideoItem,
    card_w: f32,
    pct: f64,
    thumb: Option<&TextureHandle>,
    scope_salt: &str,
) -> Option<LandingAction> {
    let mut action = None;
    let thumb_h = (card_w * 9.0 / 16.0).round();
    let card_h = thumb_h + 74.0;

    let (base_rect, resp) = ui.allocate_exact_size(vec2(card_w, card_h), Sense::click());
    let hovered = resp.hovered();
    if hovered {
        ctx.set_cursor_icon(CursorIcon::PointingHand);
    }

    let hover_t = ctx.animate_bool_with_time(
        Id::new(("fmp_card_hover", scope_salt, &item.norm_key)),
        hovered,
        ANIM_NORMAL,
    );
    let lift_y = -2.5 * hover_t;
    let rect = base_rect.translate(vec2(0.0, lift_y));

    let mut title_truncated = false;
    if ui.is_rect_visible(base_rect.expand(6.0)) {
        let painter = ui.painter();
        let bg = lerp_color(COLOR_BG_CARD, Color32::from_rgb(0x1E, 0x20, 0x26), hover_t);
        let border_col = lerp_color(border_subtle(), COLOR_ACCENT, hover_t);
        painter.rect_filled(rect, CornerRadius::same(RADIUS_LG), bg);
        painter.rect_stroke(
            rect,
            CornerRadius::same(RADIUS_LG),
            Stroke::new(1.0 + 0.35 * hover_t, border_col),
            StrokeKind::Inside,
        );

        let thumb_rect = Rect::from_min_size(rect.min, vec2(card_w, thumb_h));
        let thumb_clip = painter.with_clip_rect(thumb_rect);
        thumb_clip.rect_filled(
            thumb_rect,
            CornerRadius {
                nw: RADIUS_LG,
                ne: RADIUS_LG,
                sw: 0,
                se: 0,
            },
            Color32::from_rgb(0x12, 0x13, 0x17),
        );
        if let Some(tex) = thumb {
            paint_cover_image(
                &thumb_clip,
                thumb_rect,
                tex,
                1.0 + 0.035 * hover_t,
                Color32::WHITE,
            );
        } else {
            // Polished subtle placeholder instead of harsh black rectangle
            thumb_clip.circle_filled(
                thumb_rect.center(),
                22.0,
                Color32::from_rgba_unmultiplied(255, 255, 255, 10),
            );
            Icon::Film.paint(
                ui,
                thumb_rect.center(),
                22.0,
                Color32::from_rgb(0x64, 0x6A, 0x76),
            );
        }

        // Hover dim + smooth contextual Play circle
        if hover_t > 0.02 {
            let dim_a = (hover_t * 100.0) as u8;
            thumb_clip.rect_filled(
                thumb_rect,
                0.0,
                Color32::from_rgba_unmultiplied(0, 0, 0, dim_a),
            );
            let circle_r = 18.0 + 2.5 * hover_t;
            let play_a = (hover_t * 245.0) as u8;
            thumb_clip.circle_filled(
                thumb_rect.center(),
                circle_r,
                Color32::from_rgba_unmultiplied(0, 120, 212, play_a),
            );
            Icon::Play.paint(
                ui,
                thumb_rect.center(),
                17.0,
                Color32::from_rgba_unmultiplied(255, 255, 255, play_a),
            );
        }

        // Top-left Format pill (e.g. MP4 / MKV)
        if !item.format_label.is_empty() {
            let fmt_r = Rect::from_min_size(
                pos2(thumb_rect.left() + 8.0, thumb_rect.top() + 8.0),
                vec2(38.0, 18.0),
            );
            thumb_clip.rect_filled(
                fmt_r,
                CornerRadius::same(4),
                Color32::from_rgba_unmultiplied(12, 13, 16, 200),
            );
            thumb_clip.text(
                fmt_r.center(),
                Align2::CENTER_CENTER,
                &item.format_label,
                FontId::proportional(9.5),
                COLOR_TEXT_SECONDARY,
            );
        }

        // Top-right Watched / Watching state badge
        if pct >= 90.0 {
            let b_rect = Rect::from_min_size(
                pos2(thumb_rect.right() - 70.0, thumb_rect.top() + 8.0),
                vec2(62.0, 19.0),
            );
            thumb_clip.rect_filled(
                b_rect,
                CornerRadius::same(4),
                Color32::from_rgba_unmultiplied(16, 124, 65, 232),
            );
            paint_icon_with_text(
                ui,
                b_rect,
                Icon::Check,
                10.5,
                "Đã xem",
                FontId::proportional(10.0),
                Color32::WHITE,
            );
        } else if pct > 1.0 {
            let b_rect = Rect::from_min_size(
                pos2(thumb_rect.right() - 46.0, thumb_rect.top() + 8.0),
                vec2(38.0, 19.0),
            );
            thumb_clip.rect_filled(
                b_rect,
                CornerRadius::same(4),
                Color32::from_rgba_unmultiplied(12, 13, 16, 212),
            );
            thumb_clip.text(
                b_rect.center(),
                Align2::CENTER_CENTER,
                format!("{}%", pct.round() as i32),
                FontId::proportional(10.0),
                COLOR_ACCENT_HOVER,
            );
        }

        // Bottom-right duration pill if known
        if let Some(dur) = item.duration_ms.filter(|&d| d > 0) {
            let dur_str = format_time_ms(dur);
            let dur_r = Rect::from_min_size(
                pos2(thumb_rect.right() - 56.0, thumb_rect.bottom() - 24.0),
                vec2(48.0, 18.0),
            );
            thumb_clip.rect_filled(
                dur_r,
                CornerRadius::same(4),
                Color32::from_rgba_unmultiplied(10, 10, 14, 210),
            );
            thumb_clip.text(
                dur_r.center(),
                Align2::CENTER_CENTER,
                dur_str,
                FontId::monospace(10.0),
                Color32::WHITE,
            );
        }

        // Progress bar along bottom edge of thumbnail
        if pct > 0.5 {
            let bar_h = 3.5_f32;
            let track = Rect::from_min_max(
                pos2(thumb_rect.left(), thumb_rect.bottom() - bar_h),
                thumb_rect.max,
            );
            thumb_clip.rect_filled(track, 0.0, Color32::from_rgba_unmultiplied(0, 0, 0, 160));
            let fill_w = track.width() * ((pct as f32) / 100.0).clamp(0.0, 1.0);
            let bar_col = if pct >= 90.0 {
                COLOR_SUCCESS
            } else {
                COLOR_ACCENT
            };
            thumb_clip.rect_filled(
                Rect::from_min_max(track.min, pos2(track.left() + fill_w, track.bottom())),
                0.0,
                bar_col,
            );
        }

        // Two-line maximum movie title
        let pad_x = 10.0;
        let text_w = (card_w - pad_x * 2.0).max(60.0);
        let title_clip = Rect::from_min_max(
            pos2(rect.left() + pad_x, thumb_rect.bottom() + 8.0),
            pos2(rect.right() - pad_x, thumb_rect.bottom() + 44.0),
        );
        let mut job = egui::text::LayoutJob::simple(
            item.display_name.clone(),
            FontId::proportional(FONT_CARD_TITLE),
            COLOR_TEXT_PRIMARY,
            text_w,
        );
        job.wrap.max_rows = 2;
        job.wrap.break_anywhere = false;
        let galley = ui.fonts(|f| f.layout_job(job));
        title_truncated = galley.elided || galley.rows.len() >= 2;
        painter.with_clip_rect(title_clip).galley(
            pos2(rect.left() + pad_x, thumb_rect.bottom() + 8.0),
            galley,
            COLOR_TEXT_PRIMARY,
        );

        // Metadata footer line: Size • Group / Resolution
        let meta_txt = build_item_meta_summary(item, true);
        let sub_clip = Rect::from_min_max(
            pos2(rect.left() + pad_x, rect.bottom() - 22.0),
            pos2(rect.right() - pad_x, rect.bottom() - 6.0),
        );
        painter.with_clip_rect(sub_clip).text(
            pos2(rect.left() + pad_x, rect.bottom() - 14.0),
            Align2::LEFT_CENTER,
            meta_txt,
            FontId::proportional(FONT_META),
            COLOR_TEXT_MUTED,
        );
    }

    if resp.clicked() {
        action = Some(LandingAction::PlayVideo(item.path.clone()));
    }

    let resp = if title_truncated {
        resp.on_hover_text(&item.display_name)
    } else {
        resp
    };

    attach_card_context_menu(resp, item, &mut action);
    action
}

/// Compact List View row (`64px` height) with 16:9 thumbnail, title, metadata, progress, and context menu.
fn render_media_list_row(
    ui: &mut Ui,
    ctx: &egui::Context,
    item: &LibraryVideoItem,
    pct: f64,
    thumb: Option<&TextureHandle>,
) -> Option<LandingAction> {
    let mut action = None;
    let row_w = ui.available_width().max(300.0);
    let row_h = 64.0_f32;
    let (rect, resp) = ui.allocate_exact_size(vec2(row_w, row_h), Sense::click());
    let hovered = resp.hovered();
    if hovered {
        ctx.set_cursor_icon(CursorIcon::PointingHand);
    }

    let hover_t = ctx.animate_bool_with_time(
        Id::new(("fmp_list_hover", &item.norm_key)),
        hovered,
        ANIM_FAST,
    );

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let bg = lerp_color(COLOR_BG_CARD, Color32::from_rgb(0x1E, 0x21, 0x28), hover_t);
        let border_col = lerp_color(border_subtle(), COLOR_ACCENT, hover_t);
        painter.rect_filled(rect, CornerRadius::same(RADIUS_MD), bg);
        painter.rect_stroke(
            rect,
            CornerRadius::same(RADIUS_MD),
            Stroke::new(1.0_f32, border_col),
            StrokeKind::Inside,
        );

        let thumb_rect = Rect::from_min_size(
            pos2(rect.left() + 8.0, rect.center().y - 25.0),
            vec2(88.0, 50.0),
        );
        let t_clip = painter.with_clip_rect(thumb_rect);
        t_clip.rect_filled(
            thumb_rect,
            CornerRadius::same(RADIUS_SM),
            Color32::from_rgb(0x12, 0x13, 0x17),
        );
        if let Some(tex) = thumb {
            paint_cover_image(&t_clip, thumb_rect, tex, 1.0 + 0.03 * hover_t, Color32::WHITE);
        } else {
            Icon::Film.paint(ui, thumb_rect.center(), 18.0, COLOR_TEXT_MUTED);
        }
        if hover_t > 0.05 {
            let a = (hover_t * 235.0) as u8;
            t_clip.circle_filled(
                thumb_rect.center(),
                13.0,
                Color32::from_rgba_unmultiplied(0, 120, 212, a),
            );
            Icon::Play.paint(
                ui,
                thumb_rect.center(),
                12.0,
                Color32::from_rgba_unmultiplied(255, 255, 255, a),
            );
        }

        // Right-side status & size block
        let right_block_w = 180.0_f32;
        let info_left = thumb_rect.right() + 12.0;
        let info_right = (rect.right() - right_block_w - 12.0).max(info_left + 80.0);

        // Title
        let title_clip = Rect::from_min_max(
            pos2(info_left, rect.top() + 10.0),
            pos2(info_right, rect.center().y + 2.0),
        );
        painter.with_clip_rect(title_clip).text(
            pos2(info_left, rect.top() + 21.0),
            Align2::LEFT_CENTER,
            &item.display_name,
            FontId::proportional(FONT_CARD_TITLE),
            COLOR_TEXT_PRIMARY,
        );

        // Subtitle metadata
        let meta_txt = build_item_meta_summary(item, true);
        let sub_clip = Rect::from_min_max(
            pos2(info_left, rect.center().y + 2.0),
            pos2(info_right, rect.bottom() - 8.0),
        );
        painter.with_clip_rect(sub_clip).text(
            pos2(info_left, rect.bottom() - 19.0),
            Align2::LEFT_CENTER,
            meta_txt,
            FontId::proportional(FONT_META),
            COLOR_TEXT_MUTED,
        );

        // Right-side status + progress bar
        let status_left = rect.right() - right_block_w;
        let (st_text, st_col) = if pct >= 90.0 {
            ("Đã xem xong".to_string(), COLOR_SUCCESS)
        } else if pct > 1.0 {
            (format!("Đang xem {}%", pct.round() as i32), COLOR_ACCENT_HOVER)
        } else {
            ("Chưa xem".to_string(), COLOR_TEXT_MUTED)
        };
        painter.text(
            pos2(rect.right() - 14.0, rect.top() + 22.0),
            Align2::RIGHT_CENTER,
            st_text,
            FontId::proportional(FONT_META),
            st_col,
        );
        let bar_r = Rect::from_min_max(
            pos2(status_left + 20.0, rect.bottom() - 20.0),
            pos2(rect.right() - 14.0, rect.bottom() - 16.0),
        );
        painter.rect_filled(
            bar_r,
            CornerRadius::same(2),
            Color32::from_rgba_unmultiplied(255, 255, 255, 22),
        );
        if pct > 0.5 {
            let fw = bar_r.width() * ((pct as f32) / 100.0).clamp(0.0, 1.0);
            let bar_col = if pct >= 90.0 { COLOR_SUCCESS } else { COLOR_ACCENT };
            painter.rect_filled(
                Rect::from_min_max(bar_r.min, pos2(bar_r.left() + fw, bar_r.bottom())),
                CornerRadius::same(2),
                bar_col,
            );
        }
    }

    if resp.clicked() {
        action = Some(LandingAction::PlayVideo(item.path.clone()));
    }
    let resp = resp.on_hover_text(&item.display_name);
    attach_card_context_menu(resp, item, &mut action);
    action
}

fn attach_card_context_menu(
    resp: egui::Response,
    item: &LibraryVideoItem,
    action: &mut Option<LandingAction>,
) {
    let file_exists = item.path.is_file();
    resp.context_menu(|ui| {
        ui.set_min_width(188.0);
        if ui
            .add_enabled(file_exists, lib_menu_item(Icon::Play, "Phát video"))
            .clicked()
        {
            *action = Some(LandingAction::PlayVideo(item.path.clone()));
            ui.close_menu();
        }
        ui.separator();
        if ui
            .add_enabled(file_exists, lib_menu_item(Icon::PencilSquare, "Đổi tên..."))
            .clicked()
        {
            *action = Some(LandingAction::RenameVideo(item.path.clone()));
            ui.close_menu();
        }
        if ui
            .add(lib_menu_item(Icon::MinusCircle, "Bỏ khỏi danh sách"))
            .clicked()
        {
            *action = Some(LandingAction::RemoveFromLibrary(item.path.clone()));
            ui.close_menu();
        }
        if ui
            .add_enabled(file_exists, lib_menu_item(Icon::Trash, "Xóa vào Thùng rác..."))
            .clicked()
        {
            *action = Some(LandingAction::DeleteVideo(item.path.clone()));
            ui.close_menu();
        }
        ui.separator();
        if ui
            .add_enabled(
                file_exists,
                lib_menu_item(Icon::FolderOpen, "Mở thư mục chứa tệp"),
            )
            .clicked()
        {
            *action = Some(LandingAction::OpenFileLocation(item.path.clone()));
            ui.close_menu();
        }
        if ui
            .add(lib_menu_item(Icon::InformationCircle, "Thuộc tính video"))
            .clicked()
        {
            *action = Some(LandingAction::ShowProperties(item.path.clone()));
            ui.close_menu();
        }
    });
}

fn lib_menu_item(icon: Icon, text: &str) -> egui::Button<'static> {
    egui::Button::image_and_text(
        icon.image(15.0, COLOR_TEXT_PRIMARY),
        RichText::new(text.to_owned()).size(FONT_BODY),
    )
}

fn filter_chip(ui: &mut Ui, label: &str, active: bool) -> bool {
    let font = FontId::proportional(12.0);
    let tw = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), Color32::WHITE)
        .size()
        .x;
    let (rect, resp) = ui.allocate_exact_size(vec2(tw + 22.0, 28.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let active_t = ui
        .ctx()
        .animate_bool_with_time(Id::new(("fmp_chip", label)), active, ANIM_FAST);
    let bg = lerp_color(
        if resp.hovered() {
            Color32::from_rgba_unmultiplied(255, 255, 255, 24)
        } else {
            COLOR_BG_ELEVATED
        },
        COLOR_ACCENT,
        active_t,
    );
    ui.painter().rect_filled(rect, CornerRadius::same(14), bg);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        font,
        if active || resp.hovered() {
            Color32::WHITE
        } else {
            COLOR_TEXT_SECONDARY
        },
    );
    resp.clicked()
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| -> u8 { ((x as f32) + ((y as f32) - (x as f32)) * t).round() as u8 };
    Color32::from_rgba_unmultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

/// First-run welcome screen shown when no library folder has been added yet.
fn render_empty_welcome(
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
    let card_h = 284.0_f32;

    Frame::NONE.fill(COLOR_BG_APP).show(ui, |ui| {
        ui.set_min_size(avail);

        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(16.0);
                if let Some(rel) = updater.has_available_update() {
                    if icon_text_button(
                        ui,
                        Icon::Sparkles,
                        &format!("Cập nhật {}", rel.version_label),
                        vec2(124.0, 32.0),
                        IconButtonStyle {
                            font_px: 12.0,
                            icon_px: 15.0,
                            radius: RADIUS_MD,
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
                } else if icon_text_button(
                    ui,
                    Icon::ArrowDownTray,
                    &format!("v{CURRENT_VERSION}"),
                    vec2(82.0, 30.0),
                    IconButtonStyle {
                        font_px: 12.0,
                        icon_px: 14.0,
                        radius: RADIUS_MD,
                        ..IconButtonStyle::subtle(COLOR_TEXT_SECONDARY, border_subtle())
                    },
                )
                .on_hover_text("Kiểm tra cập nhật từ GitHub")
                .clicked()
                {
                    action = Some(LandingAction::OpenUpdateModal);
                }
            });
        });

        ui.vertical_centered(|ui| {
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
                    .fill(Color32::from_rgb(0x36, 0x22, 0x12))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0xD8, 0x82, 0x2B)))
                    .corner_radius(CornerRadius::same(RADIUS_MD))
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

            let (card_rect, _) =
                ui.allocate_exact_size(vec2(card_w, card_h), Sense::hover());
            let card_bg = if is_hovering_drop {
                Color32::from_rgb(0x1C, 0x24, 0x30)
            } else {
                COLOR_BG_CARD
            };
            let border_col = if is_hovering_drop {
                COLOR_ACCENT
            } else {
                border_strong()
            };

            let painter = ui.painter();
            painter.rect_filled(card_rect, CornerRadius::same(16), card_bg);
            draw_dashed_rounded_border(painter, card_rect, 16.0, Stroke::new(1.5_f32, border_col));

            let mut card_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(card_rect.shrink2(vec2(24.0, 22.0)))
                    .layout(Layout::top_down(Align::Center)),
            );

            card_ui.add_space(14.0);
            if let Some(tex) = logo_texture {
                card_ui.add(
                    egui::Image::new(tex)
                        .fit_to_exact_size(vec2(56.0, 56.0))
                        .corner_radius(CornerRadius::same(RADIUS_LG)),
                );
            } else {
                card_ui.add(Icon::Film.image(50.0, COLOR_ACCENT));
            }

            card_ui.add_space(8.0);
            card_ui.label(
                RichText::new("Fluent Media Player")
                    .font(FontId::proportional(23.0))
                    .strong()
                    .color(COLOR_TEXT_PRIMARY),
            );
            card_ui.add_space(4.0);
            card_ui.label(
                RichText::new(
                    "Thêm thư mục phim để tạo Thư viện, hoặc kéo thả tệp video để phát ngay",
                )
                .font(FontId::proportional(13.0))
                .color(COLOR_TEXT_SECONDARY),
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
                    IconButtonStyle::accent(COLOR_ACCENT, COLOR_ACCENT_HOVER),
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
                        font_px: 13.0,
                        icon_px: 17.0,
                        fill: Color32::from_rgba_unmultiplied(255, 255, 255, 16),
                        ..IconButtonStyle::subtle(COLOR_TEXT_PRIMARY, border_subtle())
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
                                Color32::from_rgb(0x22, 0x24, 0x2A)
                            } else {
                                COLOR_BG_CARD
                            };
                            let st = if hovered {
                                Stroke::new(1.0_f32, COLOR_ACCENT)
                            } else {
                                Stroke::new(1.0_f32, border_subtle())
                            };
                            ui.painter()
                                .rect_filled(row_rect, CornerRadius::same(RADIUS_MD), bg);
                            ui.painter().rect_stroke(
                                row_rect,
                                CornerRadius::same(RADIUS_MD),
                                st,
                                StrokeKind::Inside,
                            );

                            let inner = row_rect.shrink2(vec2(12.0, 6.0));
                            let btn_w = 88.0;
                            let btn_rect = Rect::from_min_max(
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
                                COLOR_TEXT_SECONDARY,
                            );
                            let clipped = ui.painter().with_clip_rect(Rect::from_min_max(
                                inner.min,
                                pos2(inner.left() + text_max_w, inner.bottom()),
                            ));
                            clipped.text(
                                pos2(inner.left() + 24.0, inner.center().y),
                                Align2::LEFT_CENTER,
                                label_text,
                                FontId::proportional(13.0),
                                COLOR_TEXT_PRIMARY,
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

fn draw_dashed_rounded_border(
    painter: &egui::Painter,
    rect: Rect,
    radius: f32,
    stroke: Stroke,
) {
    painter.rect_stroke(
        rect,
        CornerRadius::same(radius as u8),
        Stroke::new(1.0_f32, stroke.color.gamma_multiply(0.45)),
        StrokeKind::Inside,
    );
    let dash = 9.0_f32;
    let gap = 6.0_f32;
    let step = dash + gap;

    let mut x = rect.left() + radius;
    while x + dash <= rect.right() - radius {
        painter.line_segment(
            [pos2(x, rect.top() + 1.0), pos2(x + dash, rect.top() + 1.0)],
            stroke,
        );
        painter.line_segment(
            [
                pos2(x, rect.bottom() - 1.0),
                pos2(x + dash, rect.bottom() - 1.0),
            ],
            stroke,
        );
        x += step;
    }

    let mut y = rect.top() + radius;
    while y + dash <= rect.bottom() - radius {
        painter.line_segment(
            [pos2(rect.left() + 1.0, y), pos2(rect.left() + 1.0, y + dash)],
            stroke,
        );
        painter.line_segment(
            [
                pos2(rect.right() - 1.0, y),
                pos2(rect.right() - 1.0, y + dash),
            ],
            stroke,
        );
        y += step;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_ui_renders_cleanly_in_grid_and_list_across_window_sizes() {
        let ctx = egui::Context::default();
        egui_extras::install_image_loaders(&ctx);
        let history = HistoryService::new(None);
        let updater = UpdateManager::default();
        let thumbs = HashMap::new();
        let saved = vec![PathBuf::from(r"H:\Phim")];
        let items: Vec<LibraryVideoItem> = (1..=8)
            .map(|i| LibraryVideoItem {
                path: PathBuf::from(format!(r"H:\Phim\Sample_Movie_{i}.mp4")),
                norm_key: format!("h:\\phim\\sample_movie_{i}.mp4"),
                display_name: format!("Sample Movie {i} Very Long Title For Two Line Wrapping"),
                group_name: "Phim".into(),
                root_folder: PathBuf::from(r"H:\Phim"),
                file_size: (i as u64) * 250_000_000,
                format_label: "MP4".into(),
                created_ts: 1_700_000_000.0 + i as f64,
                modified_ts: 1_700_000_000.0 + i as f64,
                duration_ms: Some((i as i64) * 600_000),
                resolution: Some("1080p".into()),
            })
            .collect();

        for screen_sz in [
            vec2(850.0, 550.0),
            vec2(1180.0, 780.0),
            vec2(1920.0, 1080.0),
        ] {
            for mode in [LibraryViewMode::Grid, LibraryViewMode::List] {
                let mut st = LibraryViewState {
                    view_mode: mode,
                    ..Default::default()
                };
                let raw = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, screen_sz)),
                    ..Default::default()
                };
                let _ = ctx.run(raw, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let _ = render_library_home(
                            ui,
                            &mut st,
                            None,
                            &saved,
                            &items,
                            &history,
                            &thumbs,
                            &[],
                            &updater,
                            false,
                            None,
                        );
                    });
                });
            }
        }
    }
}
