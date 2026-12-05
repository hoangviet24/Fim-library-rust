use super::hero::build_item_meta_summary;
use super::*;
pub(super) fn render_left_spotlight_card(
    ui: &mut Ui,
    ctx: &egui::Context,
    item: &LibraryVideoItem,
    card_w: f32,
    thumb: Option<&TextureHandle>,
    is_favorite: bool,
) -> Option<LandingAction> {
    let mut action = None;
    let card_h = (card_w * 9.0 / 16.0).round().clamp(108.0, 134.0);
    let (base_rect, resp) = ui.allocate_exact_size(vec2(card_w, card_h), Sense::click());
    let hovered = resp.hovered();
    if hovered {
        ctx.set_cursor_icon(CursorIcon::PointingHand);
    }
    let hover_t = ctx.animate_bool_with_time(
        Id::new(("fmp_spot_hover", &item.norm_key)),
        hovered,
        ANIM_NORMAL,
    );
    let rect = base_rect.translate(vec2(0.0, -2.0 * hover_t));

    if ui.is_rect_visible(base_rect.expand(4.0)) {
        let painter = ui.painter();
        let clip = painter.with_clip_rect(rect);
        let rad = CornerRadius::same(12);
        clip.rect_filled(rect, rad, Color32::from_rgb(0x16, 0x16, 0x18));
        if let Some(tex) = thumb {
            paint_cover_image(&clip, rect, tex, 1.0 + 0.04 * hover_t, Color32::WHITE);
        } else {
            Icon::Film.paint(ui, rect.center(), 24.0, COLOR_TEXT_MUTED);
        }

        // Smooth GPU bottom gradient scrim + circular play button (no hard strip edge)
        let scrim_r = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 56.0), rect.max);
        paint_vertical_gradient(
            &clip,
            scrim_r,
            Color32::from_rgba_unmultiplied(10, 10, 12, 0),
            Color32::from_rgba_unmultiplied(10, 10, 12, 222),
        );
        let strip_r = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 34.0), rect.max);

        let play_c = pos2(strip_r.right() - 18.0, strip_r.center().y);
        let play_bg = lerp_color(
            Color32::from_rgba_unmultiplied(24, 24, 28, 215),
            COLOR_ACCENT,
            hover_t,
        );
        clip.circle_filled(play_c, 11.0 + 1.0 * hover_t, play_bg);
        clip.circle_stroke(
            play_c,
            11.0 + 1.0 * hover_t,
            Stroke::new(0.75_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 42)),
        );
        Icon::Play.paint(ui, play_c, 10.5, Color32::WHITE);

        let title_clip = Rect::from_min_max(
            pos2(strip_r.left() + 10.0, strip_r.top() + 4.0),
            pos2(strip_r.right() - 36.0, strip_r.bottom() - 4.0),
        );
        painter.with_clip_rect(title_clip).text(
            pos2(strip_r.left() + 10.0, strip_r.center().y),
            Align2::LEFT_CENTER,
            &item.display_name,
            FontId::proportional(11.5),
            Color32::WHITE,
        );

        painter.rect_stroke(
            rect,
            rad,
            Stroke::new(
                0.75_f32,
                lerp_color(GLASS_BORDER, Color32::from_rgba_unmultiplied(0, 120, 212, 140), hover_t),
            ),
            StrokeKind::Inside,
        );
    }

    if resp.clicked() {
        action = Some(LandingAction::PlayVideo(item.path.clone()));
    }
    let resp = resp.on_hover_text(&item.display_name);
    attach_card_context_menu(resp, item, is_favorite, &mut action);
    action
}

