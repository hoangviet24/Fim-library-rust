use std::fs;
use std::path::Path;
use std::sync::Arc;

use egui::{
    pos2, vec2, Color32, Context, CornerRadius, CursorIcon, FontData, FontDefinitions, FontFamily,
    Pos2, Rect, Response, Sense, Stroke, StrokeKind, Style, Ui, Visuals,
};

use crate::ui::icons::{paint_icon_with_text, Icon};

// Fluent Dark UI Design Tokens (Cinematic Dark + Minimalist Desktop)
pub const COLOR_BG_APP: Color32 = Color32::from_rgb(0x0D, 0x0D, 0x0D);
pub const COLOR_BG_CARD: Color32 = Color32::from_rgb(0x16, 0x16, 0x16);
pub const COLOR_BG_ELEVATED: Color32 = Color32::from_rgb(0x20, 0x20, 0x20);
pub const COLOR_BG_HOVER: Color32 = Color32::from_rgb(0x25, 0x25, 0x28);
pub const COLOR_BG_INPUT: Color32 = Color32::from_rgb(0x19, 0x19, 0x1B);
pub const COLOR_BG_SELECTED_EPISODE: Color32 = Color32::from_rgb(0x18, 0x24, 0x30);

pub const COLOR_ACCENT: Color32 = Color32::from_rgb(0x00, 0x78, 0xD4);
pub const COLOR_ACCENT_HOVER: Color32 = Color32::from_rgb(0x18, 0x88, 0xE5);
pub const COLOR_ACCENT_PRESSED: Color32 = Color32::from_rgb(0x00, 0x5A, 0x9E);

pub const COLOR_TEXT_PRIMARY: Color32 = Color32::from_rgb(0xF2, 0xF2, 0xF4);
pub const COLOR_TEXT_SECONDARY: Color32 = Color32::from_rgb(0xAA, 0xAA, 0xB2);
pub const COLOR_TEXT_MUTED: Color32 = Color32::from_rgb(0x7A, 0x7A, 0x82);

pub const COLOR_SUCCESS: Color32 = Color32::from_rgb(0x10, 0x7C, 0x41);
pub const COLOR_DANGER: Color32 = Color32::from_rgb(0xC4, 0x2B, 0x1C);
pub const COLOR_DANGER_HOVER: Color32 = Color32::from_rgb(0xD8, 0x3B, 0x2B);

// Typography Scale
pub const FONT_HERO_TITLE: f32 = 21.0;
pub const FONT_SECTION: f32 = 12.5;
pub const FONT_CARD_TITLE: f32 = 13.0;
pub const FONT_BODY: f32 = 12.5;
pub const FONT_META: f32 = 11.0;
pub const FONT_BADGE: f32 = 10.5;

// Spacing & Radius Tokens
pub const SPACE_XS: f32 = 4.0;
pub const SPACE_SM: f32 = 8.0;
pub const SPACE_MD: f32 = 12.0;
pub const SPACE_LG: f32 = 16.0;
pub const SPACE_XL: f32 = 20.0;

pub const RADIUS_SM: u8 = 6;
pub const RADIUS_MD: u8 = 8;
pub const RADIUS_LG: u8 = 10;
pub const RADIUS_XL: u8 = 12;

// Animation Timings (seconds)
pub const ANIM_FAST: f32 = 0.14;
pub const ANIM_NORMAL: f32 = 0.18;
pub const ANIM_SLIDE_FADE: f32 = 0.50;

pub fn border_subtle() -> Color32 {
    Color32::from_rgba_unmultiplied(255, 255, 255, 15)
}

pub fn border_strong() -> Color32 {
    Color32::from_rgba_unmultiplied(255, 255, 255, 28)
}

pub fn border_focus() -> Color32 {
    Color32::from_rgba_unmultiplied(0, 120, 212, 165)
}

