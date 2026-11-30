//! Unified Heroicons (https://heroicons.com, MIT License) icon set for the whole UI.
//!
//! All SVGs are embedded at compile time from `assets/icons/heroicons/{outline,solid}` (24px grid,
//! pre-colored white) and rasterized by the `egui_extras` SVG loader at the exact on-screen pixel
//! size, then tinted per call site. Transport controls use the *solid* style, everything else the
//! *outline* style, so every screen shares one consistent visual language.

use egui::{
    include_image, pos2, vec2, Color32, CornerRadius, CursorIcon, FontId, Image, ImageSource, Pos2,
    Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    // Solid (transport)
    Play,
    Pause,
    Backward,
    Forward,
    // Outline
    Home,
    Folder,
    FolderOpen,
    Film,
    SpeakerWave,
    SpeakerXMark,
    ArrowsPointingOut,
    ArrowsPointingIn,
    QueueList,
    ArrowTopRightOnSquare,
    Check,
    CheckCircle,
    ExclamationTriangle,
    Document,
    ComputerDesktop,
    Clock,
    CircleStack,
    ArrowPath,
    ChatBubble,
    ClipboardDocument,
    Tv,
    XMark,
    MagnifyingGlass,
    Plus,
    PencilSquare,
    MinusCircle,
    Trash,
    InformationCircle,
    ArrowUturnLeft,
    ArrowUturnRight,
    ArrowDownTray,
    ChevronLeft,
    ChevronRight,
    Sparkles,
    BarsArrowDown,
    Squares2x2,
    Bars3,
}

impl Icon {
    pub fn source(self) -> ImageSource<'static> {
        match self {
            Icon::Play => include_image!("../../assets/icons/heroicons/solid/play.svg"),
            Icon::Pause => include_image!("../../assets/icons/heroicons/solid/pause.svg"),
            Icon::Backward => include_image!("../../assets/icons/heroicons/solid/backward.svg"),
            Icon::Forward => include_image!("../../assets/icons/heroicons/solid/forward.svg"),
            Icon::Home => include_image!("../../assets/icons/heroicons/outline/home.svg"),
            Icon::Folder => include_image!("../../assets/icons/heroicons/outline/folder.svg"),
            Icon::FolderOpen => {
                include_image!("../../assets/icons/heroicons/outline/folder-open.svg")
            }
            Icon::Film => include_image!("../../assets/icons/heroicons/outline/film.svg"),
            Icon::SpeakerWave => {
                include_image!("../../assets/icons/heroicons/outline/speaker-wave.svg")
            }
            Icon::SpeakerXMark => {
                include_image!("../../assets/icons/heroicons/outline/speaker-x-mark.svg")
            }
            Icon::ArrowsPointingOut => {
                include_image!("../../assets/icons/heroicons/outline/arrows-pointing-out.svg")
            }
            Icon::ArrowsPointingIn => {
                include_image!("../../assets/icons/heroicons/outline/arrows-pointing-in.svg")
            }
            Icon::QueueList => include_image!("../../assets/icons/heroicons/outline/queue-list.svg"),
            Icon::ArrowTopRightOnSquare => include_image!(
                "../../assets/icons/heroicons/outline/arrow-top-right-on-square.svg"
            ),
            Icon::Check => include_image!("../../assets/icons/heroicons/outline/check.svg"),
            Icon::CheckCircle => {
                include_image!("../../assets/icons/heroicons/outline/check-circle.svg")
            }
            Icon::ExclamationTriangle => {
                include_image!("../../assets/icons/heroicons/outline/exclamation-triangle.svg")
            }
            Icon::Document => include_image!("../../assets/icons/heroicons/outline/document.svg"),
            Icon::ComputerDesktop => {
                include_image!("../../assets/icons/heroicons/outline/computer-desktop.svg")
            }
            Icon::Clock => include_image!("../../assets/icons/heroicons/outline/clock.svg"),
            Icon::CircleStack => {
                include_image!("../../assets/icons/heroicons/outline/circle-stack.svg")
            }
            Icon::ArrowPath => include_image!("../../assets/icons/heroicons/outline/arrow-path.svg"),
            Icon::ChatBubble => include_image!(
                "../../assets/icons/heroicons/outline/chat-bubble-bottom-center-text.svg"
            ),
            Icon::ClipboardDocument => {
                include_image!("../../assets/icons/heroicons/outline/clipboard-document.svg")
            }
            Icon::Tv => include_image!("../../assets/icons/heroicons/outline/tv.svg"),
            Icon::XMark => include_image!("../../assets/icons/heroicons/outline/x-mark.svg"),
            Icon::MagnifyingGlass => {
                include_image!("../../assets/icons/heroicons/outline/magnifying-glass.svg")
            }
            Icon::Plus => include_image!("../../assets/icons/heroicons/outline/plus.svg"),
            Icon::PencilSquare => {
                include_image!("../../assets/icons/heroicons/outline/pencil-square.svg")
            }
            Icon::MinusCircle => {
                include_image!("../../assets/icons/heroicons/outline/minus-circle.svg")
            }
            Icon::Trash => include_image!("../../assets/icons/heroicons/outline/trash.svg"),
            Icon::InformationCircle => {
                include_image!("../../assets/icons/heroicons/outline/information-circle.svg")
            }
            Icon::ArrowUturnLeft => {
                include_image!("../../assets/icons/heroicons/outline/arrow-uturn-left.svg")
            }
            Icon::ArrowUturnRight => {
                include_image!("../../assets/icons/heroicons/outline/arrow-uturn-right.svg")
            }
            Icon::ArrowDownTray => {
                include_image!("../../assets/icons/heroicons/outline/arrow-down-tray.svg")
            }
            Icon::ChevronLeft => {
                include_image!("../../assets/icons/heroicons/outline/chevron-left.svg")
            }
            Icon::ChevronRight => {
                include_image!("../../assets/icons/heroicons/outline/chevron-right.svg")
            }
            Icon::Sparkles => {
                include_image!("../../assets/icons/heroicons/outline/sparkles.svg")
            }
            Icon::BarsArrowDown => {
                include_image!("../../assets/icons/heroicons/outline/bars-arrow-down.svg")
            }
            Icon::Squares2x2 => {
                include_image!("../../assets/icons/heroicons/outline/squares-2x2.svg")
            }
            Icon::Bars3 => {
                include_image!("../../assets/icons/heroicons/outline/bars-3.svg")
            }
        }
    }

    /// Square `size x size` tinted image widget (use with `ui.add(...)` or `Button::image_and_text`).
    pub fn image(self, size: f32, tint: Color32) -> Image<'static> {
        Image::new(self.source())
            .fit_to_exact_size(vec2(size, size))
            .tint(tint)
    }

    /// Paint the icon centered at `center` without allocating layout space.
    pub fn paint(self, ui: &Ui, center: Pos2, size: f32, tint: Color32) {
        self.image(size, tint)
            .paint_at(ui, Rect::from_center_size(center, vec2(size, size)));
    }
}

