use std::sync::OnceLock;

use gpui::{prelude::*, *};

use super::{motion::Morph, ui_rem};
use crate::{theme::ThemeColors, tokens as tk};

#[derive(Default)]
pub(super) struct ConnectionMark {
    morph: Morph,
    code: [u8; 2],
    letters: String,
}

// Anton 2.116 (SIL OFL, see assets/brand/Anton-OFL.txt). A–Z outlines in font
// units, left aligned and vertically centered. Build a single mask per region.
fn lettering(code: [u8; 2]) -> String {
    static CAPS: OnceLock<[(u16, &str); 26]> = OnceLock::new();
    let caps = CAPS.get_or_init(|| {
        serde_json::from_str(include_str!("../../../../assets/brand/anton-caps.json"))
            .expect("bundled Anton capitals")
    });
    let [(w1, left), (w2, right)] = code.map(|c| caps[(c - b'A') as usize]);
    let advance = w1 + 180;
    let width = f32::from(advance + w2);
    let sy = 24.5 / 1792.0_f32;
    let sx = sy.min(32.0 / width);
    let x = -width / 2.;
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 40 40">
        <g transform="translate(20 20) skewX(-10) scale({sx} {sy}) translate({x} 0)">
        <path d="{left}"/><path transform="translate({advance} 0)" d="{right}"/></g></svg>"#
    )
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
        let code = region
            .and_then(|s| <[u8; 2]>::try_from(s.trim().as_bytes()).ok())
            .filter(|cc| cc.iter().all(u8::is_ascii_alphabetic))
            .map(|cc| cc.map(|c| c.to_ascii_uppercase()));
        if let Some(cc) = code {
            if self.code != cc {
                self.letters = lettering(cc);
                self.code = cc;
            }
        }
        let t = self.morph.sample(
            code.is_some(),
            reduce,
            cx.background_executor().now(),
            window,
        );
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
            })
    }
}

// Interpolate matching control points in the 94 × 80 design box. The letter
// mask and the layout stay independent of the moving outline.
fn paint_mark(bounds: Bounds<Pixels>, t: f32, body: Hsla, tips: Hsla, window: &mut Window) {
    let unit = bounds.size.height / tk::HOME_HERO_H;
    let mix = |a: f32, b: f32| a + (b - a) * t;
    let p = |x, y, u, v| bounds.origin + point(unit * mix(x, u), unit * mix(y, v));
    let mut shard = PathBuilder::fill();
    shard.move_to(p(0., 21.3, 0., 14.));
    shard.cubic_bezier_to(
        p(12.1, 9.2, 10., 4.),
        p(0., 14.6, 0., 8.),
        p(5.4, 9.2, 4., 4.),
    );
    shard.line_to(p(25.7, 9.2, 19., 4.));
    shard.curve_to(p(29.9, 14.25, 22., 8.), p(30.9, 9.2, 23., 4.));
    shard.cubic_bezier_to(
        p(5., 39.1, 4., 25.),
        p(28., 27., 20., 17.),
        p(17.9, 37.6, 13., 24.),
    );
    shard.curve_to(p(0., 34.9, 0., 22.), p(0., 40., 0., 26.));
    shard.close();
    if let Ok(path) = shard.build() {
        window.paint_path(path, tips);
    }
    let mut bridge = PathBuilder::fill();
    bridge.move_to(p(0., 53.4, 0., 37.));
    bridge.curve_to(p(4.4, 48.5, 5., 31.), p(0., 49., 0., 32.));
    bridge.cubic_bezier_to(
        p(39.55, 9.2, 28., 9.),
        p(24.3, 46.2, 18., 29.),
        p(39.55, 29., 27., 21.),
    );
    bridge.curve_to(p(48.75, 0., 38., 0.), p(39.55, 0., 29., 0.));
    bridge.line_to(p(64.4, 0., 71., 0.));
    bridge.cubic_bezier_to(
        p(84.6, 20.23, 94., 24.),
        p(75.6, 0., 84., 0.),
        p(84.6, 9., 94., 10.),
    );
    bridge.cubic_bezier_to(
        p(64.4, 40.46, 73., 49.),
        p(84.6, 31.4, 94., 38.),
        p(75.6, 40.46, 86., 48.),
    );
    bridge.cubic_bezier_to(
        p(39.57, 65.29, 55., 65.),
        p(50.63, 40.46, 63., 50.),
        p(39.57, 51.52, 56., 56.),
    );
    bridge.cubic_bezier_to(
        p(24.86, 80., 38., 80.),
        p(39.57, 73.4, 54., 74.),
        p(33., 80., 48., 80.),
    );
    bridge.line_to(p(14.7, 80., 18., 80.));
    bridge.cubic_bezier_to(
        p(0., 65.29, 0., 62.),
        p(6.59, 80., 8., 80.),
        p(0., 73.41, 0., 72.),
    );
    bridge.close();
    if let Ok(path) = bridge.build() {
        window.paint_path(path, body);
    }
    let r = unit * mix(15.63, 13.);
    let origin = p(64.4, 64.37, 78., 67.) - point(r, r);
    window.paint_quad(fill(Bounds::new(origin, size(r * 2., r * 2.)), tips).corner_radii(r));
}