// Soft Dark Fluent Surface Tokens (preserves #0D0D0D / #161616 / #202020 / #0078D4 palette)
pub const GLASS_SHELL_FILL: Color32 = Color32::from_rgba_premultiplied(18, 18, 20, 232);
pub const GLASS_PANEL_FILL: Color32 = Color32::from_rgba_premultiplied(24, 24, 27, 215);
pub const GLASS_PILL_FILL: Color32 = Color32::from_rgba_premultiplied(14, 14, 14, 14);
pub const GLASS_PILL_ACTIVE: Color32 = Color32::from_rgba_premultiplied(28, 28, 28, 28);
pub const GLASS_BORDER: Color32 = Color32::from_rgba_premultiplied(15, 15, 15, 15);
pub const GLASS_BORDER_BRIGHT: Color32 = Color32::from_rgba_premultiplied(36, 36, 36, 36);
pub const WHITE_CTA_BG: Color32 = Color32::from_rgb(0xEA, 0xEA, 0xEE);
pub const WHITE_CTA_HOVER: Color32 = Color32::from_rgb(0xF6, 0xF6, 0xF9);
pub const WHITE_CTA_FG: Color32 = Color32::from_rgb(0x12, 0x12, 0x14);
pub const SKY_AMBIENT_TOP: Color32 = Color32::from_rgb(0x12, 0x12, 0x14);
pub const SKY_AMBIENT_MID: Color32 = Color32::from_rgb(0x0E, 0x0E, 0x10);
pub const SKY_AMBIENT_BOT: Color32 = Color32::from_rgb(0x0A, 0x0A, 0x0C);

pub fn shadow_popup() -> egui::Shadow {
    egui::Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: Color32::from_rgba_unmultiplied(0, 0, 0, 155),
    }
}

