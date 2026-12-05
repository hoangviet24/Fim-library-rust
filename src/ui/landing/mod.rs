mod cards;
mod hero;
mod modals;

use self::cards::{
    lerp_color, render_frosted_media_card, render_left_continue_row,
    render_left_spotlight_card, render_media_list_row, render_series_card,
    render_series_list_row,
};
use self::hero::{build_featured_slides, filter_chip, paint_cover_image, render_hero_slideshow};
use self::modals::render_empty_welcome;
pub use self::modals::{render_settings_modal, render_update_modal, SettingsModalState};

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Frame, Id, Layout,
    Order, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, TextureHandle, Ui,
    Window,
};

use crate::history::{HistoryService, WatchProgress};
use crate::library::{group_indices_by_series, parse_series_info};
use crate::ui::icons::{
    icon_text_button, paint_icon_with_text, Icon, IconButtonStyle,
};
#[allow(unused_imports)]
use crate::ui::theme::{
    border_focus, border_strong, border_subtle, fluent_pill_dropdown, paint_horizontal_gradient,
    paint_vertical_gradient, paint_vertical_gradient_3, shadow_popup, ANIM_FAST, ANIM_NORMAL,
    ANIM_SLIDE_FADE, COLOR_ACCENT, COLOR_ACCENT_HOVER, COLOR_BG_APP, COLOR_BG_ELEVATED,
    COLOR_DANGER, COLOR_SUCCESS, COLOR_TEXT_MUTED, COLOR_TEXT_PRIMARY, COLOR_TEXT_SECONDARY,
    FONT_BADGE, FONT_BODY, FONT_CARD_TITLE, FONT_META, FONT_SECTION, GLASS_BORDER,
    GLASS_BORDER_BRIGHT, GLASS_PANEL_FILL, GLASS_PILL_ACTIVE, GLASS_PILL_FILL, GLASS_SHELL_FILL,
    RADIUS_MD, RADIUS_XL, SKY_AMBIENT_BOT, SKY_AMBIENT_MID, SKY_AMBIENT_TOP, SPACE_SM,
    WHITE_CTA_BG, WHITE_CTA_FG, WHITE_CTA_HOVER,
};
use crate::updater::{ReleaseInfo, UpdateManager, UpdateState, CURRENT_VERSION, RELEASES_PAGE_URL};
#[allow(unused_imports)]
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
    Favorites,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SizeFilter {
    #[default]
    All,
    Under500Mb,
    Mid500MbTo2Gb,
    Over2Gb,
}

impl SizeFilter {
    fn label(self) -> &'static str {
        match self {
            SizeFilter::All => "Tất cả",
            SizeFilter::Under500Mb => "< 500 MB",
            SizeFilter::Mid500MbTo2Gb => "500 MB – 2 GB",
            SizeFilter::Over2Gb => "> 2 GB",
        }
    }

    fn matches(self, bytes: u64) -> bool {
        const MB500: u64 = 500 * 1024 * 1024;
        const GB2: u64 = 2 * 1024 * 1024 * 1024;
        match self {
            SizeFilter::All => true,
            SizeFilter::Under500Mb => bytes < MB500,
            SizeFilter::Mid500MbTo2Gb => (MB500..=GB2).contains(&bytes),
            SizeFilter::Over2Gb => bytes > GB2,
        }
    }
}

pub struct LibraryViewState {
    pub search_query: String,
    pub filter: LibraryFilter,
    pub sort: LibrarySort,
    pub view_mode: LibraryViewMode,
    pub selected_group: Option<String>,
    pub format_filter: Option<String>,
    pub resolution_filter: Option<String>,
    pub size_filter: SizeFilter,
    pub filter_popover_open: bool,
    pub group_by_series: bool,
    pub active_series_key: Option<String>,
    pub active_series_season: Option<String>,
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
            format_filter: None,
            resolution_filter: None,
            size_filter: SizeFilter::All,
            filter_popover_open: false,
            group_by_series: true,
            active_series_key: None,
            active_series_season: None,
            slide_index: 0,
            prev_slide_index: None,
            slide_changed_at: now - Duration::from_secs(2),
            slide_started_at: now,
        }
    }
}

impl LibraryViewState {
    pub fn active_advanced_filter_count(&self) -> usize {
        let mut n = 0;
        if self.format_filter.is_some() {
            n += 1;
        }
        if self.resolution_filter.is_some() {
            n += 1;
        }
        if self.size_filter != SizeFilter::All {
            n += 1;
        }
        n
    }