/// Left column compact Continue Watching row (like "Continue watching" in the reference image).
pub(super) fn render_left_continue_row(
    ui: &mut Ui,
    ctx: &egui::Context,
    item: &LibraryVideoItem,
    pct: f64,
    thumb: Option<&TextureHandle>,
    is_favorite: bool,
) -> Option<LandingAction> {
    let mut action = None;
    let w = ui.available_width().max(150.0);
    let h = 48.0_f32;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let hovered = resp.hovered();
    if hovered {
        ctx.set_cursor_icon(CursorIcon::PointingHand);
    }
    let hover_t = ctx.animate_bool_with_time(
        Id::new(("fmp_cw_row", &item.norm_key)),
        hovered,
        ANIM_FAST,
    );

    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let bg = lerp_color(
            Color32::from_rgba_unmultiplied(255, 255, 255, 10),
            Color32::from_rgba_unmultiplied(255, 255, 255, 24),
            hover_t,
        );
        // Concentric geometry: outer radius 12px, padding 5px -> inner thumbnail radius 7px
        p.rect_filled(rect, CornerRadius::same(12), bg);

        let t_rect = Rect::from_min_size(pos2(rect.left() + 5.0, rect.top() + 5.0), vec2(54.0, 38.0));
        let tc = p.with_clip_rect(t_rect);
        tc.rect_filled(t_rect, CornerRadius::same(7), Color32::from_rgb(0x14, 0x14, 0x16));
        if let Some(tex) = thumb {
            paint_cover_image(&tc, t_rect, tex, 1.0 + 0.03 * hover_t, Color32::WHITE);
        } else {
            Icon::Film.paint(ui, t_rect.center(), 15.0, COLOR_TEXT_MUTED);
        }

        let play_c = pos2(rect.right() - 16.0, rect.center().y);
        p.circle_filled(
            play_c,
            10.5,
            lerp_color(Color32::from_rgba_unmultiplied(28, 28, 32, 220), COLOR_ACCENT, hover_t),
        );
        Icon::Play.paint(ui, play_c, 9.5, Color32::WHITE);

        let tx_l = t_rect.right() + 8.0;
        let tx_r = (rect.right() - 32.0).max(tx_l + 30.0);
        p.with_clip_rect(Rect::from_min_max(pos2(tx_l, rect.top() + 5.0), pos2(tx_r, rect.top() + 22.0)))
            .text(
                pos2(tx_l, rect.top() + 13.0),
                Align2::LEFT_CENTER,
                &item.display_name,
                FontId::proportional(11.5),
                Color32::WHITE,
            );
        p.text(
            pos2(tx_l, rect.top() + 29.0),
            Align2::LEFT_CENTER,
            format!("Đã xem {}%", pct.round() as i32),
            FontId::proportional(10.0),
            Color32::from_rgb(0xA0, 0xA0, 0xAA),
        );
        // Visible mini progress bar for clear viewing progress
        let bar_r = Rect::from_min_max(pos2(tx_l, rect.bottom() - 8.5), pos2(tx_r, rect.bottom() - 6.0));
        p.rect_filled(bar_r, CornerRadius::same(2), Color32::from_rgba_unmultiplied(255, 255, 255, 24));
        let fill_w = bar_r.width() * ((pct as f32) / 100.0).clamp(0.0, 1.0);
        if fill_w > 1.0 {
            p.rect_filled(
                Rect::from_min_max(bar_r.min, pos2(bar_r.left() + fill_w, bar_r.bottom())),
                CornerRadius::same(2),
                COLOR_ACCENT,
            );
        }
    }

    if resp.clicked() {
        action = Some(LandingAction::PlayVideo(item.path.clone()));
    }
    let resp = resp.on_hover_text(&item.display_name);
    attach_card_context_menu(resp, item, is_favorite, &mut action);
    action
}