/// Configure Fluent Dark visuals and load Windows system fonts (`Segoe UI`, `Segoe UI Symbol`,
/// `Segoe UI Emoji`, `Consolas`) for full Vietnamese diacritics and media transport symbols.
pub fn configure_fluent_theme(ctx: &Context) {
    let mut fonts = FontDefinitions::default();

    let win_fonts = std::env::var_os("SystemRoot")
        .map(|r| std::path::PathBuf::from(r).join("Fonts"))
        .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows\Fonts"));

    let font_candidates = [
        ("segoe_ui", win_fonts.join("segoeui.ttf"), true),
        ("segoe_symbol", win_fonts.join("seguisym.ttf"), true),
        ("segoe_emoji", win_fonts.join("seguiemj.ttf"), true),
        ("consolas", win_fonts.join("consola.ttf"), false),
    ];

    let mut prop_inserted = 0usize;
    for (name, path, proportional) in font_candidates {
        if let Ok(bytes) = fs::read(&path) {
            fonts
                .font_data
                .insert(name.to_string(), Arc::new(FontData::from_owned(bytes)));
            if proportional {
                if let Some(vec) = fonts.families.get_mut(&FontFamily::Proportional) {
                    vec.insert(prop_inserted, name.to_string());
                    prop_inserted += 1;
                }
            } else if let Some(vec) = fonts.families.get_mut(&FontFamily::Monospace) {
                vec.insert(0, name.to_string());
            }
        }
    }

    // Append Windows CJK & full-width punctuation fallback fonts (fixes `□` tofu boxes on anime/CJK titles
    // containing `【】`, `｜`, `・`, Hiragana, Katakana, Kanji, Hangul, or Hanzi).
    let cjk_groups: &[(&str, &[&str])] = &[
        ("cjk_jp", &["YuGothM.ttc", "YuGothR.ttc", "meiryo.ttc", "msgothic.ttc"]),
        ("cjk_kr", &["malgun.ttf"]),
        ("cjk_cn", &["msyh.ttc", "simhei.ttf"]),
    ];
    for (family_key, files) in cjk_groups {
        for fname in *files {
            let p = win_fonts.join(fname);
            if let Ok(bytes) = fs::read(&p) {
                fonts
                    .font_data
                    .insert((*family_key).to_string(), Arc::new(FontData::from_owned(bytes)));
                if let Some(vec) = fonts.families.get_mut(&FontFamily::Proportional) {
                    vec.insert(prop_inserted, (*family_key).to_string());
                    prop_inserted += 1;
                }
                break;
            }
        }
    }

    ctx.set_fonts(fonts);

    let mut style: Style = (*ctx.style()).clone();
    let mut visuals = Visuals::dark();
    visuals.dark_mode = true;
    visuals.panel_fill = COLOR_BG_APP;
    visuals.window_fill = COLOR_BG_CARD;
    visuals.extreme_bg_color = COLOR_BG_INPUT;
    visuals.faint_bg_color = COLOR_BG_CARD;
    visuals.override_text_color = Some(COLOR_TEXT_PRIMARY);
    visuals.window_corner_radius = CornerRadius::same(10);
    visuals.menu_corner_radius = CornerRadius::same(8);
    visuals.window_stroke = Stroke::new(1.0_f32, border_subtle());

    visuals.widgets.noninteractive.bg_fill = COLOR_BG_CARD;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, border_subtle());
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, COLOR_TEXT_PRIMARY);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(8);

    visuals.widgets.inactive.bg_fill = Color32::from_rgba_unmultiplied(255, 255, 255, 14);
    visuals.widgets.inactive.weak_bg_fill = Color32::from_rgba_unmultiplied(255, 255, 255, 14);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, border_subtle());
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, COLOR_TEXT_PRIMARY);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(8);

    visuals.widgets.hovered.bg_fill = Color32::from_rgba_unmultiplied(255, 255, 255, 30);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgba_unmultiplied(255, 255, 255, 30);
    visuals.widgets.hovered.bg_stroke =
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 56));
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(8);

    visuals.widgets.active.bg_fill = COLOR_ACCENT_PRESSED;
    visuals.widgets.active.weak_bg_fill = COLOR_ACCENT_PRESSED;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, COLOR_ACCENT);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.active.corner_radius = CornerRadius::same(8);

    visuals.selection.bg_fill = COLOR_ACCENT;
    visuals.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);

    style.visuals = visuals;
    style.spacing.item_spacing = vec2(8.0, 6.0);
    style.spacing.button_padding = vec2(10.0, 6.0);
    style.spacing.scroll.bar_width = 7.0;
    ctx.set_style(style);
}

/// Load RGBA icon data for `eframe::ViewportBuilder::with_icon` from `assets/logo.png` or `assets/logo.ico`.
pub fn load_viewport_icon(assets_dir: &Path) -> Option<Arc<egui::IconData>> {
    for candidate in [
        assets_dir.join("logo-transparent.png"),
        assets_dir.join("logo.png"),
        assets_dir.join("logo.ico"),
    ] {
        if let Ok(img) = image::open(&candidate) {
            let rgba = img.into_rgba8();
            let (width, height) = rgba.dimensions();
            return Some(Arc::new(egui::IconData {
                rgba: rgba.into_raw(),
                width,
                height,
            }));
        }
    }
    None
}

/// Set explicit Windows `AppUserModelID` at process startup for proper Taskbar grouping.
pub fn set_process_app_user_model_id(app_id: &str) {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
        let wide: Vec<u16> = std::ffi::OsStr::new(app_id)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: `wide` is a valid null-terminated UTF-16 string.
        unsafe {
            let _ = SetCurrentProcessExplicitAppUserModelID(wide.as_ptr());
        }
    }
    #[cfg(not(windows))]
    {
        let _ = app_id;
    }
}

