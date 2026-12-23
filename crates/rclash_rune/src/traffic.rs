use crate::{
    icons,
    shell::{tk, Page},
    ui::{alpha, card, color, icon_el, label, Palette},
};
use rclash_core::{
    buffers::TRAFFIC_HISTORY_CAP,
    formatting::{format_bytes, split_speed_parts},
    theme::readable,
    traffic_chart::{
        chart_samples, endpoint_dot_visibility, format_axis_speed, monotone_cubic_controls,
        nice_axis_ceiling, TrafficSamplePoint,
    },
};
use rune::{col, row, Color, El, LineCap, Path, Shape, ShapeGradient};
use std::f32::consts::TAU;

fn curve(points: &[[f32; 2]]) -> Path {
    let mut path = Path::new().move_to(points[0]);
    for ((a, b), &end) in monotone_cubic_controls(points)
        .into_iter()
        .zip(&points[1..])
    {
        path = path.cubic_to(a, b, end);
    }
    path
}

fn paint_chart(
    samples: &[TrafficSamplePoint],
    ceiling: f64,
    [width, height]: [f32; 2],
    p: Palette,
) -> Shape {
    let mut shape = Shape::new();
    let grid = p.hairline();
    for y in [0., height * 0.5] {
        for x in (0..width.ceil() as usize).step_by(7) {
            let x = x as f32;
            shape = shape.segment([x, y], [(x + 3.).min(width), y], 1., LineCap::Round, grid);
        }
    }
    shape = shape.segment([0., height], [width, height], 1., LineCap::Round, grid);
    let mut down = Vec::with_capacity(samples.len());
    let mut up = Vec::with_capacity(samples.len());
    for sample in samples {
        let x = width * (1. - sample.age_secs as f32 / TRAFFIC_HISTORY_CAP as f32);
        let y = |rate: u64| height * (1. - (rate as f64 / ceiling) as f32);
        down.push([x, y(sample.down_bps)]);
        up.push([x, y(sample.up_bps)]);
    }
    let Some((&last_down, &last_up)) = down.last().zip(up.last()) else {
        return shape;
    };
    let download = readable(p.colors.chart_download, &[p.surface], 4.5);
    let upload = p.colors.chart_upload;
    if samples.len() >= 2 {
        let line = curve(&down);
        if samples.iter().any(|s| s.down_bps > 0) {
            let area = line
                .clone()
                .line_to([last_down[0], height])
                .line_to([down[0][0], height])
                .close();
            let gradient = ShapeGradient::vertical(
                alpha(download, if p.is_dark { 0.24 } else { 0.20 }),
                alpha(download, 0.),
            );
            shape = shape.fill_path_gradient(&area, gradient);
        }
        shape = shape
            .stroke_path(&curve(&up), 1.25, LineCap::Round, color(upload))
            .stroke_path(&line, 1.85, LineCap::Round, color(download));
    }
    let (show_down, show_up) = endpoint_dot_visibility(samples.last());
    for (visible, point, radius, stroke, ink) in [
        (show_down, last_down, 2.75, 1.25, download),
        (show_up, last_up, 2.25, 1., upload),
    ] {
        if visible {
            shape = shape
                .fill_path(&Path::arc(point, radius, 0., TAU).close(), color(p.surface))
                .fill_path(
                    &Path::arc(point, radius - stroke, 0., TAU).close(),
                    color(ink),
                );
        }
    }
    shape
}

