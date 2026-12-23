use rclash_state::connection_mark::{lettering, outline, region_code, Segment};
use std::time::{Duration, Instant};

use gpui::{prelude::*, *};

use super::{motion::Morph, ui_rem};
use crate::{theme::ThemeColors, tokens as tk};

const CODE_SWAP_DURATION: Duration = Duration::from_millis(220);

#[derive(Default)]
pub(super) struct ConnectionMark {
    morph: Morph,
    code: [u8; 2],
    letters: String,
    prev_letters: Option<String>,
    swap_started_at: Option<Instant>,
}

impl ConnectionMark {
    pub(super) fn render(
        &mut self,
        region: Option<&str>,
        width: f32,
        theme: &ThemeColors,
        reduce: bool,
        window: &mut Window,
        cx: &App,
    ) -> Div {
        let now = cx.background_executor().now();
        let code = region_code(region);
        if let Some(cc) = code {
            if self.code != cc {
                let next_letters = lettering(cc);
                if self.code != [0, 0] && !self.letters.is_empty() && !reduce && window.is_visible()
                {
                    self.prev_letters = Some(std::mem::replace(&mut self.letters, next_letters));
                    self.swap_started_at = Some(now);
                } else {
                    self.letters = next_letters;
                    self.prev_letters = None;
                    self.swap_started_at = None;
                }
                self.code = cc;
            }
        } else {
            self.prev_letters = None;
            self.swap_started_at = None;
        }
        let t = self.morph.sample(code.is_some(), reduce, now, window);
        let body = theme
            .card_bg()
            .blend(theme.accent.opacity(tk::HOME_MARK_BODY_ALPHA));
        let tips = theme
            .card_bg()
            .blend(theme.accent.opacity(tk::HOME_MARK_TIPS_ALPHA));
        let reveal = ((t - 0.36) / 0.64).clamp(0., 1.);
        let a = reveal * reveal * (3. - 2. * reveal);
        let scale = 0.92 + 0.08 * a;
        let ratio = width / tk::HOME_MARK_W;
        let rise = mark_ui::ui_px(2. * (1. - a) * ratio, window);

        let swap_progress = if reduce || !window.is_visible() {
            self.prev_letters = None;
            self.swap_started_at = None;
            None
        } else if let Some(started_at) = self.swap_started_at {
            let elapsed = now.saturating_duration_since(started_at);
            if elapsed >= CODE_SWAP_DURATION {
                self.prev_letters = None;
                self.swap_started_at = None;
                None
            } else {
                window.request_animation_frame();
                let raw = (elapsed.as_secs_f32() / CODE_SWAP_DURATION.as_secs_f32()).clamp(0., 1.);
                let eased = 1. - (1. - raw).powi(3);
                Some(eased)
            }
        } else {
            None
        };

        let render_letters = |svg_data: &str, opacity: f32, s: f32, y_px: f32| {
            svg()
                .data(svg_data.as_bytes())
                .absolute()
                .left(ui_rem(26.5 * ratio))
                .top(ui_rem(19. * ratio))
                .size(ui_rem(40. * ratio))
                .text_color(theme.accent.opacity(opacity))
                .with_transformation(
                    Transformation::scale(size(s, s))
                        .with_translation(point(px(0.), mark_ui::ui_px(y_px, window))),
                )
        };

        div()
            .relative()
            .flex_shrink_0()
            .debug_selector(|| "home-connection-mark".into())
            .w(ui_rem(width))
            .h(ui_rem(tk::HOME_HERO_H * ratio))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        paint_mark(bounds, t, body, tips, window);
                    },
                )
                .size_full(),
            )
            .when(a > 0., |el| {
                if let (Some(swap_t), Some(prev)) = (swap_progress, self.prev_letters.as_ref()) {
                    let out_alpha = a * (1. - swap_t);
                    let out_scale = scale * (1. - 0.04 * swap_t);
                    let out_rise = 2. * (1. - a) * ratio - 3. * swap_t * ratio;
                    let in_alpha = a * swap_t;
                    let in_scale = scale * (0.94 + 0.06 * swap_t);
                    let in_rise = 2. * (1. - a) * ratio + 4. * (1. - swap_t) * ratio;
                    el.when(out_alpha > 0.01, |el| {
                        el.child(render_letters(
                            prev.as_str(),
                            out_alpha,
                            out_scale,
                            out_rise,
                        ))
                    })
                    .child(render_letters(
                        self.letters.as_str(),
                        in_alpha,
                        in_scale,
                        in_rise,
                    ))
                } else {
                    el.child(
                        svg()
                            .data(self.letters.as_bytes())
                            .absolute()
                            .left(ui_rem(26.5 * ratio))
                            .top(ui_rem(19. * ratio))
                            .size(ui_rem(40. * ratio))
                            .text_color(theme.accent.opacity(a))
                            .with_transformation(
                                Transformation::scale(size(scale, scale))
                                    .with_translation(point(px(0.), rise)),
                            ),
                    )
                }
            })
    }
}

fn paint_mark(bounds: Bounds<Pixels>, t: f32, body: Hsla, tips: Hsla, window: &mut Window) {
    let unit = bounds.size.height / tk::HOME_HERO_H;
    let p = |[x, y]: [f32; 2]| bounds.origin + point(unit * x, unit * y);
    let mark = outline(t);
    for (segments, color) in [(&mark.shard[..], tips), (&mark.bridge[..], body)] {
        let mut path = PathBuilder::fill();
        for segment in segments {
            match *segment {
                Segment::Move(end) => path.move_to(p(end)),
                Segment::Line(end) => path.line_to(p(end)),
                Segment::Quad(ctrl, end) => path.curve_to(p(end), p(ctrl)),
                Segment::Cubic(a, b, end) => path.cubic_bezier_to(p(end), p(a), p(b)),
            };
        }
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    }
    let r = unit * mark.radius;
    let origin = p(mark.center) - point(r, r);
    window.paint_quad(fill(Bounds::new(origin, size(r * 2., r * 2.)), tips).corner_radii(r));
}