/// Apply Windows 11 Immersive Dark Titlebar and explicit Win32 `WM_SETICON` (`ICON_BIG` & `ICON_SMALL`).
pub fn apply_win32_window_polish(hwnd_isize: isize, ico_path: &Path) {
    #[cfg(windows)]
    {
        use std::ffi::c_void;
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Foundation::{LPARAM, WPARAM};
        use windows_sys::Win32::Graphics::Dwm::{
            DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            LoadImageW, SendMessageW, SetClassLongPtrW, GCLP_HICON, GCLP_HICONSM, ICON_BIG,
            ICON_SMALL, IMAGE_ICON, LR_LOADFROMFILE, WM_SETICON,
        };

        if hwnd_isize == 0 {
            return;
        }
        let hwnd = hwnd_isize as *mut c_void;

        // SAFETY: Valid Win32 HWND obtained from `raw-window-handle`.
        unsafe {
            let dark: i32 = 1;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                &dark as *const i32 as *const c_void,
                std::mem::size_of::<i32>() as u32,
            );

            if ico_path.is_file() {
                let wide: Vec<u16> = ico_path
                    .as_os_str()
                    .encode_wide()
                    .chain(std::iter::once(0))
                    .collect();
                let h_big = LoadImageW(
                    std::ptr::null_mut(),
                    wide.as_ptr(),
                    IMAGE_ICON,
                    32,
                    32,
                    LR_LOADFROMFILE,
                );
                let h_small = LoadImageW(
                    std::ptr::null_mut(),
                    wide.as_ptr(),
                    IMAGE_ICON,
                    16,
                    16,
                    LR_LOADFROMFILE,
                );
                if !h_big.is_null() {
                    SendMessageW(hwnd, WM_SETICON, ICON_BIG as WPARAM, h_big as LPARAM);
                    SetClassLongPtrW(hwnd, GCLP_HICON, h_big as isize);
                }
                if !h_small.is_null() {
                    SendMessageW(hwnd, WM_SETICON, ICON_SMALL as WPARAM, h_small as LPARAM);
                    SetClassLongPtrW(hwnd, GCLP_HICONSM, h_small as isize);
                }
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (hwnd_isize, ico_path);
    }
}

/// Extract Win32 `HWND` (`isize`) from an `eframe::Frame`.
pub fn extract_hwnd(frame: &eframe::Frame) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = frame.window_handle().ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

pub struct SeekSliderOutput {
    pub seek_to_pct: Option<f32>,
    pub is_dragging: bool,
    pub hover_info: Option<(f32, Pos2, f32)>, // (pct_0_to_1, pointer_pos, slider_top_y)
}

/// Sleek YouTube/Fluent-style clickable horizontal seek slider (`0.0..=1.0`)
/// with smooth hover track expansion and cursor preview highlight.
pub fn clickable_seek_slider(ui: &mut Ui, progress_0_to_1: f32, height: f32) -> SeekSliderOutput {
    clickable_seek_slider_with_chapters(ui, progress_0_to_1, height, &[])
}

/// Seek slider variant that also renders subtle vertical chapter divider ticks (`0.0..=1.0`).
pub fn clickable_seek_slider_with_chapters(
    ui: &mut Ui,
    progress_0_to_1: f32,
    height: f32,
    chapter_pcts: &[f32],
) -> SeekSliderOutput {
    let desired_w = ui.available_width().max(40.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(desired_w, height), Sense::click_and_drag());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let calc_pct = |pos: Pos2| -> f32 {
        let w = rect.width().max(1.0);
        ((pos.x - rect.left()) / w).clamp(0.0, 1.0)
    };

    let mut seek_to_pct = None;
    let is_dragging = resp.dragged() || resp.is_pointer_button_down_on();
    let mut display_pct = progress_0_to_1.clamp(0.0, 1.0);

    if let Some(ptr) = resp.interact_pointer_pos() {
        if resp.clicked() || resp.dragged() || resp.drag_stopped() {
            let p = calc_pct(ptr);
            display_pct = p;
            seek_to_pct = Some(p);
        }
    }

    let hover_info = resp
        .hover_pos()
        .map(|hp| (calc_pct(hp), hp, rect.top()));

    let active_t = ui.ctx().animate_bool_with_time(
        ui.id().with("fmp_seek_hover_t"),
        resp.hovered() || is_dragging,
        ANIM_FAST,
    );

    let painter = ui.painter();
    let groove_h = 4.0 + 2.5 * active_t;
    let groove_r = (groove_h * 0.5).ceil() as u8;
    let cy = rect.center().y;
    let groove_rect = Rect::from_min_max(
        pos2(rect.left(), cy - groove_h * 0.5),
        pos2(rect.right(), cy + groove_h * 0.5),
    );
    let groove_col = Color32::from_rgba_unmultiplied(255, 255, 255, (36.0 + 20.0 * active_t) as u8);
    painter.rect_filled(groove_rect, CornerRadius::same(groove_r), groove_col);

    // Subtle YouTube-style hover preview bar up to cursor
    if let Some((h_pct, _, _)) = hover_info {
        if h_pct > display_pct {
            let hover_x = rect.left() + rect.width() * h_pct;
            let hover_rect = Rect::from_min_max(
                pos2(rect.left(), cy - groove_h * 0.5),
                pos2(hover_x, cy + groove_h * 0.5),
            );
            painter.rect_filled(
                hover_rect,
                CornerRadius::same(groove_r),
                Color32::from_rgba_unmultiplied(255, 255, 255, 58),
            );
        }
    }

    let fill_x = rect.left() + rect.width() * display_pct;
    if display_pct > 0.0 {
        let fill_rect = Rect::from_min_max(
            pos2(rect.left(), cy - groove_h * 0.5),
            pos2(fill_x, cy + groove_h * 0.5),
        );
        painter.rect_filled(fill_rect, CornerRadius::same(groove_r), COLOR_ACCENT);
    }

    // Chapter marker notches along the seekbar groove
    for &ch_pct in chapter_pcts {
        if ch_pct > 0.005 && ch_pct < 0.995 {
            let x = rect.left() + rect.width() * ch_pct;
            painter.rect_filled(
                Rect::from_min_max(
                    pos2(x - 1.0, cy - groove_h * 0.5 - 0.5),
                    pos2(x + 1.0, cy + groove_h * 0.5 + 0.5),
                ),
                0.0,
                Color32::from_rgba_unmultiplied(13, 13, 15, 235),
            );
        }
    }

    let handle_r = 4.5 + 2.8 * active_t;
    let handle_center = pos2(fill_x.clamp(rect.left() + handle_r, rect.right() - handle_r), cy);
    if active_t > 0.05 {
        painter.circle_filled(
            handle_center,
            handle_r + 3.0 * active_t,
            Color32::from_rgba_unmultiplied(0, 120, 212, (64.0 * active_t) as u8),
        );
    }
    painter.circle_filled(handle_center, handle_r, Color32::WHITE);
    if active_t > 0.1 {
        painter.circle_stroke(
            handle_center,
            handle_r,
            Stroke::new(1.5_f32, COLOR_ACCENT),
        );
    }

    SeekSliderOutput {
        seek_to_pct,
        is_dragging,
        hover_info,
    }
}

/// GPU-interpolated horizontal linear gradient (zero banding / zero square artifacts).
pub fn paint_horizontal_gradient(
    painter: &egui::Painter,
    rect: Rect,
    left: Color32,
    right: Color32,
) {
    let mut mesh = egui::Mesh::default();
    let i0 = mesh.vertices.len() as u32;
    mesh.colored_vertex(rect.left_top(), left);
    mesh.colored_vertex(rect.right_top(), right);
    mesh.colored_vertex(rect.right_bottom(), right);
    mesh.colored_vertex(rect.left_bottom(), left);
    mesh.add_triangle(i0, i0 + 1, i0 + 2);
    mesh.add_triangle(i0, i0 + 2, i0 + 3);
    painter.add(egui::Shape::mesh(mesh));
}

/// GPU-interpolated vertical linear gradient (zero banding / zero square artifacts).
pub fn paint_vertical_gradient(
    painter: &egui::Painter,
    rect: Rect,
    top: Color32,
    bottom: Color32,
) {
    let mut mesh = egui::Mesh::default();
    let i0 = mesh.vertices.len() as u32;
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.add_triangle(i0, i0 + 1, i0 + 2);
    mesh.add_triangle(i0, i0 + 2, i0 + 3);
    painter.add(egui::Shape::mesh(mesh));
}

/// GPU-interpolated 3-stop vertical gradient (top -> mid -> bottom, zero banding).
pub fn paint_vertical_gradient_3(
    painter: &egui::Painter,
    rect: Rect,
    top: Color32,
    mid: Color32,
    bottom: Color32,
) {
    let mid_y = rect.center().y;
    let top_rect = Rect::from_min_max(rect.min, pos2(rect.right(), mid_y));
    let bot_rect = Rect::from_min_max(pos2(rect.left(), mid_y), rect.max);
    paint_vertical_gradient(painter, top_rect, top, mid);
    paint_vertical_gradient(painter, bot_rect, mid, bottom);
}

/// Sleek clickable volume slider (`0..=100`) returning `Some(new_vol)` when changed.
pub fn clickable_volume_slider(ui: &mut Ui, volume: i32, width: f32) -> Option<i32> {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 22.0), Sense::click_and_drag());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let mut changed_vol = None;
    let mut pct = (volume.clamp(0, 100) as f32) / 100.0;

    if let Some(ptr) = resp.interact_pointer_pos() {
        if resp.clicked() || resp.dragged() {
            pct = ((ptr.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0);
            changed_vol = Some((pct * 100.0).round() as i32);
        }
    }

    if resp.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 0.5 {
            let delta = if scroll > 0.0 { 5 } else { -5 };
            changed_vol = Some((volume + delta).clamp(0, 100));
        }
    }

    let painter = ui.painter();
    let cy = rect.center().y;
    let groove_rect = Rect::from_min_max(pos2(rect.left(), cy - 2.0), pos2(rect.right(), cy + 2.0));
    painter.rect_filled(
        groove_rect,
        CornerRadius::same(2),
        Color32::from_rgba_unmultiplied(255, 255, 255, 42),
    );
    let fill_x = rect.left() + rect.width() * pct;
    if pct > 0.0 {
        painter.rect_filled(
            Rect::from_min_max(pos2(rect.left(), cy - 2.0), pos2(fill_x, cy + 2.0)),
            CornerRadius::same(2),
            COLOR_ACCENT,
        );
    }
    let r = if resp.hovered() { 6.0 } else { 5.0 };
    painter.circle_filled(
        pos2(fill_x.clamp(rect.left() + r, rect.right() - r), cy),
        r,
        Color32::WHITE,
    );

    changed_vol
}

