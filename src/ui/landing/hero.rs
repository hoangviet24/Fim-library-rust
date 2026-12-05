use super::*;
pub(super) fn build_featured_slides<'a>(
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

/// VisionOS-inspired Luminous Hero Slideshow Banner with high-contrast White `"Phát ngay"` pill,
/// frosted `"Thuộc tính"` pill, smooth crossfade, Ken Burns zoom, and rounded circular navigation.
pub(super) fn render_hero_slideshow(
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
    // Netflix desktop sweet spot (65% viewport height): cinematic billboard while keeping
    // the Library header & top of the first movie row peeking cleanly at the bottom edge.
    let banner_h = if any_artwork {
        ((viewport_h - 116.0) * 0.65).clamp(310.0, 560.0)
    } else {
        172.0
    };
    let (rect, banner_resp) =
        ui.allocate_exact_size(vec2(banner_w, banner_h), Sense::hover());

    let slide_interval = Duration::from_millis(9000);
    if count > 1 && !banner_resp.hovered() {
        let elapsed = state.slide_started_at.elapsed();
        if elapsed >= slide_interval {
            state.advance_slide((state.slide_index + 1) % count);
        } else {
            ui.ctx()
                .request_repaint_after((slide_interval - elapsed).min(Duration::from_millis(250)));
        }
    }

    let fade_t =
        (state.slide_changed_at.elapsed().as_secs_f32() / ANIM_SLIDE_FADE).clamp(0.0, 1.0);
    let smooth_t = fade_t * fade_t * (3.0 - 2.0 * fade_t);
    if fade_t < 1.0 {
        ui.ctx().request_repaint();
    }
    let ken_burns =
        1.0 + (state.slide_started_at.elapsed().as_secs_f32() / 9.0).clamp(0.0, 1.0) * 0.020;

    let painter = ui.painter().with_clip_rect(rect);
    let radius = CornerRadius::same(16);
    painter.rect_filled(rect, radius, Color32::from_rgb(0x14, 0x14, 0x17));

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

    // Smooth GPU-interpolated cinematic reading gradient on the left & bottom (zero squares/banding!)
    if any_artwork {
        let left_grad_rect = Rect::from_min_max(
            rect.min,
            pos2(rect.left() + rect.width() * 0.62, rect.bottom()),
        );
        paint_horizontal_gradient(
            &painter,
            left_grad_rect,
            Color32::from_rgba_unmultiplied(10, 10, 12, 210),
            Color32::from_rgba_unmultiplied(10, 10, 12, 0),
        );
        let bot_grad_rect = Rect::from_min_max(
            pos2(rect.left(), rect.bottom() - rect.height() * 0.48),
            rect.max,
        );
        paint_vertical_gradient(
            &painter,
            bot_grad_rect,
            Color32::from_rgba_unmultiplied(10, 10, 12, 0),
            Color32::from_rgba_unmultiplied(10, 10, 12, 215),
        );
    }
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(0.75_f32, GLASS_BORDER),
        StrokeKind::Inside,
    );

    let pct = history.get_pct(&cur_item.path);
    let top_badge = if pct > 1.0 && pct < 90.0 {
        format!("Đang xem • {}%", pct.round() as i32)
    } else if pct >= 90.0 {
        "Đã xem xong".to_string()
    } else {
        "Nổi bật".to_string()
    };

    // Top-left floating dark frosted badge
    let top_badge_rect = Rect::from_min_size(pos2(rect.left() + 20.0, rect.top() + 18.0), vec2(118.0, 26.0));
    painter.rect_filled(
        top_badge_rect,
        CornerRadius::same(13),
        Color32::from_rgba_unmultiplied(18, 18, 20, 185),
    );
    painter.rect_stroke(
        top_badge_rect,
        CornerRadius::same(13),
        Stroke::new(0.75_f32, GLASS_BORDER),
        StrokeKind::Inside,
    );
    paint_icon_with_text(
        ui,
        top_badge_rect,
        Icon::Sparkles,
        13.0,
        &top_badge,
        FontId::proportional(11.0),
        Color32::WHITE,
    );

    let content_rect = Rect::from_min_max(
        pos2(rect.left() + 24.0, rect.top() + 52.0),
        pos2(rect.left() + (rect.width() * 0.72).max(280.0), rect.bottom() - 22.0),
    );
    let mut content_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(content_rect)
            .layout(Layout::bottom_up(Align::Min)),
    );
    content_ui.spacing_mut().item_spacing.y = 9.0;

    // Action Buttons Row: Unified Fluent Blue `"▶ Phát ngay"` + Frosted Glass `"Thuộc tính"`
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
            vec2(134.0, 36.0),
            IconButtonStyle {
                fill: COLOR_ACCENT,
                hover_fill: COLOR_ACCENT_HOVER,
                stroke: Stroke::NONE,
                fg: Color32::WHITE,
                font_px: 13.0,
                icon_px: 15.5,
                radius: 18,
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
            vec2(116.0, 36.0),
            IconButtonStyle {
                fill: Color32::from_rgba_unmultiplied(24, 24, 28, 190),
                hover_fill: Color32::from_rgba_unmultiplied(255, 255, 255, 32),
                stroke: Stroke::new(0.75_f32, GLASS_BORDER_BRIGHT),
                fg: Color32::WHITE,
                font_px: 12.5,
                icon_px: 15.0,
                radius: 18,
            },
        )
        .clicked()
        {
            action = Some(LandingAction::ShowProperties(cur_item.path.clone()));
        }
    });

    // Metadata subtitle
    let meta_line = build_item_meta_summary(cur_item, true);
    content_ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.add(Icon::Folder.image(13.5, COLOR_TEXT_SECONDARY));
        ui.add(
            egui::Label::new(
                RichText::new(meta_line)
                    .size(12.5)
                    .color(COLOR_TEXT_SECONDARY),
            )
            .truncate(),
        );
    });

    // Large Bold Clean Title
    content_ui
        .add(
            egui::Label::new(
                RichText::new(&cur_item.display_name)
                    .size(25.0)
                    .strong()
                    .color(Color32::WHITE),
            )
            .truncate(),
        )
        .on_hover_text(&cur_item.display_name);

    // Format + Size + Resolution + Duration pills above title
    content_ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if !cur_item.format_label.is_empty() {
            hero_tag_pill(ui, &cur_item.format_label);
        }
        if cur_item.file_size > 0 {
            hero_tag_pill(ui, &format_file_size_short(cur_item.file_size));
        }
        if let Some(ref res) = cur_item.resolution {
            hero_tag_pill(ui, res);
        }
        if let Some(dur) = cur_item.duration_ms.filter(|&d| d > 0) {
            hero_tag_pill(ui, &format_time_ms(dur));
        }
    });

    // Bottom-right Circular Frosted Prev/Next Buttons + Animated Dots
    if count > 1 {
        let prev_r = Rect::from_center_size(
            pos2(rect.right() - 74.0, rect.bottom() - 28.0),
            vec2(32.0, 32.0),
        );
        let next_r = Rect::from_center_size(
            pos2(rect.right() - 34.0, rect.bottom() - 28.0),
            vec2(32.0, 32.0),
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
                Color32::WHITE
            } else if resp.hovered() {
                Color32::from_rgba_unmultiplied(255, 255, 255, 200)
            } else {
                Color32::from_rgba_unmultiplied(255, 255, 255, 95)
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

pub(super) fn filter_chip(ui: &mut Ui, label: &str, active: bool) -> bool {
    let font = FontId::proportional(11.5);
    let tw = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), Color32::WHITE)
        .size()
        .x;
    let (rect, resp) = ui.allocate_exact_size(vec2(tw + 18.0, 24.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let bg = if active {
        COLOR_ACCENT
    } else if resp.hovered() {
        Color32::from_rgb(0x28, 0x28, 0x2D)
    } else {
        Color32::from_rgb(0x1E, 0x1E, 0x22)
    };
    ui.painter().rect_filled(rect, CornerRadius::same(12), bg);
    if !active {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(12),
            Stroke::new(0.75_f32, GLASS_BORDER),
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

pub(super) fn hero_tag_pill(ui: &mut Ui, text: &str) {
    Frame::NONE
        .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 42))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(9, 2))
        .show(ui, |ui| {
            ui.label(
                RichText::new(text)
                    .size(FONT_BADGE)
                    .strong()
                    .color(Color32::WHITE),
            );
        });
}

pub(super) fn build_item_meta_summary(item: &LibraryVideoItem, include_group: bool) -> String {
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

pub(super) fn slide_nav_btn(ui: &mut Ui, rect: Rect, icon: Icon, id_salt: &str, tooltip: &str) -> bool {
    let resp = ui.interact(rect, Id::new(id_salt), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let bg = if resp.hovered() {
        WHITE_CTA_BG
    } else {
        Color32::from_rgba_unmultiplied(18, 18, 20, 185)
    };
    let fg = if resp.hovered() {
        WHITE_CTA_FG
    } else {
        Color32::WHITE
    };
    ui.painter().rect_filled(rect, CornerRadius::same(16), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(16),
        Stroke::new(0.75_f32, GLASS_BORDER_BRIGHT),
        StrokeKind::Inside,
    );
    icon.paint(ui, rect.center(), 15.0, fg);
    resp.on_hover_text(tooltip).clicked()
}

pub(super) fn paint_cover_image(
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