    pub fn clear_advanced_filters(&mut self) {
        self.format_filter = None;
        self.resolution_filter = None;
        self.size_filter = SizeFilter::All;
    }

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
    ToggleFavorite(PathBuf),
    RenameVideo(PathBuf),
    RemoveFromLibrary(PathBuf),
    DeleteVideo(PathBuf),
    OpenFileLocation(PathBuf),
    ShowProperties(PathBuf),
    OpenSettingsModal,
    OpenScreenshotsFolder,
    RunHousekeeperNow,
    ClearSegmentsCache,
    ToggleAutoDetectSegments(bool),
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
    backdrop_texture: Option<&TextureHandle>,
    saved_folders: &[PathBuf],
    library_items: &[LibraryVideoItem],
    history: &HistoryService,
    favorites: &HashSet<String>,
    thumb_textures: &HashMap<String, TextureHandle>,
    recent_items: &[(PathBuf, WatchProgress)],
    updater: &UpdateManager,
    is_hovering_drop: bool,
    storage_warning: Option<&str>,
) -> Option<LandingAction> {
    let full_rect = ui.max_rect();
    let featured = build_featured_slides(library_items, history, thumb_textures, 6);
    if !featured.is_empty() && state.slide_index >= featured.len() {
        state.slide_index = 0;
    }

    // Paint luminous sky-glass ambient backdrop across the full viewport
    let active_thumb = featured
        .get(state.slide_index)
        .and_then(|it| thumb_textures.get(&it.norm_key));
    paint_luminous_ambient_backdrop(ui, full_rect, backdrop_texture.or(active_thumb));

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
    let show_left_rail = full_rect.width() >= 900.0;
    let show_left_col = full_rect.width() >= 1020.0 && state.search_query.trim().is_empty();

    let outer_pad = if full_rect.width() >= 1000.0 { 16.0 } else { 10.0 };
    let rail_w = if show_left_rail { 46.0 } else { 0.0 };
    let rail_gap = if show_left_rail { 12.0 } else { 0.0 };

    // 1. FLOATING VISIONOS LEFT NAVIGATION RAIL
    if show_left_rail {
        let rail_h = 274.0_f32;
        let rail_rect = Rect::from_min_size(
            pos2(
                full_rect.left() + outer_pad,
                (full_rect.center().y - rail_h * 0.5).max(full_rect.top() + 56.0),
            ),
            vec2(rail_w, rail_h),
        );
        let p = ui.painter();
        p.rect_filled(rail_rect, CornerRadius::same(23), GLASS_SHELL_FILL);
        p.rect_stroke(
            rail_rect,
            CornerRadius::same(23),
            Stroke::new(0.75_f32, GLASS_BORDER),
            StrokeKind::Inside,
        );

        let mut rail_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rail_rect.shrink2(vec2(5.0, 12.0)))
                .layout(Layout::top_down(Align::Center)),
        );
        rail_ui.spacing_mut().item_spacing.y = 8.0;

        if rail_icon_btn(&mut rail_ui, Icon::Home, true, false, "Trang chủ Thư viện") {
            state.search_query.clear();
            state.filter = LibraryFilter::All;
            state.selected_group = None;
            state.active_series_key = None;
            state.active_series_season = None;
        }
        if rail_icon_btn(
            &mut rail_ui,
            Icon::FolderOpen,
            false,
            false,
            "Thêm thư mục phim (Ctrl+O)",
        ) {
            action = Some(LandingAction::OpenFolder);
        }
        if rail_icon_btn(
            &mut rail_ui,
            Icon::Film,
            false,
            false,
            "Mở tệp video lẻ (Phím O)",
        ) {
            action = Some(LandingAction::OpenFile);
        }
        if rail_icon_btn(&mut rail_ui, Icon::ArrowPath, false, false, "Quét lại thư viện") {
            action = Some(LandingAction::RefreshLibrary);
        }
        let has_upd = updater.has_available_update().is_some();
        let upd_tip = if let Some(rel) = updater.has_available_update() {
            format!("Có bản mới {} — bấm để cập nhật", rel.version_label)
        } else {
            format!("Kiểm tra cập nhật (v{CURRENT_VERSION})")
        };
        if rail_icon_btn(
            &mut rail_ui,
            if has_upd {
                Icon::Sparkles
            } else {
                Icon::ArrowDownTray
            },
            false,
            has_upd,
            &upd_tip,
        ) {
            action = Some(LandingAction::OpenUpdateModal);
        }
        if rail_icon_btn(
            &mut rail_ui,
            Icon::InformationCircle,
            false,
            false,
            "Cài đặt, Bộ nhớ & Phím tắt (F1)",
        ) {
            action = Some(LandingAction::OpenSettingsModal);
        }
    }

    // 2. MAIN FROSTED GLASS SHELL
    let shell_rect = Rect::from_min_max(
        pos2(
            full_rect.left() + outer_pad + rail_w + rail_gap,
            full_rect.top() + outer_pad,
        ),
        pos2(full_rect.right() - outer_pad, full_rect.bottom() - outer_pad),
    );
    {
        let p = ui.painter();
        p.rect_filled(shell_rect, CornerRadius::same(22), GLASS_SHELL_FILL);
        p.rect_stroke(
            shell_rect,
            CornerRadius::same(22),
            Stroke::new(0.75_f32, GLASS_BORDER),
            StrokeKind::Inside,
        );
    }

    let mut shell_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(shell_rect.shrink2(vec2(18.0, 14.0)))
            .layout(Layout::top_down(Align::Min)),
    );
    shell_ui.spacing_mut().item_spacing = vec2(12.0, 12.0);

    // ---------------- TOP GLASS HEADER BAR (Responsive: collapses tabs & actions into dropdowns when narrow) ----------------
    let header_w = shell_ui.available_width();
    let compact_tabs = header_w < 1040.0;
    shell_ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;

        // Left: Pill Search Input (VisionOS style)
        let search_w = (header_w * 0.24).clamp(158.0, 240.0);
        let search_id = Id::new("fmp_lib_search_input");
        let search_focused = ctx.memory(|m| m.has_focus(search_id));
        Frame::NONE
            .fill(if search_focused {
                Color32::from_rgb(0x20, 0x20, 0x24)
            } else {
                Color32::from_rgb(0x19, 0x19, 0x1C)
            })
            .stroke(Stroke::new(
                0.75_f32,
                if search_focused {
                    border_focus()
                } else {
                    GLASS_BORDER
                },
            ))
            .corner_radius(CornerRadius::same(17))
            .inner_margin(egui::Margin::symmetric(12, 6))
            .show(ui, |ui| {
                ui.set_width(search_w);
                ui.horizontal(|ui| {
                    ui.add(Icon::MagnifyingGlass.image(
                        15.0,
                        if search_focused {
                            Color32::WHITE
                        } else {
                            COLOR_TEXT_SECONDARY
                        },
                    ));
                    let has_q = !state.search_query.is_empty();
                    let edit_w = (search_w - if has_q { 44.0 } else { 24.0 }).max(60.0);
                    ui.add(
                        TextEdit::singleline(&mut state.search_query)
                            .id(search_id)
                            .hint_text("Tìm kiếm phim...")
                            .frame(false)
                            .desired_width(edit_w)
                            .font(FontId::proportional(FONT_BODY)),
                    );
                    if has_q
                        && ui
                            .add(
                                egui::Button::image(Icon::XMark.image(13.0, Color32::WHITE))
                                    .frame(false),
                            )
                            .on_hover_text("Xóa từ khóa tìm kiếm")
                            .clicked()
                    {
                        state.search_query.clear();
                    }
                });
            });

        ui.add_space(4.0);

        // Center: Luminous Filter Tabs (or sleek Pill Dropdown when window is narrow)
        let filter_items = [
            (LibraryFilter::All, "Tất cả"),
            (LibraryFilter::Favorites, "Yêu thích"),
            (LibraryFilter::InProgress, "Đang xem"),
            (LibraryFilter::Unwatched, "Chưa xem"),
            (LibraryFilter::Watched, "Đã xem"),
        ];
        if compact_tabs {
            let cur_idx = filter_items
                .iter()
                .position(|(f, _)| *f == state.filter)
                .unwrap_or(0);
            let cur_lbl = filter_items[cur_idx].1;
            let opts: Vec<String> = filter_items.iter().map(|(_, l)| (*l).to_string()).collect();
            if let Some(chosen) = fluent_pill_dropdown(
                ui,
                "fmp_nav_filter_dd",
                None,
                cur_lbl,
                122.0,
                32.0,
                &opts,
                Some(cur_idx),
            ) {
                if let Some((f, _)) = filter_items.get(chosen) {
                    state.filter = *f;
                }
            }
        } else {
            for (f, label) in filter_items {
                if glass_nav_tab(ui, label, state.filter == f) {
                    state.filter = f;
                }
            }
        }

        // Right: Primary Action Pills & Responsive Overflow Menu (never overlaps center tabs!)
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;

            if !show_left_rail {
                // Compact overflow menu button (`☰`) holding Open File, Refresh, Settings & Update
                let menu_id = Id::new("fmp_header_overflow_open");
                let menu_open = ui
                    .ctx()
                    .memory(|m| m.data.get_temp::<bool>(menu_id).unwrap_or(false));
                let has_upd = updater.has_available_update().is_some();
                let (m_rect, m_resp) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
                if m_resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                let m_bg = if menu_open {
                    Color32::from_rgba_unmultiplied(0, 120, 212, 52)
                } else if m_resp.hovered() {
                    Color32::from_rgb(0x22, 0x22, 0x26)
                } else {
                    Color32::from_rgb(0x18, 0x18, 0x1B)
                };
                ui.painter().circle_filled(m_rect.center(), 16.0, m_bg);
                ui.painter().circle_stroke(
                    m_rect.center(),
                    15.6,
                    Stroke::new(
                        0.75_f32,
                        if menu_open { border_focus() } else { GLASS_BORDER },
                    ),
                );
                Icon::Bars3.paint(ui, m_rect.center(), 16.0, Color32::WHITE);
                if has_upd {
                    ui.painter().circle_filled(
                        pos2(m_rect.right() - 5.0, m_rect.top() + 5.0),
                        4.0,
                        Color32::from_rgb(0x28, 0xD8, 0x7A),
                    );
                }
                let mut next_open = menu_open;
                if m_resp
                    .on_hover_text("Menu (Mở tệp, Quét lại, Cài đặt, Cập nhật)")
                    .clicked()
                {
                    next_open = !menu_open;
                }
                if next_open {
                    let pop_w = 216.0_f32;
                    let screen = ui.ctx().screen_rect();
                    let pop_x = (m_rect.right() - pop_w)
                        .clamp(screen.left() + 8.0, (screen.right() - pop_w - 8.0).max(8.0));
                    let pop_y = m_rect.bottom() + 6.0;
                    let mut close_now = false;
                    let area_resp = egui::Area::new(Id::new("fmp_header_overflow_popup"))
                        .order(Order::Foreground)
                        .fixed_pos(pos2(pop_x, pop_y))
                        .show(ui.ctx(), |ui| {
                            Frame::NONE
                                .fill(Color32::from_rgb(0x17, 0x17, 0x1A))
                                .stroke(Stroke::new(0.75_f32, border_strong()))
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(egui::Margin::same(6))
                                .shadow(shadow_popup())
                                .show(ui, |ui| {
                                    ui.set_width(pop_w - 12.0);
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    let upd_lbl = if let Some(rel) = updater.has_available_update() {
                                        format!("Cập nhật {} (Mới)", rel.version_label)
                                    } else {
                                        format!("Kiểm tra cập nhật (v{CURRENT_VERSION})")
                                    };
                                    let items = [
                                        (Icon::Film, "Mở tệp video lẻ (O)", LandingAction::OpenFile),
                                        (Icon::ArrowPath, "Quét lại thư viện", LandingAction::RefreshLibrary),
                                        (
                                            Icon::InformationCircle,
                                            "Cài đặt & Phím tắt (F1)",
                                            LandingAction::OpenSettingsModal,
                                        ),
                                        (
                                            if has_upd { Icon::Sparkles } else { Icon::ArrowDownTray },
                                            upd_lbl.as_str(),
                                            LandingAction::OpenUpdateModal,
                                        ),
                                    ];
                                    for (ic, lbl, act) in items {
                                        let (r_it, it_resp) = ui.allocate_exact_size(
                                            vec2(ui.available_width(), 30.0),
                                            Sense::click(),
                                        );
                                        if it_resp.hovered() {
                                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                            ui.painter().rect_filled(
                                                r_it,
                                                CornerRadius::same(7),
                                                Color32::from_rgba_unmultiplied(255, 255, 255, 18),
                                            );
                                        }
                                        ic.paint(
                                            ui,
                                            pos2(r_it.left() + 14.0, r_it.center().y),
                                            14.5,
                                            COLOR_TEXT_PRIMARY,
                                        );
                                        ui.painter().text(
                                            pos2(r_it.left() + 30.0, r_it.center().y),
                                            Align2::LEFT_CENTER,
                                            lbl,
                                            FontId::proportional(12.0),
                                            COLOR_TEXT_PRIMARY,
                                        );
                                        if it_resp.clicked() {
                                            action = Some(act);
                                            close_now = true;
                                        }
                                    }
                                });
                        });
                    let clicked_outside = ui.input(|i| i.pointer.any_pressed())
                        && ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| {
                            !area_resp.response.rect.contains(p) && !m_rect.contains(p)
                        });
                    if close_now
                        || clicked_outside
                        || ui.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        next_open = false;
                    }
                }
                ui.ctx().memory_mut(|m| m.data.insert_temp(menu_id, next_open));
            } else if let Some(rel) = updater.has_available_update() {
                if icon_text_button(
                    ui,
                    Icon::Sparkles,
                    &format!("Cập nhật {}", rel.version_label),
                    vec2(124.0, 32.0),
                    IconButtonStyle {
                        font_px: 12.0,
                        icon_px: 15.0,
                        radius: 16,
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
                let badge_resp = glass_pill_btn(
                    ui,
                    Some(Icon::ArrowDownTray),
                    &format!("v{CURRENT_VERSION}"),
                    false,
                    &format!("Kiểm tra cập nhật (hiện tại v{CURRENT_VERSION})"),
                );
                if badge_resp {
                    action = Some(LandingAction::OpenUpdateModal);
                }
            }

            if icon_text_button(
                ui,
                Icon::Plus,
                "Thêm thư mục",
                vec2(124.0, 32.0),
                IconButtonStyle {
                    font_px: 12.5,
                    icon_px: 15.0,
                    radius: 16,
                    ..IconButtonStyle::accent(COLOR_ACCENT, COLOR_ACCENT_HOVER)
                },
            )
            .on_hover_text("Thêm thư mục phim vào thư viện (Ctrl+O)")
            .clicked()
            {
                action = Some(LandingAction::OpenFolder);
            }
        });
    });

    if let Some(warn) = storage_warning {
        Frame::NONE
            .fill(Color32::from_rgba_unmultiplied(90, 48, 16, 190))
            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0xF5, 0xA6, 0x42)))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(egui::Margin::symmetric(12, 7))
            .show(&mut shell_ui, |ui| {
                ui.horizontal(|ui| {
                    let warn_col = Color32::from_rgb(0xFF, 0xE2, 0xB8);
                    ui.add(Icon::ExclamationTriangle.image(15.0, warn_col));
                    ui.add(egui::Label::new(RichText::new(warn).size(12.0).color(warn_col)).wrap());
                });
            });
    }

    if is_hovering_drop {
        Frame::NONE
            .fill(Color32::from_rgba_unmultiplied(0, 120, 212, 85))
            .stroke(Stroke::new(1.5_f32, Color32::WHITE))
            .corner_radius(CornerRadius::same(14))
            .inner_margin(egui::Margin::symmetric(14, 10))
            .show(&mut shell_ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add(Icon::FolderOpen.image(18.0, Color32::WHITE));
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

    // Prepare filtered & sorted list
    let q_lower = state.search_query.trim().to_ascii_lowercase();
    let mut visible: Vec<&LibraryVideoItem> = library_items
        .iter()
        .filter(|it| {
            if let Some(ref g) = state.selected_group {
                if &it.group_name != g {
                    return false;
                }
            }
            if let Some(ref fmt) = state.format_filter {
                if !it.format_label.eq_ignore_ascii_case(fmt) {
                    return false;
                }
            }
            if let Some(ref res) = state.resolution_filter {
                if it.resolution.as_deref() != Some(res.as_str()) {
                    return false;
                }
            }
            if !state.size_filter.matches(it.file_size) {
                return false;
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
                LibraryFilter::Favorites => favorites.contains(&it.norm_key),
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

    // ---------------- MAIN 2-COLUMN BODY (Left Spotlight/Continue + Right Hero & Grid) ----------------
    let body_rect = shell_ui.available_rect_before_wrap();
    let left_col_w = if show_left_col { 238.0_f32 } else { 0.0 };
    let col_gap = if show_left_col { 16.0_f32 } else { 0.0 };

    // Left Glass Column ("Mới thêm" + "Tiếp tục xem")
    if show_left_col {
        let left_rect = Rect::from_min_max(
            body_rect.min,
            pos2(body_rect.left() + left_col_w, body_rect.bottom()),
        );
        let mut left_ui = shell_ui.new_child(
            egui::UiBuilder::new()
                .max_rect(left_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        left_ui.spacing_mut().item_spacing.y = 12.0;

        ScrollArea::vertical()
            .id_salt("fmp_left_col_scroll")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .auto_shrink([false, false])
            .show(&mut left_ui, |ui| {
                ui.spacing_mut().item_spacing.y = 12.0;

                // Top: "Mới thêm" (New Trailer style cards)
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.add(Icon::Sparkles.image(15.0, Color32::from_rgb(0xFF, 0xD2, 0x62)));
                    ui.label(
                        RichText::new("Mới thêm")
                            .size(13.5)
                            .strong()
                            .color(Color32::WHITE),
                    );
                });

                let mut newest: Vec<&LibraryVideoItem> = library_items.iter().collect();
                newest.sort_by(|a, b| {
                    b.modified_ts
                        .partial_cmp(&a.modified_ts)
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
                for item in newest.iter().take(2) {
                    if let Some(act) = render_left_spotlight_card(
                        ui,
                        &ctx,
                        item,
                        left_col_w - 8.0,
                        thumb_textures.get(&item.norm_key),
                        favorites.contains(&item.norm_key),
                    ) {
                        action = Some(act);
                    }
                }

                // Bottom: "Tiếp tục xem" (Continue watching frosted panel)
                let mut cw_list: Vec<&LibraryVideoItem> = library_items
                    .iter()
                    .filter(|it| {
                        let pct = history.get_pct(&it.path);
                        pct > 1.0 && pct < 90.0
                    })
                    .collect();
                cw_list.sort_by(|a, b| {
                    let ta = history.get(&a.path).map(|p| p.updated_at).unwrap_or(0.0);
                    let tb = history.get(&b.path).map(|p| p.updated_at).unwrap_or(0.0);
                    tb.partial_cmp(&ta).unwrap_or(std::cmp::Ordering::Equal)
                });

                if !cw_list.is_empty() {
                    ui.add_space(2.0);
                    Frame::NONE
                        .fill(Color32::from_rgb(0x18, 0x18, 0x1B))
                        .stroke(Stroke::new(0.75_f32, GLASS_BORDER))
                        .corner_radius(CornerRadius::same(16))
                        .inner_margin(egui::Margin::same(12))
                        .show(ui, |ui| {
                            ui.set_width((left_col_w - 32.0).max(160.0));
                            ui.spacing_mut().item_spacing.y = 8.0;
                            ui.label(
                                RichText::new("Tiếp tục xem")
                                    .size(13.0)
                                    .strong()
                                    .color(Color32::WHITE),
                            );
                            for item in cw_list.iter().take(4) {
                                if let Some(act) = render_left_continue_row(
                                    ui,
                                    &ctx,
                                    item,
                                    history.get_pct(&item.path),
                                    thumb_textures.get(&item.norm_key),
                                    favorites.contains(&item.norm_key),
                                ) {
                                    action = Some(act);
                                }
                            }
                        });
                }
            });
    }

    // Right Main Scrollable Content (Hero Slideshow + Toolbar + Library Cards)
    let right_rect = Rect::from_min_max(
        pos2(body_rect.left() + left_col_w + col_gap, body_rect.top()),
        body_rect.max,
    );
    let mut right_ui = shell_ui.new_child(
        egui::UiBuilder::new()
            .max_rect(right_rect)
            .layout(Layout::top_down(Align::Min)),
    );

    ScrollArea::vertical()
        .id_salt("fmp_right_main_scroll")
        .auto_shrink([false, false])
        .show(&mut right_ui, |ui| {
            ui.spacing_mut().item_spacing.y = 14.0;

            // Hero Slideshow Banner
            if !featured.is_empty() && state.search_query.trim().is_empty() {
                if let Some(act) =
                    render_hero_slideshow(ui, state, &featured, history, thumb_textures)
                {
                    action = Some(act);
                }
            }

            // Section Header + Sort + Folder Filter + Grid/List Toggle + Count
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                ui.label(
                    RichText::new("Thư viện phim")
                        .size(15.0)
                        .strong()
                        .color(Color32::WHITE),
                );
                let count_txt = if visible.len() == library_items.len() {
                    format!("({} phim)", visible.len())
                } else {
                    format!("({} / {} phim)", visible.len(), library_items.len())
                };
                ui.label(
                    RichText::new(count_txt)
                        .size(12.0)
                        .color(COLOR_TEXT_MUTED),
                );

                // Folder group pill dropdown when > 1 group
                let mut groups: Vec<String> = Vec::new();
                for it in library_items {
                    if !groups.contains(&it.group_name) {
                        groups.push(it.group_name.clone());
                    }
                }
                if groups.len() > 1 {
                    let mut group_opts = Vec::with_capacity(groups.len() + 1);
                    group_opts.push("Tất cả thư mục".to_string());
                    group_opts.extend(groups.iter().cloned());
                    let cur_grp_idx = state
                        .selected_group
                        .as_deref()
                        .and_then(|sel| groups.iter().position(|g| g == sel).map(|i| i + 1))
                        .unwrap_or(0);
                    let cur_grp_lbl = state
                        .selected_group
                        .as_deref()
                        .unwrap_or("Tất cả thư mục");
                    if let Some(chosen_idx) = fluent_pill_dropdown(
                        ui,
                        "fmp_lib_group_filter_dd",
                        Some(Icon::Folder),
                        cur_grp_lbl,
                        152.0,
                        28.0,
                        &group_opts,
                        Some(cur_grp_idx),
                    ) {
                        state.selected_group = if chosen_idx == 0 {
                            None
                        } else {
                            groups.get(chosen_idx - 1).cloned()
                        };
                    }
                }

                // Sort pill selector
                let sort_variants = [
                    (LibrarySort::NameAsc, "Tên A–Z", "Tên A–Z"),
                    (LibrarySort::FileSizeDesc, "Dung lượng", "Dung lượng (lớn nhất)"),
                    (LibrarySort::DurationDesc, "Thời lượng", "Thời lượng (dài nhất)"),
                    (LibrarySort::DateAddedDesc, "Ngày thêm", "Ngày thêm (mới nhất)"),
                    (LibrarySort::LastModifiedDesc, "Ngày sửa đổi", "Ngày sửa đổi"),
                    (LibrarySort::RecentlyWatched, "Xem gần đây", "Xem gần đây"),
                ];
                let cur_sort_idx = sort_variants
                    .iter()
                    .position(|(v, _, _)| *v == state.sort)
                    .unwrap_or(0);
                let sort_short = sort_variants[cur_sort_idx].1;
                let sort_opts: Vec<String> = sort_variants
                    .iter()
                    .map(|(_, _, full)| (*full).to_string())
                    .collect();
                if let Some(chosen_sort) = fluent_pill_dropdown(
                    ui,
                    "fmp_lib_sort_dd",
                    None,
                    &format!("Sắp xếp: {sort_short}"),
                    162.0,
                    28.0,
                    &sort_opts,
                    Some(cur_sort_idx),
                ) {
                    if let Some((v, _, _)) = sort_variants.get(chosen_sort) {
                        state.sort = *v;
                    }
                }

                // Compact Advanced Filter Popover Button
                let adv_count = state.active_advanced_filter_count();
                let filter_lbl = if adv_count > 0 {
                    format!("Bộ lọc ({adv_count})")
                } else {
                    "Bộ lọc".to_string()
                };
                let filter_btn_resp = icon_text_button(
                    ui,
                    Icon::BarsArrowDown,
                    &filter_lbl,
                    vec2(if adv_count > 0 { 98.0 } else { 80.0 }, 28.0),
                    IconButtonStyle {
                        fill: if adv_count > 0 || state.filter_popover_open {
                            Color32::from_rgba_unmultiplied(0, 120, 212, 46)
                        } else {
                            Color32::from_rgb(0x18, 0x18, 0x1B)
                        },
                        hover_fill: if adv_count > 0 {
                            Color32::from_rgba_unmultiplied(0, 120, 212, 72)
                        } else {
                            Color32::from_rgb(0x22, 0x22, 0x26)
                        },
                        stroke: Stroke::new(
                            0.75_f32,
                            if adv_count > 0 || state.filter_popover_open {
                                Color32::from_rgba_unmultiplied(0, 120, 212, 155)
                            } else {
                                GLASS_BORDER
                            },
                        ),
                        fg: Color32::WHITE,
                        font_px: 12.0,
                        icon_px: 13.5,
                        radius: 14,
                    },
                )
                .on_hover_text("Lọc nâng cao theo định dạng, độ phân giải và dung lượng");
                let filter_anchor = filter_btn_resp.rect;
                if filter_btn_resp.clicked() {
                    state.filter_popover_open = !state.filter_popover_open;
                }

                if state.filter_popover_open {
                    let mut avail_formats: Vec<String> = Vec::new();
                    for it in library_items {
                        if !it.format_label.is_empty() && !avail_formats.contains(&it.format_label) {
                            avail_formats.push(it.format_label.clone());
                        }
                    }
                    avail_formats.sort();

                    let screen = ui.ctx().screen_rect();
                    let pop_w = 276.0_f32;
                    let pop_x = filter_anchor
                        .left()
                        .clamp(screen.left() + 12.0, (screen.right() - pop_w - 12.0).max(12.0));
                    let pop_y = (filter_anchor.bottom() + 6.0).min(screen.bottom() - 260.0);
                    let mut close_pop = false;

                    let area_resp = egui::Area::new(Id::new("fmp_adv_filter_popover"))
                        .order(Order::Foreground)
                        .fixed_pos(pos2(pop_x, pop_y))
                        .show(ui.ctx(), |ui| {
                            Frame::NONE
                                .fill(Color32::from_rgb(0x16, 0x16, 0x19))
                                .stroke(Stroke::new(0.75_f32, GLASS_BORDER_BRIGHT))
                                .corner_radius(CornerRadius::same(14))
                                .inner_margin(egui::Margin::same(14))
                                .shadow(shadow_popup())
                                .show(ui, |ui| {
                                    ui.set_width(pop_w - 28.0);
                                    ui.spacing_mut().item_spacing = vec2(6.0, 9.0);

                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new("Bộ lọc nâng cao")
                                                .size(13.0)
                                                .strong()
                                                .color(Color32::WHITE),
                                        );
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            if ui
                                                .add(
                                                    egui::Button::image(
                                                        Icon::XMark.image(13.0, COLOR_TEXT_SECONDARY),
                                                    )
                                                    .frame(false),
                                                )
                                                .clicked()
                                            {
                                                close_pop = true;
                                            }
                                            if adv_count > 0
                                                && ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new("Đặt lại")
                                                                .size(11.5)
                                                                .color(COLOR_ACCENT),
                                                        )
                                                        .frame(false),
                                                    )
                                                    .clicked()
                                            {
                                                state.clear_advanced_filters();
                                            }
                                        });
                                    });

                                    // Format filter chips
                                    if !avail_formats.is_empty() {
                                        ui.label(
                                            RichText::new("Định dạng")
                                                .size(11.0)
                                                .color(COLOR_TEXT_MUTED),
                                        );
                                        ui.horizontal_wrapped(|ui| {
                                            if filter_chip(ui, "Tất cả", state.format_filter.is_none()) {
                                                state.format_filter = None;
                                            }
                                            for fmt in &avail_formats {
                                                let sel = state.format_filter.as_deref() == Some(fmt.as_str());
                                                if filter_chip(ui, fmt, sel) {
                                                    state.format_filter = if sel { None } else { Some(fmt.clone()) };
                                                }
                                            }
                                        });
                                    }

                                    // Resolution filter chips
                                    ui.label(
                                        RichText::new("Độ phân giải")
                                            .size(11.0)
                                            .color(COLOR_TEXT_MUTED),
                                    );
                                    ui.horizontal_wrapped(|ui| {
                                        if filter_chip(ui, "Tất cả", state.resolution_filter.is_none()) {
                                            state.resolution_filter = None;
                                        }
                                        for res in ["4K", "1080p", "720p", "SD"] {
                                            let sel = state.resolution_filter.as_deref() == Some(res);
                                            if filter_chip(ui, res, sel) {
                                                state.resolution_filter = if sel { None } else { Some(res.to_string()) };
                                            }
                                        }
                                    });

                                    // File Size filter chips
                                    ui.label(
                                        RichText::new("Dung lượng")
                                            .size(11.0)
                                            .color(COLOR_TEXT_MUTED),
                                    );
                                    ui.horizontal_wrapped(|ui| {
                                        for sf in [
                                            SizeFilter::All,
                                            SizeFilter::Under500Mb,
                                            SizeFilter::Mid500MbTo2Gb,
                                            SizeFilter::Over2Gb,
                                        ] {
                                            if filter_chip(ui, sf.label(), state.size_filter == sf) {
                                                state.size_filter = sf;
                                            }
                                        }
                                    });
                                });
                        });

                    let clicked_outside = ui.input(|i| i.pointer.any_pressed())
                        && ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| {
                            !area_resp.response.rect.contains(p) && !filter_anchor.contains(p)
                        });
                    if close_pop || clicked_outside || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        state.filter_popover_open = false;
                    }
                }

                // Smart Series Grouping Toggle Pill
                if icon_text_button(
                    ui,
                    Icon::QueueList,
                    "Gom theo bộ",
                    vec2(108.0, 28.0),
                    IconButtonStyle {
                        fill: if state.group_by_series {
                            Color32::from_rgba_unmultiplied(0, 120, 212, 46)
                        } else {
                            Color32::from_rgb(0x18, 0x18, 0x1B)
                        },
                        hover_fill: if state.group_by_series {
                            Color32::from_rgba_unmultiplied(0, 120, 212, 72)
                        } else {
                            Color32::from_rgb(0x22, 0x22, 0x26)
                        },
                        stroke: Stroke::new(
                            0.75_f32,
                            if state.group_by_series {
                                Color32::from_rgba_unmultiplied(0, 120, 212, 155)
                            } else {
                                GLASS_BORDER
                            },
                        ),
                        fg: Color32::WHITE,
                        font_px: 12.0,
                        icon_px: 13.5,
                        radius: 14,
                    },
                )
                .on_hover_text("Tự động gom các tập cùng bộ phim/mùa thành 1 thẻ Series (100% offline)")
                .clicked()
                {
                    state.group_by_series = !state.group_by_series;
                    if !state.group_by_series {
                        state.active_series_key = None;
                        state.active_series_season = None;
                    }
                }

                // Grid / List segmented toggle
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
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
                });
            });

            // Saved library folders source pills
            if !saved_folders.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                    ui.label(
                        RichText::new("Nguồn:")
                            .size(FONT_META)
                            .color(COLOR_TEXT_MUTED),
                    );
                    for folder in saved_folders {
                        let short_name = folder
                            .file_name()
                            .and_then(|s| s.to_str())
                            .filter(|s| !s.is_empty())
                            .map(str::to_string)
                            .unwrap_or_else(|| folder.to_string_lossy().to_string());
                        Frame::NONE
                            .fill(GLASS_PANEL_FILL)
                            .stroke(Stroke::new(1.0_f32, GLASS_BORDER))
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(egui::Margin::symmetric(9, 3))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 5.0;
                                    ui.add(Icon::Folder.image(12.5, Color32::WHITE));
                                    ui.label(
                                        RichText::new(&short_name)
                                            .size(FONT_META)
                                            .color(Color32::WHITE),
                                    )
                                    .on_hover_text(folder.to_string_lossy().as_ref());
                                    if ui
                                        .add(
                                            egui::Button::image(
                                                Icon::XMark.image(
                                                    11.0,
                                                    Color32::from_rgba_unmultiplied(
                                                        255, 255, 255, 190,
                                                    ),
                                                ),
                                            )
                                            .frame(false),
                                        )
                                        .on_hover_text(
                                            "Gỡ thư mục khỏi thư viện (không xóa file trên đĩa)",
                                        )
                                        .clicked()
                                    {
                                        action = Some(LandingAction::RemoveLibraryFolder(
                                            folder.clone(),
                                        ));
                                    }
                                });
                            });
                    }
                });
            }

            // Responsive Media Grid or List View (with Offline Smart Series/Season Grouping)
            let use_series_mode = state.group_by_series && state.search_query.trim().is_empty();
            let (series_groups, standalone_indices) = if use_series_mode {
                group_indices_by_series(&visible, |it| {
                    parse_series_info(&it.display_name, &it.group_name)
                })
            } else {
                (Vec::new(), (0..visible.len()).collect())
            };

            // If user drilled into a Series Detail View, verify it still exists
            let active_series_opt = state.active_series_key.as_ref().and_then(|k| {
                series_groups.iter().find(|(gk, _, _)| gk == k)
            });
            if state.active_series_key.is_some() && active_series_opt.is_none() {
                state.active_series_key = None;
                state.active_series_season = None;
            }

            if visible.is_empty() {
                Frame::NONE
                    .fill(GLASS_PANEL_FILL)
                    .stroke(Stroke::new(0.75_f32, GLASS_BORDER))
                    .corner_radius(CornerRadius::same(16))
                    .inner_margin(egui::Margin::symmetric(24, 34))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.vertical_centered(|ui| {
                            ui.add(Icon::Film.image(34.0, Color32::from_rgba_unmultiplied(255, 255, 255, 160)));
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new("Không tìm thấy phim phù hợp với bộ lọc hiện tại.")
                                    .size(13.5)
                                    .strong()
                                    .color(Color32::WHITE),
                            );
                        });
                    });
            } else if let Some((_, series_title, series_eps)) = active_series_opt {
                // ---------------- SERIES DETAIL VIEW ----------------
                let mut seasons: Vec<String> = Vec::new();
                for (_, info) in series_eps {
                    if let Some(ref s) = info.season_label {
                        if !seasons.contains(s) {
                            seasons.push(s.clone());
                        }
                    }
                }
                if let Some(ref sel_s) = state.active_series_season {
                    if !seasons.contains(sel_s) {
                        state.active_series_season = None;
                    }
                }

                // Pick best resume episode (in-progress, else first unwatched, else first episode)
                let resume_item = series_eps
                    .iter()
                    .map(|(idx, _)| visible[*idx])
                    .find(|it| {
                        let p = history.get_pct(&it.path);
                        p > 1.0 && p < 90.0
                    })
                    .or_else(|| {
                        series_eps
                            .iter()
                            .map(|(idx, _)| visible[*idx])
                            .find(|it| history.get_pct(&it.path) < 90.0)
                    })
                    .or_else(|| series_eps.first().map(|(idx, _)| visible[*idx]));

                let mut back_clicked = false;
                Frame::NONE
                    .fill(Color32::from_rgb(0x15, 0x15, 0x18))
                    .stroke(Stroke::new(0.75_f32, GLASS_BORDER))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(egui::Margin::symmetric(14, 12))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(10.0, 6.0);
                            if icon_text_button(
                                ui,
                                Icon::ChevronLeft,
                                "Quay lại",
                                vec2(92.0, 30.0),
                                IconButtonStyle {
                                    fill: Color32::from_rgb(0x1E, 0x1E, 0x22),
                                    hover_fill: Color32::from_rgb(0x28, 0x28, 0x2E),
                                    stroke: Stroke::new(0.75_f32, GLASS_BORDER),
                                    fg: Color32::WHITE,
                                    font_px: 12.0,
                                    icon_px: 14.0,
                                    radius: 15,
                                },
                            )
                            .clicked()
                            {
                                back_clicked = true;
                            }

                            ui.label(
                                RichText::new(series_title)
                                    .size(16.0)
                                    .strong()
                                    .color(Color32::WHITE),
                            );
                            let sub_lbl = if seasons.len() > 1 {
                                format!("{} tập • {} mùa", series_eps.len(), seasons.len())
                            } else {
                                format!("{} tập", series_eps.len())
                            };
                            ui.label(
                                RichText::new(sub_lbl)
                                    .size(12.0)
                                    .color(COLOR_TEXT_SECONDARY),
                            );

                            if let Some(target) = resume_item {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let p = history.get_pct(&target.path);
                                    let cta = if p > 1.0 && p < 90.0 {
                                        "Tiếp tục xem"
                                    } else {
                                        "Phát từ đầu"
                                    };
                                    if icon_text_button(
                                        ui,
                                        Icon::Play,
                                        cta,
                                        vec2(124.0, 30.0),
                                        IconButtonStyle {
                                            fill: COLOR_ACCENT,
                                            hover_fill: COLOR_ACCENT_HOVER,
                                            stroke: Stroke::NONE,
                                            fg: Color32::WHITE,
                                            font_px: 12.5,
                                            icon_px: 14.0,
                                            radius: 15,
                                        },
                                    )
                                    .clicked()
                                    {
                                        action = Some(LandingAction::PlayVideo(target.path.clone()));
                                    }
                                });
                            }
                        });

                        if seasons.len() > 1 {
                            ui.add_space(6.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                                if filter_chip(ui, "Tất cả mùa", state.active_series_season.is_none()) {
                                    state.active_series_season = None;
                                }
                                for s in &seasons {
                                    let sel = state.active_series_season.as_deref() == Some(s.as_str());
                                    if filter_chip(ui, s, sel) {
                                        state.active_series_season = Some(s.clone());
                                    }
                                }
                            });
                        }
                    });

                if back_clicked {
                    state.active_series_key = None;
                    state.active_series_season = None;
                } else {
                    let filtered_eps: Vec<&LibraryVideoItem> = series_eps
                        .iter()
                        .filter(|(_, info)| {
                            state.active_series_season.as_ref().is_none_or(|sel| {
                                info.season_label.as_deref() == Some(sel.as_str())
                            })
                        })
                        .map(|(idx, _)| visible[*idx])
                        .collect();

                    match state.view_mode {
                        LibraryViewMode::Grid => {
                            let avail_w = ui.available_width().max(260.0);
                            let gap = 14.0_f32;
                            let cols = ((avail_w + gap) / 218.0).floor().clamp(2.0, 5.0) as usize;
                            let card_w =
                                ((avail_w - gap * (cols as f32 - 1.0)) / cols as f32).max(168.0);
                            for row_chunk in filtered_eps.chunks(cols) {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = gap;
                                    for item in row_chunk {
                                        if let Some(act) = render_frosted_media_card(
                                            ui,
                                            &ctx,
                                            item,
                                            card_w,
                                            history.get_pct(&item.path),
                                            thumb_textures.get(&item.norm_key),
                                            favorites.contains(&item.norm_key),
                                            "series_ep",
                                        ) {
                                            action = Some(act);
                                        }
                                    }
                                });
                            }
                        }
                        LibraryViewMode::List => {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 7.0;
                                for item in &filtered_eps {
                                    if let Some(act) = render_media_list_row(
                                        ui,
                                        &ctx,
                                        item,
                                        history.get_pct(&item.path),
                                        thumb_textures.get(&item.norm_key),
                                        favorites.contains(&item.norm_key),
                                    ) {
                                        action = Some(act);
                                    }
                                }
                            });
                        }
                    }
                }
            } else {
                // ---------------- LIBRARY GRID / LIST (Grouped Series + Standalone Movies) ----------------
                enum GridSlot<'a> {
                    Series {
                        key: &'a str,
                        title: &'a str,
                        eps: &'a [(usize, crate::library::ParsedSeriesInfo)],
                    },
                    Movie(&'a LibraryVideoItem),
                }

                let mut slots: Vec<GridSlot<'_>> = Vec::with_capacity(series_groups.len() + standalone_indices.len());
                for (key, title, eps) in &series_groups {
                    slots.push(GridSlot::Series { key, title, eps });
                }
                for &idx in &standalone_indices {
                    slots.push(GridSlot::Movie(visible[idx]));
                }

                let mut opened_series_key: Option<String> = None;

                match state.view_mode {
                    LibraryViewMode::Grid => {
                        let avail_w = ui.available_width().max(260.0);
                        let gap = 14.0_f32;
                        let cols = ((avail_w + gap) / 218.0).floor().clamp(2.0, 5.0) as usize;
                        let card_w =
                            ((avail_w - gap * (cols as f32 - 1.0)) / cols as f32).max(168.0);

                        for row_chunk in slots.chunks(cols) {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = gap;
                                for slot in row_chunk {
                                    match slot {
                                        GridSlot::Series { key, title, eps } => {
                                            let ep_items: Vec<&LibraryVideoItem> =
                                                eps.iter().map(|(i, _)| visible[*i]).collect();
                                            let mut seasons_set: Vec<&str> = Vec::new();
                                            for (_, info) in *eps {
                                                if let Some(ref s) = info.season_label {
                                                    if !seasons_set.contains(&s.as_str()) {
                                                        seasons_set.push(s.as_str());
                                                    }
                                                }
                                            }
                                            let (open_s, play_act) = render_series_card(
                                                ui,
                                                &ctx,
                                                key,
                                                title,
                                                &ep_items,
                                                seasons_set.len(),
                                                card_w,
                                                history,
                                                thumb_textures,
                                            );
                                            if open_s {
                                                opened_series_key = Some((*key).to_string());
                                            }
                                            if let Some(a) = play_act {
                                                action = Some(a);
                                            }
                                        }
                                        GridSlot::Movie(item) => {
                                            if let Some(act) = render_frosted_media_card(
                                                ui,
                                                &ctx,
                                                item,
                                                card_w,
                                                history.get_pct(&item.path),
                                                thumb_textures.get(&item.norm_key),
                                                favorites.contains(&item.norm_key),
                                                "grid",
                                            ) {
                                                action = Some(act);
                                            }
                                        }
                                    }
                                }
                            });
                        }
                    }
                    LibraryViewMode::List => {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 7.0;
                            for slot in &slots {
                                match slot {
                                    GridSlot::Series { key, title, eps } => {
                                        let ep_items: Vec<&LibraryVideoItem> =
                                            eps.iter().map(|(i, _)| visible[*i]).collect();
                                        let thumb = ep_items
                                            .iter()
                                            .find_map(|it| thumb_textures.get(&it.norm_key));
                                        let watched_cnt = ep_items
                                            .iter()
                                            .filter(|it| history.get_pct(&it.path) >= 90.0)
                                            .count();
                                        if render_series_list_row(
                                            ui,
                                            &ctx,
                                            key,
                                            title,
                                            ep_items.len(),
                                            watched_cnt,
                                            thumb,
                                        ) {
                                            opened_series_key = Some((*key).to_string());
                                        }
                                    }
                                    GridSlot::Movie(item) => {
                                        if let Some(act) = render_media_list_row(
                                            ui,
                                            &ctx,
                                            item,
                                            history.get_pct(&item.path),
                                            thumb_textures.get(&item.norm_key),
                                            favorites.contains(&item.norm_key),
                                        ) {
                                            action = Some(act);
                                        }
                                    }
                                }
                            }
                        });
                    }
                }

                if let Some(k) = opened_series_key {
                    state.active_series_key = Some(k);
                    state.active_series_season = None;
                }
            }

            ui.add_space(12.0);
        });

    action
}