/// Ghost / borderless Heroicon button for the player bar, with optional short label (e.g. `5s`).
pub fn ghost_bar_button(
    ui: &mut Ui,
    icon: Icon,
    label: Option<&str>,
    size: egui::Vec2,
    active: bool,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let painter = ui.painter();
    let (bg, fg, stroke) = if active {
        (
            Color32::from_rgba_unmultiplied(0, 120, 212, 56),
            Color32::from_rgb(0x60, 0xB5, 0xFF),
            Some(Stroke::new(
                1.0_f32,
                Color32::from_rgba_unmultiplied(0, 120, 212, 115),
            )),
        )
    } else if resp.is_pointer_button_down_on() {
        (
            Color32::from_rgba_unmultiplied(255, 255, 255, 14),
            Color32::WHITE,
            None,
        )
    } else if resp.hovered() {
        (
            Color32::from_rgba_unmultiplied(255, 255, 255, 26),
            Color32::WHITE,
            None,
        )
    } else {
        (
            Color32::TRANSPARENT,
            Color32::from_rgb(0xD8, 0xD8, 0xD8),
            None,
        )
    };

    if bg != Color32::TRANSPARENT {
        painter.rect_filled(rect, CornerRadius::same(8), bg);
    }
    if let Some(st) = stroke {
        painter.rect_stroke(rect, CornerRadius::same(8), st, StrokeKind::Inside);
    }

    let icon_px = if label.is_some() { 16.0 } else { 18.0 };
    paint_icon_with_text(
        ui,
        rect,
        icon,
        icon_px,
        label.unwrap_or(""),
        egui::FontId::proportional(12.0),
        fg,
    );

    resp
}