impl Page<'_> {
    fn traffic_chart(&self, width: f32) -> El {
        let p = self.palette;
        let t = self.strings;
        let samples = chart_samples(&self.client.data.traffic);
        let peak = samples
            .iter()
            .map(|s| s.down_bps.max(s.up_bps))
            .max()
            .unwrap_or(0);
        let ceiling = nice_axis_ceiling(peak as f64);
        let height = tk::TRAFFIC_CHART_H - tk::ROW_PY - tk::TRAFFIC_TIME_AXIS_H;
        let plot = rune::canvas_with(move |dims, _| paint_chart(&samples, ceiling, dims, p))
            .w_full()
            .h(height);
        let axis_label = |value: String| label(value, tk::TEXT_SMALL, 400., color(p.text_muted));
        let axis = col()
            .w(tk::TRAFFIC_AXIS_W)
            .items_end()
            .justify_between()
            .h(height + tk::TEXT_LABEL)
            .mt(tk::ROW_PY - tk::TEXT_LABEL / 2.)
            .child(axis_label(format_axis_speed(ceiling)))
            .child(axis_label(format_axis_speed(ceiling * 0.5)))
            .child(axis_label("0".into()));
        let plot_width = width - tk::TRAFFIC_AXIS_W;
        let steps = if plot_width >= tk::TRAFFIC_TIME_TICK_W * 4. {
            4
        } else if plot_width >= tk::TRAFFIC_TIME_TICK_W * 2. {
            2
        } else {
            1
        };
        let ticks = row()
            .w_full()
            .justify_between()
            .items_end()
            .h(tk::TRAFFIC_TIME_AXIS_H)
            .children((0..=steps).map(|i| {
                let age = TRAFFIC_HISTORY_CAP * (steps - i) / steps;
                axis_label(if age == 0 {
                    t.home_now.to_owned()
                } else {
                    t.home_seconds_ago.replace("{}", &age.to_string())
                })
            }));
        row()
            .role("img")
            .label(t.home_traffic_chart)
            .h(tk::TRAFFIC_CHART_H)
            .child(
                col()
                    .flex_basis(0.)
                    .grow(1.)
                    .min_w(0.)
                    .pt(tk::ROW_PY)
                    .child(plot)
                    .child(ticks),
            )
            .child(axis)
    }

    fn traffic_metric(
        &self,
        ic: &'static rune::Icon,
        title: &'static str,
        rate: u64,
        total: u64,
        ink: Color,
    ) -> El {
        let p = self.palette;
        let (val, unit) = split_speed_parts(rate);
        let size = if val.len() > 6 {
            tk::TEXT_TRAFFIC_RATE_LONG
        } else {
            tk::TEXT_TRAFFIC_RATE
        };
        let rate_ink = p.text_primary.over(p.text_muted, tk::HOME_RATE_INK_MIX);
        let muted = color(p.text_muted);
        col()
            .min_w(0.)
            .gap(tk::GAP_INLINE)
            .child(
                row()
                    .items_center()
                    .gap(tk::GAP_INLINE)
                    .child(icon_el(ic, tk::TEXT_LABEL, ink))
                    .child(label(title, tk::TEXT_BODY, 400., muted)),
            )
            .child(
                row()
                    .items_baseline()
                    .gap(tk::GAP_INLINE)
                    .h(tk::HOME_RATE_LINE_H)
                    .child(
                        label(val, size, 600., color(rate_ink))
                            .shrink()
                            .truncate_fade(),
                    )
                    .child(label(unit, tk::TEXT_BODY, 400., muted)),
            )
            .child(
                label(
                    format!("{} {}", self.strings.home_total_prefix, format_bytes(total)),
                    tk::TEXT_SMALL,
                    400.,
                    muted,
                )
                .truncate_fade(),
            )
    }

    pub(super) fn home_traffic(&self, inner: f32, inset: f32) -> El {
        let s = self.client;
        let p = self.palette;
        let t = self.strings;
        let latest = s.data.traffic.latest().unwrap_or_default();
        let down = self.traffic_metric(
            &icons::DOWNLOAD,
            t.home_download,
            latest.down,
            s.data.connections.download_total,
            color(readable(p.colors.chart_download, &[p.surface], 4.5)),
        );
        let up = self.traffic_metric(
            &icons::UPLOAD,
            t.home_upload,
            latest.up,
            s.data.connections.upload_total,
            color(p.colors.chart_upload),
        );
        let split = inner
            >= tk::HOME_RAIL_W + tk::SECTION_GAP + 2. * tk::QUICK_NODE_MIN_W + tk::GAP_COMPACT;
        let metrics = if !split && inner >= tk::TRAFFIC_PAIR_W {
            row()
                .gap(tk::GAP_TOOLBAR)
                .child(down.flex_basis(0.).grow(1.))
                .child(up.flex_basis(0.).grow(1.))
        } else {
            col()
                .gap(tk::GAP_TOOLBAR)
                .justify_center()
                .child(down)
                .child(
                    up.border_sides([1., 0., 0., 0.], p.hairline())
                        .pt(tk::GAP_TOOLBAR),
                )
        };
        let body = if split {
            row()
                .w_full()
                .gap(tk::SECTION_GAP)
                .child(
                    self.traffic_chart(inner - tk::HOME_RAIL_W - tk::SECTION_GAP)
                        .flex_basis(0.)
                        .grow(1.)
                        .min_w(0.),
                )
                .child(
                    metrics
                        .w(tk::HOME_RAIL_W)
                        .pl(tk::CARD_PX)
                        .border_sides([0., 0., 0., 1.], p.hairline()),
                )
        } else {
            col()
                .w_full()
                .gap(tk::GAP_TOOLBAR)
                .child(
                    metrics
                        .w_full()
                        .pb(tk::GAP_TOOLBAR)
                        .border_sides([0., 0., 1., 0.], p.hairline()),
                )
                .child(self.traffic_chart(inner).w_full())
        };
        card(p)
            .key("home-traffic")
            .px(inset)
            .py(tk::ROW_PY)
            .child(body)
    }
}