/// Paints a smooth dark ambient backdrop behind the shell (zero banding via GPU mesh).
fn paint_luminous_ambient_backdrop(
    ui: &Ui,
    rect: Rect,
    backdrop_tex: Option<&TextureHandle>,
) {
    let painter = ui.painter().with_clip_rect(rect);

    paint_vertical_gradient_3(&painter, rect, SKY_AMBIENT_TOP, SKY_AMBIENT_MID, SKY_AMBIENT_BOT);

    // Softly blurred movie artwork blended subtly into the dark #0D0D0D canvas (no blue tint!)
    if let Some(tex) = backdrop_tex {
        paint_cover_image(
            &painter,
            rect,
            tex,
            1.12,
            Color32::from_rgba_unmultiplied(255, 255, 255, 38),
        );
        painter.rect_filled(
            rect,
            0.0,
            Color32::from_rgba_unmultiplied(13, 13, 15, 200),
        );
    }
}

fn rail_icon_btn(
    ui: &mut Ui,
    icon: Icon,
    active: bool,
    highlight_dot: bool,
    tooltip: &str,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let hover_t = ui
        .ctx()
        .animate_bool_with_time(Id::new(("fmp_rail_btn", tooltip)), resp.hovered(), ANIM_FAST);
    let bg = if active {
        GLASS_PILL_ACTIVE
    } else {
        lerp_color(Color32::TRANSPARENT, GLASS_PILL_FILL, hover_t)
    };
    if bg.a() > 0 {
        ui.painter().circle_filled(rect.center(), 17.0, bg);
    }
    let fg = if active || resp.hovered() {
        Color32::WHITE
    } else {
        COLOR_TEXT_SECONDARY
    };
    icon.paint(ui, rect.center(), 17.0, fg);
    if highlight_dot {
        ui.painter().circle_filled(
            pos2(rect.right() - 6.0, rect.top() + 6.0),
            4.0,
            Color32::from_rgb(0x28, 0xD8, 0x7A),
        );
    }
    resp.on_hover_text(tooltip).clicked()
}