/// Circular primary Play / Pause button (`#0078D4`) rendering a solid Heroicon.
pub fn circle_accent_button(
    ui: &mut Ui,
    icon: Icon,
    diameter: f32,
    icon_px: f32,
    border_alpha: u8,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(diameter, diameter), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let bg = if resp.is_pointer_button_down_on() {
        COLOR_ACCENT_PRESSED
    } else if resp.hovered() {
        COLOR_ACCENT_HOVER
    } else {
        COLOR_ACCENT
    };
    let r = diameter * 0.5;
    let painter = ui.painter();
    painter.circle_filled(rect.center(), r, bg);
    if border_alpha > 0 {
        painter.circle_stroke(
            rect.center(),
            r - 1.0,
            Stroke::new(
                1.5_f32,
                Color32::from_rgba_unmultiplied(255, 255, 255, border_alpha),
            ),
        );
    }
    icon.paint(ui, rect.center(), icon_px, Color32::WHITE);
    resp
}

/// Custom Fluent Dark pill dropdown selector (replaces clunky default rectangular `egui::ComboBox`).
/// Returns `Some(selected_index)` when the user picks an item.
pub fn fluent_pill_dropdown(
    ui: &mut Ui,
    id_salt: &str,
    icon: Option<Icon>,
    selected_text: &str,
    width: f32,
    height: f32,
    options: &[String],
    current_index: Option<usize>,
) -> Option<usize> {
    let popup_id = egui::Id::new(("fmp_pill_dd_open", id_salt));
    let is_open = ui.ctx().memory(|m| m.data.get_temp::<bool>(popup_id).unwrap_or(false));

    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let rad = (height * 0.5).round() as u8;
    let bg = if is_open {
        Color32::from_rgba_unmultiplied(0, 120, 212, 42)
    } else if resp.hovered() {
        Color32::from_rgb(0x22, 0x22, 0x26)
    } else {
        Color32::from_rgb(0x18, 0x18, 0x1B)
    };
    let border = if is_open {
        border_focus()
    } else if resp.hovered() {
        border_strong()
    } else {
        border_subtle()
    };

    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(rad), bg);
    p.rect_stroke(
        rect,
        CornerRadius::same(rad),
        Stroke::new(0.75_f32, border),
        StrokeKind::Inside,
    );

    let mut text_left = rect.left() + 11.0;
    if let Some(ic) = icon {
        ic.paint(ui, pos2(rect.left() + 15.0, rect.center().y), 13.5, COLOR_TEXT_SECONDARY);
        text_left = rect.left() + 27.0;
    }

    // Crisp vector chevron on the right
    let chev_cx = rect.right() - 13.0;
    let chev_cy = rect.center().y;
    let chev_col = if is_open || resp.hovered() {
        COLOR_TEXT_PRIMARY
    } else {
        COLOR_TEXT_SECONDARY
    };
    if is_open {
        p.line_segment(
            [pos2(chev_cx - 3.5, chev_cy + 1.5), pos2(chev_cx, chev_cy - 2.0)],
            Stroke::new(1.35_f32, chev_col),
        );
        p.line_segment(
            [pos2(chev_cx, chev_cy - 2.0), pos2(chev_cx + 3.5, chev_cy + 1.5)],
            Stroke::new(1.35_f32, chev_col),
        );
    } else {
        p.line_segment(
            [pos2(chev_cx - 3.5, chev_cy - 1.5), pos2(chev_cx, chev_cy + 2.0)],
            Stroke::new(1.35_f32, chev_col),
        );
        p.line_segment(
            [pos2(chev_cx, chev_cy + 2.0), pos2(chev_cx + 3.5, chev_cy - 1.5)],
            Stroke::new(1.35_f32, chev_col),
        );
    }

    let text_clip = Rect::from_min_max(
        pos2(text_left, rect.top() + 2.0),
        pos2((rect.right() - 24.0).max(text_left + 16.0), rect.bottom() - 2.0),
    );
    p.with_clip_rect(text_clip).text(
        pos2(text_left, rect.center().y),
        egui::Align2::LEFT_CENTER,
        selected_text,
        egui::FontId::proportional(12.0),
        COLOR_TEXT_PRIMARY,
    );

    let mut next_open = is_open;
    if resp.clicked() {
        next_open = !is_open;
    }

    let mut chosen = None;
    if next_open {
        let screen = ui.ctx().screen_rect();
        let pop_w = width.max(176.0);
        let max_pop_h = 260.0_f32;
        let pop_x = rect
            .left()
            .clamp(screen.left() + 8.0, (screen.right() - pop_w - 8.0).max(8.0));
        let pop_y = if rect.bottom() + 6.0 + 180.0 > screen.bottom() {
            (rect.top() - 6.0 - (options.len() as f32 * 30.0 + 14.0).min(max_pop_h)).max(8.0)
        } else {
            rect.bottom() + 6.0
        };

        let mut close_menu = false;
        let area_resp = egui::Area::new(egui::Id::new(("fmp_pill_dd_area", id_salt)))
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
                        egui::ScrollArea::vertical()
                            .max_height(max_pop_h)
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                for (idx, opt) in options.iter().enumerate() {
                                    let is_sel = current_index == Some(idx);
                                    let (r_item, item_resp) = ui.allocate_exact_size(
                                        vec2(ui.available_width(), 28.0),
                                        Sense::click(),
                                    );
                                    if item_resp.hovered() {
                                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                    }
                                    let row_bg = if is_sel {
                                        Color32::from_rgba_unmultiplied(0, 120, 212, 46)
                                    } else if item_resp.hovered() {
                                        Color32::from_rgba_unmultiplied(255, 255, 255, 18)
                                    } else {
                                        Color32::TRANSPARENT
                                    };
                                    if row_bg != Color32::TRANSPARENT {
                                        ui.painter()
                                            .rect_filled(r_item, CornerRadius::same(7), row_bg);
                                    }
                                    if is_sel {
                                        Icon::Check.paint(
                                            ui,
                                            pos2(r_item.right() - 14.0, r_item.center().y),
                                            13.0,
                                            COLOR_ACCENT_HOVER,
                                        );
                                    }
                                    let lbl_clip = Rect::from_min_max(
                                        pos2(r_item.left() + 10.0, r_item.top()),
                                        pos2(r_item.right() - 26.0, r_item.bottom()),
                                    );
                                    ui.painter().with_clip_rect(lbl_clip).text(
                                        pos2(r_item.left() + 10.0, r_item.center().y),
                                        egui::Align2::LEFT_CENTER,
                                        opt,
                                        egui::FontId::proportional(12.0),
                                        if is_sel {
                                            Color32::WHITE
                                        } else {
                                            COLOR_TEXT_PRIMARY
                                        },
                                    );
                                    if item_resp.clicked() {
                                        chosen = Some(idx);
                                        close_menu = true;
                                    }
                                }
                            });
                    });
            });

        let clicked_outside = ui.input(|i| i.pointer.any_pressed())
            && ui.input(|i| i.pointer.interact_pos()).is_some_and(|pt| {
                !area_resp.response.rect.contains(pt) && !rect.contains(pt)
            });
        if close_menu || clicked_outside || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            next_open = false;
        }
    }

    ui.ctx().memory_mut(|m| m.data.insert_temp(popup_id, next_open));
    chosen
}