/// Grouped Series Card (Full-bleed artwork + episode/season badge + aggregate progress bar).
/// Clicking the card opens the Series Detail View; clicking the Play circle immediately resumes/starts the series.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_series_card(
    ui: &mut Ui,
    ctx: &egui::Context,
    series_key: &str,
    series_title: &str,
    episodes: &[&LibraryVideoItem],
    season_count: usize,
    card_w: f32,
    history: &HistoryService,
    thumb_textures: &HashMap<String, TextureHandle>,
) -> (bool, Option<LandingAction>) {
    let card_h = (card_w * 0.72).round().clamp(146.0, 196.0);
    let (base_rect, resp) = ui.allocate_exact_size(vec2(card_w, card_h), Sense::click());
    let hovered = resp.hovered();
    if hovered {
        ctx.set_cursor_icon(CursorIcon::PointingHand);
    }

    let hover_t = ctx.animate_bool_with_time(
        Id::new(("fmp_series_hover", series_key)),
        hovered,
        ANIM_NORMAL,
    );
    let rect = base_rect.translate(vec2(0.0, -3.0 * hover_t));

    // Pick best representative thumbnail & resume target
    let resume_item = episodes
        .iter()
        .copied()
        .find(|it| {
            let p = history.get_pct(&it.path);
            p > 1.0 && p < 90.0
        })
        .or_else(|| {
            episodes
                .iter()
                .copied()
                .find(|it| history.get_pct(&it.path) < 90.0)
        })
        .or_else(|| episodes.first().copied());

    let thumb = resume_item
        .and_then(|it| thumb_textures.get(&it.norm_key))
        .or_else(|| episodes.iter().find_map(|it| thumb_textures.get(&it.norm_key)));

    let watched_cnt = episodes
        .iter()
        .filter(|it| history.get_pct(&it.path) >= 90.0)
        .count();
    let overall_pct = if episodes.is_empty() {
        0.0
    } else {
        (watched_cnt as f32 / episodes.len() as f32) * 100.0
    };

    let play_c = pos2(rect.right() - 22.0, rect.bottom() - 24.0);
    let play_r = 14.0 + 1.5 * hover_t;
    let play_hit_rect = Rect::from_center_size(play_c, vec2(32.0, 32.0));

    if ui.is_rect_visible(base_rect.expand(6.0)) {
        let painter = ui.painter();
        let rad = CornerRadius::same(14);
        let clip = painter.with_clip_rect(rect);

        clip.rect_filled(rect, rad, Color32::from_rgb(0x16, 0x16, 0x18));
        if let Some(tex) = thumb {
            paint_cover_image(&clip, rect, tex, 1.0 + 0.045 * hover_t, Color32::WHITE);
        } else {
            Icon::QueueList.paint(
                ui,
                pos2(rect.center().x, rect.center().y - 12.0),
                24.0,
                COLOR_TEXT_SECONDARY,
            );
        }

        // Smooth GPU bottom dark scrim
        let scrim_rect = Rect::from_min_max(
            pos2(rect.left(), rect.bottom() - rect.height() * 0.65),
            rect.max,
        );
        paint_vertical_gradient(
            &clip,
            scrim_rect,
            Color32::from_rgba_unmultiplied(10, 10, 12, 0),
            Color32::from_rgba_unmultiplied(10, 10, 12, 228),
        );

        // Top-left Series Badge ("38 tập • 2 mùa" or "10 tập")
        let badge_txt = if season_count > 1 {
            format!("{} tập • {} mùa", episodes.len(), season_count)
        } else {
            format!("{} tập", episodes.len())
        };
        let b_font = FontId::proportional(10.0);
        let bw = ui
            .painter()
            .layout_no_wrap(badge_txt.clone(), b_font.clone(), Color32::WHITE)
            .size()
            .x;
        let b_rect = Rect::from_min_size(
            pos2(rect.left() + 9.0, rect.top() + 8.0),
            vec2((bw + 28.0).min(card_w - 18.0), 21.0),
        );
        clip.rect_filled(
            b_rect,
            CornerRadius::same(10),
            Color32::from_rgba_unmultiplied(16, 16, 20, 210),
        );
        clip.rect_stroke(
            b_rect,
            CornerRadius::same(10),
            Stroke::new(0.75_f32, Color32::from_rgba_unmultiplied(0, 120, 212, 160)),
            StrokeKind::Inside,
        );
        paint_icon_with_text(
            ui,
            b_rect,
            Icon::QueueList,
            11.0,
            &badge_txt,
            b_font,
            Color32::WHITE,
        );

        // Bottom-right circular Play button (dark frosted resting -> Fluent Blue on hover, zero glare)
        let play_bg = lerp_color(
            Color32::from_rgba_unmultiplied(24, 24, 28, 220),
            COLOR_ACCENT,
            hover_t,
        );
        clip.circle_filled(play_c, play_r, play_bg);
        clip.circle_stroke(
            play_c,
            play_r,
            Stroke::new(0.75_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 44)),
        );
        Icon::Play.paint(ui, play_c, 12.5, Color32::WHITE);

        // Subtitle pill ("Đã xem 5/38 tập" or "Bộ phim")
        let sub_txt = if watched_cnt > 0 {
            format!("Đã xem {}/{} tập", watched_cnt, episodes.len())
        } else {
            "Bộ phim".to_string()
        };
        let p_font = FontId::proportional(9.5);
        let pw = ui
            .painter()
            .layout_no_wrap(sub_txt.clone(), p_font.clone(), Color32::WHITE)
            .size()
            .x;
        let pill_r = Rect::from_min_size(
            pos2(rect.left() + 10.0, rect.bottom() - 62.0),
            vec2((pw + 14.0).min(card_w - 52.0), 17.0),
        );
        clip.rect_filled(
            pill_r,
            CornerRadius::same(8),
            Color32::from_rgba_unmultiplied(0, 120, 212, 115),
        );
        clip.with_clip_rect(pill_r).text(
            pill_r.center(),
            Align2::CENTER_CENTER,
            sub_txt,
            p_font,
            Color32::WHITE,
        );

        // 2-line Series Title
        let text_w = (card_w - 52.0).max(60.0);
        let title_clip = Rect::from_min_max(
            pos2(rect.left() + 10.0, rect.bottom() - 42.0),
            pos2(rect.right() - 42.0, rect.bottom() - 8.0),
        );
        let mut job = egui::text::LayoutJob::simple(
            series_title.to_string(),
            FontId::proportional(FONT_CARD_TITLE),
            Color32::WHITE,
            text_w,
        );
        job.wrap.max_rows = 2;
        job.wrap.break_anywhere = false;
        let galley = ui.fonts(|f| f.layout_job(job));
        painter.with_clip_rect(title_clip).galley(
            pos2(rect.left() + 10.0, rect.bottom() - 42.0),
            galley,
            Color32::WHITE,
        );

        // Overall progress bar
        if overall_pct > 0.5 {
            let bar_h = 3.5_f32;
            let track = Rect::from_min_max(pos2(rect.left(), rect.bottom() - bar_h), rect.max);
            clip.rect_filled(track, 0.0, Color32::from_rgba_unmultiplied(0, 0, 0, 140));
            let fill_w = track.width() * (overall_pct / 100.0).clamp(0.0, 1.0);
            let bar_col = if watched_cnt == episodes.len() {
                COLOR_SUCCESS
            } else {
                COLOR_ACCENT
            };
            clip.rect_filled(
                Rect::from_min_max(track.min, pos2(track.left() + fill_w, track.bottom())),
                0.0,
                bar_col,
            );
        }

        painter.rect_stroke(
            rect,
            rad,
            Stroke::new(
                0.75_f32,
                lerp_color(
                    GLASS_BORDER,
                    Color32::from_rgba_unmultiplied(0, 120, 212, 165),
                    hover_t,
                ),
            ),
            StrokeKind::Inside,
        );
    }

    let mut open_series = false;
    let mut play_act = None;
    if resp.clicked() {
        let clicked_play = resp
            .interact_pointer_pos()
            .is_some_and(|p| play_hit_rect.contains(p));
        if clicked_play {
            if let Some(target) = resume_item {
                play_act = Some(LandingAction::PlayVideo(target.path.clone()));
            }
        } else {
            open_series = true;
        }
    }
    let _ = resp.on_hover_text(format!("{series_title} ({} tập) — bấm để xem danh sách tập", episodes.len()));
    (open_series, play_act)
}

