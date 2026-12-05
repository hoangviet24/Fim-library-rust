use std::time::{Duration, Instant};

use egui::{pos2, vec2, Align2, Color32, FontId, Rect, Sense, Ui};

/// State for smooth horizontal marquee scrolling when video titles exceed available width.
pub struct MarqueeState {
    last_text: String,
    offset_px: f32,
    pause_until: Instant,
    last_tick: Instant,
}

impl Default for MarqueeState {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            last_text: String::new(),
            offset_px: 0.0,
            pause_until: now + Duration::from_millis(1800),
            last_tick: now,
        }
    }
}

impl MarqueeState {
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        text: &str,
        font: FontId,
        text_color: Color32,
        fade_bg: Option<Color32>,
        height: f32,
    ) {
        let now = Instant::now();
        if self.last_text != text {
            self.last_text.clear();
            self.last_text.push_str(text);
            self.offset_px = 0.0;
            self.pause_until = now + Duration::from_millis(1800);
            self.last_tick = now;
        }

        let avail_w = ui.available_width().max(30.0);
        let (rect, resp) = ui.allocate_exact_size(vec2(avail_w, height), Sense::hover());
        if !text.is_empty() {
            resp.clone().on_hover_text(text);
        }

        let clip_rect = Rect::from_min_max(
            pos2(rect.left() + 2.0, rect.top()),
            pos2((rect.right() - 2.0).max(rect.left() + 2.0), rect.bottom()),
        );
        let clip_w = clip_rect.width();
        if clip_w <= 1.0 || text.is_empty() {
            return;
        }

        let galley =
            ui.fonts(|f| f.layout_no_wrap(text.to_string(), font.clone(), text_color));
        let text_w = galley.size().x;
        let painter = ui.painter().with_clip_rect(clip_rect);

        if text_w <= clip_w {
            self.offset_px = 0.0;
            let y = rect.center().y - galley.size().y * 0.5;
            painter.galley(pos2(clip_rect.left(), y), galley, text_color);
            return;
        }

        // Calm stationary title by default (zero peripheral distraction while reading subtitles!).
        // Smoothly scrolls ONLY when the user hovers over the title to inspect a long filename.
        let dt = now.saturating_duration_since(self.last_tick).as_secs_f32().min(0.1);
        self.last_tick = now;

        let gap = 48.0f32;
        let cycle = text_w + gap;

        if resp.hovered() {
            if now >= self.pause_until {
                self.offset_px += 42.0 * dt;
                if self.offset_px >= cycle {
                    self.offset_px = 0.0;
                    self.pause_until = now + Duration::from_millis(900);
                }
                ui.ctx().request_repaint_after(Duration::from_millis(25));
            } else {
                let wait = self.pause_until.saturating_duration_since(now);
                ui.ctx().request_repaint_after(wait.min(Duration::from_millis(80)));
            }
        } else if self.offset_px > 0.0 {
            self.offset_px = 0.0;
            self.pause_until = now + Duration::from_millis(250);
        }

        let y = rect.center().y - galley.size().y * 0.5;
        let x1 = clip_rect.left() - self.offset_px;
        let x2 = x1 + cycle;

        let galley2 =
            ui.fonts(|f| f.layout_no_wrap(text.to_string(), font, text_color));
        painter.galley(pos2(x1, y), galley, text_color);
        if x2 < clip_rect.right() {
            painter.galley(pos2(x2, y), galley2, text_color);
        }

        // Subtle edge fade strips on opaque card backgrounds
        if let Some(bg) = fade_bg {
            if clip_w > 40.0 {
                let steps = 6;
                let strip_w = 3.0;
                for i in 0..steps {
                    let alpha = ((i + 1) as f32 / steps as f32 * 235.0) as u8;
                    let col =
                        Color32::from_rgba_unmultiplied(bg.r(), bg.g(), bg.b(), alpha);
                    let rx = clip_rect.right() - (steps - i) as f32 * strip_w;
                    painter.rect_filled(
                        Rect::from_min_max(
                            pos2(rx, clip_rect.top()),
                            pos2(rx + strip_w, clip_rect.bottom()),
                        ),
                        0.0,
                        col,
                    );
                    if self.offset_px > 0.5 {
                        let lx = clip_rect.left() + (steps - 1 - i) as f32 * strip_w;
                        painter.rect_filled(
                            Rect::from_min_max(
                                pos2(lx, clip_rect.top()),
                                pos2(lx + strip_w, clip_rect.bottom()),
                            ),
                            0.0,
                            col,
                        );
                    }
                }
            }
        }
        let _ = Align2::LEFT_CENTER;
    }
}