fn glass_nav_tab(ui: &mut Ui, label: &str, active: bool) -> bool {
    let font = FontId::proportional(13.0);
    let tw = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), Color32::WHITE)
        .size()
        .x;
    let (rect, resp) = ui.allocate_exact_size(vec2(tw + 26.0, 32.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let active_t = ui
        .ctx()
        .animate_bool_with_time(Id::new(("fmp_glass_tab", label)), active, ANIM_FAST);
    let bg = lerp_color(
        if resp.hovered() {
            Color32::from_rgba_unmultiplied(255, 255, 255, 22)
        } else {
            Color32::TRANSPARENT
        },
        GLASS_PILL_ACTIVE,
        active_t,
    );
    if bg.a() > 0 {
        ui.painter().rect_filled(rect, CornerRadius::same(16), bg);
    }
    if active {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(16),
            Stroke::new(1.0_f32, GLASS_BORDER),
            StrokeKind::Inside,
        );
    }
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

fn glass_pill_btn(
    ui: &mut Ui,
    icon: Option<Icon>,
    label: &str,
    active: bool,
    tooltip: &str,
) -> bool {
    let font = FontId::proportional(12.0);
    let tw = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), Color32::WHITE)
        .size()
        .x;
    let w = tw + if icon.is_some() { 38.0 } else { 22.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 32.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let bg = if active {
        GLASS_PILL_ACTIVE
    } else if resp.hovered() {
        Color32::from_rgba_unmultiplied(255, 255, 255, 48)
    } else {
        GLASS_PILL_FILL
    };
    ui.painter().rect_filled(rect, CornerRadius::same(16), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(16),
        Stroke::new(1.0_f32, GLASS_BORDER),
        StrokeKind::Inside,
    );
    match icon {
        Some(ic) => paint_icon_with_text(ui, rect, ic, 14.0, label, font, Color32::WHITE),
        None => {
            ui.painter()
                .text(rect.center(), Align2::CENTER_CENTER, label, font, Color32::WHITE);
        }
    }
    resp.on_hover_text(tooltip).clicked()
}

/// Left column spotlight preview card (like "New Trailer" cards in the reference image).

fn view_mode_toggle_btn(ui: &mut Ui, icon: Icon, active: bool, tooltip: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(30.0, 28.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let bg = if active {
        COLOR_ACCENT
    } else if resp.hovered() {
        GLASS_PILL_ACTIVE
    } else {
        GLASS_PANEL_FILL
    };
    let fg = if active || resp.hovered() {
        Color32::WHITE
    } else {
        COLOR_TEXT_SECONDARY
    };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(RADIUS_MD), bg);
    if !active {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(RADIUS_MD),
            Stroke::new(0.75_f32, GLASS_BORDER),
            StrokeKind::Inside,
        );
    }
    icon.paint(ui, rect.center(), 15.0, fg);
    resp.on_hover_text(tooltip).clicked()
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
        let favorites = HashSet::new();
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
                    egui::CentralPanel::default()
                        .frame(Frame::NONE)
                        .show(ctx, |ui| {
                            let _ = render_library_home(
                                ui,
                                &mut st,
                                None,
                                None,
                                &saved,
                                &items,
                                &history,
                                &favorites,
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