pub(super) fn render_series_list_row(
    ui: &mut Ui,
    ctx: &egui::Context,
    series_key: &str,
    series_title: &str,
    total_eps: usize,
    watched_eps: usize,
    thumb: Option<&TextureHandle>,
) -> bool {
    let row_w = ui.available_width().max(300.0);
    let row_h = 64.0_f32;
    let (rect, resp) = ui.allocate_exact_size(vec2(row_w, row_h), Sense::click());
    let hovered = resp.hovered();
    if hovered {
        ctx.set_cursor_icon(CursorIcon::PointingHand);
    }
    let hover_t = ctx.animate_bool_with_time(
        Id::new(("fmp_series_list_hover", series_key)),
        hovered,
        ANIM_FAST,
    );
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        painter.rect_filled(
            rect,
            CornerRadius::same(12),
            lerp_color(Color32::from_rgb(0x17, 0x17, 0x1A), Color32::from_rgb(0x20, 0x20, 0x24), hover_t),
        );
        painter.rect_stroke(
            rect,
            CornerRadius::same(12),
            Stroke::new(
                0.75_f32,
                lerp_color(GLASS_BORDER, Color32::from_rgba_unmultiplied(0, 120, 212, 140), hover_t),
            ),
            StrokeKind::Inside,
        );
        // Concentric geometry: outer 12px, padding 7px -> inner thumbnail 5px
        let thumb_rect = Rect::from_min_size(pos2(rect.left() + 7.0, rect.center().y - 25.0), vec2(88.0, 50.0));
        let t_clip = painter.with_clip_rect(thumb_rect);
        t_clip.rect_filled(thumb_rect, CornerRadius::same(5), Color32::from_rgb(0x14, 0x14, 0x16));
        if let Some(tex) = thumb {
            paint_cover_image(&t_clip, thumb_rect, tex, 1.0 + 0.03 * hover_t, Color32::WHITE);
        } else {
            Icon::QueueList.paint(ui, thumb_rect.center(), 18.0, COLOR_TEXT_MUTED);
        }
        let tx = thumb_rect.right() + 12.0;
        painter.text(
            pos2(tx, rect.center().y - 10.0),
            Align2::LEFT_CENTER,
            series_title,
            FontId::proportional(13.5),
            Color32::WHITE,
        );
        painter.text(
            pos2(tx, rect.center().y + 11.0),
            Align2::LEFT_CENTER,
            format!("Bộ phim • {total_eps} tập • Đã xem {watched_eps}/{total_eps}"),
            FontId::proportional(11.5),
            COLOR_TEXT_SECONDARY,
        );
        Icon::ChevronRight.paint(ui, pos2(rect.right() - 18.0, rect.center().y), 16.0, COLOR_TEXT_SECONDARY);
    }
    resp.clicked()
}