/// Paint `icon` + optional `text` as one horizontally centered group inside `rect`.
pub fn paint_icon_with_text(
    ui: &Ui,
    rect: Rect,
    icon: Icon,
    icon_size: f32,
    text: &str,
    font: FontId,
    color: Color32,
) {
    if text.is_empty() {
        icon.paint(ui, rect.center(), icon_size, color);
        return;
    }
    let gap = (icon_size * 0.35).clamp(4.0, 8.0);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, color);
    let total_w = icon_size + gap + galley.size().x;
    let left = rect.center().x - total_w * 0.5;
    icon.paint(ui, pos2(left + icon_size * 0.5, rect.center().y), icon_size, color);
    ui.painter().galley(
        pos2(left + icon_size + gap, rect.center().y - galley.size().y * 0.5),
        galley,
        color,
    );
}

/// Paint `icon` left-aligned at `left_center`, followed by `text`; returns the text's right edge.
pub fn paint_icon_text_left(
    ui: &Ui,
    left_center: Pos2,
    icon: Icon,
    icon_size: f32,
    text: &str,
    font: FontId,
    color: Color32,
) -> f32 {
    icon.paint(
        ui,
        pos2(left_center.x + icon_size * 0.5, left_center.y),
        icon_size,
        color,
    );
    let text_x = left_center.x + icon_size + 6.0;
    let r = ui.painter().text(
        pos2(text_x, left_center.y),
        egui::Align2::LEFT_CENTER,
        text,
        font,
        color,
    );
    r.right()
}

/// Visual style for [`icon_text_button`].
#[derive(Clone, Copy)]
pub struct IconButtonStyle {
    pub fill: Color32,
    pub hover_fill: Color32,
    pub stroke: Stroke,
    pub fg: Color32,
    pub font_px: f32,
    pub icon_px: f32,
    pub radius: u8,
}

impl IconButtonStyle {
    pub fn accent(accent: Color32, accent_hover: Color32) -> Self {
        Self {
            fill: accent,
            hover_fill: accent_hover,
            stroke: Stroke::NONE,
            fg: Color32::WHITE,
            font_px: 13.0,
            icon_px: 17.0,
            radius: 8,
        }
    }

    pub fn subtle(fg: Color32, border: Color32) -> Self {
        Self {
            fill: Color32::from_rgba_unmultiplied(255, 255, 255, 14),
            hover_fill: Color32::from_rgba_unmultiplied(255, 255, 255, 30),
            stroke: Stroke::new(1.0_f32, border),
            fg,
            font_px: 12.5,
            icon_px: 16.0,
            radius: 8,
        }
    }
}

/// Button with a Heroicon + label centered as one group (`min_size` grows to fit content).
pub fn icon_text_button(
    ui: &mut Ui,
    icon: Icon,
    text: &str,
    min_size: Vec2,
    style: IconButtonStyle,
) -> Response {
    let font = FontId::proportional(style.font_px);
    let text_w = if text.is_empty() {
        0.0
    } else {
        ui.painter()
            .layout_no_wrap(text.to_owned(), font.clone(), style.fg)
            .size()
            .x
            + 7.0
    };
    let content_w = style.icon_px + text_w + 18.0;
    let size = vec2(min_size.x.max(content_w), min_size.y.max(style.icon_px + 12.0));
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.hovered() && ui.is_enabled() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let fill = if resp.hovered() && ui.is_enabled() {
        style.hover_fill
    } else {
        style.fill
    };
    let radius = CornerRadius::same(style.radius);
    ui.painter().rect_filled(rect, radius, fill);
    if style.stroke.width > 0.0 {
        ui.painter()
            .rect_stroke(rect, radius, style.stroke, StrokeKind::Inside);
    }
    paint_icon_with_text(ui, rect, icon, style.icon_px, text, font, style.fg);
    resp
}

/// Square icon-only button with subtle background (sidebar header style).
pub fn icon_square_button(
    ui: &mut Ui,
    icon: Icon,
    size: f32,
    icon_px: f32,
    fg: Color32,
    border: Color32,
) -> Response {
    icon_text_button(
        ui,
        icon,
        "",
        vec2(size, size),
        IconButtonStyle {
            icon_px,
            radius: 7,
            ..IconButtonStyle::subtle(fg, border)
        },
    )
}