/// VisionOS-style Frosted Full-Bleed Media Card (like "You might like" cards in the reference image):
/// Full-bleed artwork with smooth bottom dark-glass scrim, frosted pill metadata tag,
/// 2-line max title with hover tooltip, and circular white Play button in bottom-right.
pub(super) fn render_frosted_media_card(
    ui: &mut Ui,
    ctx: &egui::Context,
    item: &LibraryVideoItem,
    card_w: f32,
    pct: f64,
    thumb: Option<&TextureHandle>,
    is_favorite: bool,
    scope_salt: &str,
) -> Option<LandingAction> {
    let mut action = None;
    let card_h = (card_w * 0.72).round().clamp(146.0, 196.0);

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
    let lift_y = -3.0 * hover_t;
    let rect = base_rect.translate(vec2(0.0, lift_y));

    let mut title_truncated = false;
    if ui.is_rect_visible(base_rect.expand(6.0)) {
        let painter = ui.painter();
        let rad = CornerRadius::same(14);
        let clip = painter.with_clip_rect(rect);

        clip.rect_filled(rect, rad, Color32::from_rgb(0x16, 0x16, 0x18));
        if let Some(tex) = thumb {
            paint_cover_image(&clip, rect, tex, 1.0 + 0.045 * hover_t, Color32::WHITE);
        } else {
            clip.circle_filled(
                pos2(rect.center().x, rect.center().y - 12.0),
                22.0,
                Color32::from_rgba_unmultiplied(255, 255, 255, 12),
            );
            Icon::Film.paint(
                ui,
                pos2(rect.center().x, rect.center().y - 12.0),
                22.0,
                COLOR_TEXT_SECONDARY,
            );
        }

        // Smooth GPU-interpolated bottom dark scrim for crisp title & button legibility (zero banding!)
        let scrim_rect = Rect::from_min_max(
            pos2(rect.left(), rect.bottom() - rect.height() * 0.65),
            rect.max,
        );
        paint_vertical_gradient(
            &clip,
            scrim_rect,
            Color32::from_rgba_unmultiplied(10, 10, 12, 0),
            Color32::from_rgba_unmultiplied(10, 10, 12, 224),
        );

        // Top-left Favorite badge
        if is_favorite {
            let fav_r = Rect::from_min_size(pos2(rect.left() + 8.0, rect.top() + 8.0), vec2(22.0, 20.0));
            clip.rect_filled(
                fav_r,
                CornerRadius::same(10),
                Color32::from_rgba_unmultiplied(16, 16, 20, 215),
            );
            clip.rect_stroke(
                fav_r,
                CornerRadius::same(10),
                Stroke::new(0.75_f32, Color32::from_rgba_unmultiplied(255, 210, 98, 160)),
                StrokeKind::Inside,
            );
            Icon::Sparkles.paint(ui, fav_r.center(), 11.5, Color32::from_rgb(0xFF, 0xD2, 0x62));
        }

        // Top-right Watched / Watching state badge
        if pct >= 90.0 {
            let b_rect = Rect::from_min_size(
                pos2(rect.right() - 70.0, rect.top() + 8.0),
                vec2(62.0, 20.0),
            );
            clip.rect_filled(
                b_rect,
                CornerRadius::same(10),
                Color32::from_rgba_unmultiplied(16, 148, 78, 232),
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
                pos2(rect.right() - 48.0, rect.top() + 8.0),
                vec2(40.0, 20.0),
            );
            clip.rect_filled(
                b_rect,
                CornerRadius::same(10),
                Color32::from_rgba_unmultiplied(18, 18, 22, 210),
            );
            clip.text(
                b_rect.center(),
                Align2::CENTER_CENTER,
                format!("{}%", pct.round() as i32),
                FontId::proportional(10.0),
                Color32::WHITE,
            );
        }

        // Bottom-right circular Play button (dark frosted resting -> Fluent Blue on hover, zero glare)
        let play_r = 14.0 + 1.5 * hover_t;
        let play_c = pos2(rect.right() - 22.0, rect.bottom() - 24.0);
        let play_bg = lerp_color(
            Color32::from_rgba_unmultiplied(24, 24, 28, 220),
            COLOR_ACCENT,
            hover_t,
        );
        clip.circle_filled(play_c, play_r, play_bg);
        clip.circle_stroke(
            play_c,
            play_r,
            Stroke::new(0.75_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 44)),
        );
        Icon::Play.paint(ui, play_c, 12.5, Color32::WHITE);

        // Frosted metadata pill above title (e.g., "MP4 • 398 MB")
        let mut pill_txt = item.format_label.clone();
        if item.file_size > 0 {
            if !pill_txt.is_empty() {
                pill_txt.push_str(" • ");
            }
            pill_txt.push_str(&format_file_size_short(item.file_size));
        }
        if !pill_txt.is_empty() {
            let p_font = FontId::proportional(9.5);
            let pw = ui
                .painter()
                .layout_no_wrap(pill_txt.clone(), p_font.clone(), Color32::WHITE)
                .size()
                .x;
            let pill_r = Rect::from_min_size(
                pos2(rect.left() + 10.0, rect.bottom() - 62.0),
                vec2((pw + 14.0).min(card_w - 52.0), 17.0),
            );
            clip.rect_filled(
                pill_r,
                CornerRadius::same(8),
                Color32::from_rgba_unmultiplied(255, 255, 255, 44),
            );
            clip.with_clip_rect(pill_r).text(
                pill_r.center(),
                Align2::CENTER_CENTER,
                pill_txt,
                p_font,
                Color32::WHITE,
            );
        }

        // Two-line max movie title at bottom-left
        let text_w = (card_w - 52.0).max(60.0);
        let title_clip = Rect::from_min_max(
            pos2(rect.left() + 10.0, rect.bottom() - 42.0),
            pos2(rect.right() - 42.0, rect.bottom() - 8.0),
        );
        let mut job = egui::text::LayoutJob::simple(
            item.display_name.clone(),
            FontId::proportional(FONT_CARD_TITLE),
            Color32::WHITE,
            text_w,
        );
        job.wrap.max_rows = 2;
        job.wrap.break_anywhere = false;
        let galley = ui.fonts(|f| f.layout_job(job));
        title_truncated = galley.elided || galley.rows.len() >= 2;
        painter.with_clip_rect(title_clip).galley(
            pos2(rect.left() + 10.0, rect.bottom() - 42.0),
            galley,
            Color32::WHITE,
        );

        // Progress bar at bottom edge
        if pct > 0.5 {
            let bar_h = 3.5_f32;
            let track = Rect::from_min_max(
                pos2(rect.left(), rect.bottom() - bar_h),
                rect.max,
            );
            clip.rect_filled(track, 0.0, Color32::from_rgba_unmultiplied(0, 0, 0, 140));
            let fill_w = track.width() * ((pct as f32) / 100.0).clamp(0.0, 1.0);
            let bar_col = if pct >= 90.0 {
                COLOR_SUCCESS
            } else {
                COLOR_ACCENT
            };
            clip.rect_filled(
                Rect::from_min_max(track.min, pos2(track.left() + fill_w, track.bottom())),
                0.0,
                bar_col,
            );
        }

        painter.rect_stroke(
            rect,
            rad,
            Stroke::new(
                0.75_f32,
                lerp_color(GLASS_BORDER, Color32::from_rgba_unmultiplied(0, 120, 212, 145), hover_t),
            ),
            StrokeKind::Inside,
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
    attach_card_context_menu(resp, item, is_favorite, &mut action);
    action
}

/// Frosted List View row (`64px` height).
pub(super) fn render_media_list_row(
    ui: &mut Ui,
    ctx: &egui::Context,
    item: &LibraryVideoItem,
    pct: f64,
    thumb: Option<&TextureHandle>,
    is_favorite: bool,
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
        let bg = lerp_color(
            Color32::from_rgb(0x17, 0x17, 0x1A),
            Color32::from_rgb(0x20, 0x20, 0x24),
            hover_t,
        );
        let border_col = lerp_color(
            GLASS_BORDER,
            Color32::from_rgba_unmultiplied(0, 120, 212, 130),
            hover_t,
        );
        painter.rect_filled(rect, CornerRadius::same(12), bg);
        painter.rect_stroke(
            rect,
            CornerRadius::same(12),
            Stroke::new(0.75_f32, border_col),
            StrokeKind::Inside,
        );

        // Concentric geometry: outer 12px, padding 7px -> inner thumbnail 5px
        let thumb_rect = Rect::from_min_size(
            pos2(rect.left() + 7.0, rect.center().y - 25.0),
            vec2(88.0, 50.0),
        );
        let t_clip = painter.with_clip_rect(thumb_rect);
        t_clip.rect_filled(
            thumb_rect,
            CornerRadius::same(5),
            Color32::from_rgb(0x14, 0x14, 0x16),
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
            Icon::Play.paint(ui, thumb_rect.center(), 12.0, Color32::WHITE);
        }
        if is_favorite {
            let fav_r = Rect::from_min_size(
                pos2(thumb_rect.left() + 4.0, thumb_rect.top() + 4.0),
                vec2(17.0, 17.0),
            );
            t_clip.rect_filled(
                fav_r,
                CornerRadius::same(8),
                Color32::from_rgba_unmultiplied(16, 16, 20, 215),
            );
            Icon::Sparkles.paint(ui, fav_r.center(), 10.0, Color32::from_rgb(0xFF, 0xD2, 0x62));
        }

        let right_block_w = 180.0_f32;
        let info_left = thumb_rect.right() + 12.0;
        let info_right = (rect.right() - right_block_w - 12.0).max(info_left + 80.0);

        let title_clip = Rect::from_min_max(
            pos2(info_left, rect.top() + 10.0),
            pos2(info_right, rect.center().y + 2.0),
        );
        painter.with_clip_rect(title_clip).text(
            pos2(info_left, rect.top() + 21.0),
            Align2::LEFT_CENTER,
            &item.display_name,
            FontId::proportional(FONT_CARD_TITLE),
            Color32::WHITE,
        );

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
            COLOR_TEXT_SECONDARY,
        );

        let status_left = rect.right() - right_block_w;
        let (st_text, st_col) = if pct >= 90.0 {
            ("Đã xem xong".to_string(), Color32::from_rgb(0x4A, 0xE3, 0x8E))
        } else if pct > 1.0 {
            (
                format!("Đang xem {}%", pct.round() as i32),
                COLOR_ACCENT_HOVER,
            )
        } else {
            (
                "Chưa xem".to_string(),
                COLOR_TEXT_MUTED,
            )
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
            Color32::from_rgba_unmultiplied(255, 255, 255, 34),
        );
        if pct > 0.5 {
            let fw = bar_r.width() * ((pct as f32) / 100.0).clamp(0.0, 1.0);
            let bar_col = if pct >= 90.0 {
                Color32::from_rgb(0x34, 0xD3, 0x7A)
            } else {
                Color32::from_rgb(0x52, 0xBD, 0xFF)
            };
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
    attach_card_context_menu(resp, item, is_favorite, &mut action);
    action
}

pub(super) fn attach_card_context_menu(
    resp: egui::Response,
    item: &LibraryVideoItem,
    is_favorite: bool,
    action: &mut Option<LandingAction>,
) {
    let file_exists = item.path.is_file();
    resp.context_menu(|ui| {
        ui.set_min_width(196.0);
        if ui
            .add_enabled(file_exists, lib_menu_item(Icon::Play, "Phát video"))
            .clicked()
        {
            *action = Some(LandingAction::PlayVideo(item.path.clone()));
            ui.close_menu();
        }
        let fav_label = if is_favorite {
            "Bỏ khỏi Yêu thích"
        } else {
            "Thêm vào Yêu thích"
        };
        if ui
            .add(lib_menu_item(Icon::Sparkles, fav_label))
            .clicked()
        {
            *action = Some(LandingAction::ToggleFavorite(item.path.clone()));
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

pub(super) fn lib_menu_item(icon: Icon, text: &str) -> egui::Button<'static> {
    egui::Button::image_and_text(
        icon.image(15.0, COLOR_TEXT_PRIMARY),
        RichText::new(text.to_owned()).size(FONT_BODY),
    )
}

pub(super) fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| -> u8 { ((x as f32) + ((y as f32) - (x as f32)) * t).round() as u8 };
    Color32::from_rgba_unmultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}
