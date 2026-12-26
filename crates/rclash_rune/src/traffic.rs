use crate::{
    icons,
    shell::{tk, Page},
    ui::{alpha, card, color, icon_el, label, metric_digits, mono_label, Palette},
    Client,
};
use rclash_core::{
    buffers::TRAFFIC_HISTORY_CAP,
    formatting::{format_bytes, format_speed, split_speed_parts},
    i18n::I18nStrings,
    theme::readable,
    traffic_chart::{
        chart_samples, endpoint_dot_visibility, format_axis_speed, monotone_cubic_controls,
        nice_axis_ceiling, TrafficSamplePoint,
    },
};
use rune::{col, el, row, Color, El, LineCap, Path, Shape, ShapeGradient, StrokeStyle};
use std::f32::consts::TAU;

#[derive(Default)]
pub(super) struct ChartHover {
    region: rune::RetainedRegion,
    pub(super) age: Option<u64>,
}

impl ChartHover {
    fn set(&mut self, age: Option<u64>, tx: &mut rune::Tx) {
        if self.age == age {
            tx.live_only();
        } else {
            self.age = age;
            tx.retained_only(self.region.token());
        }
    }
}

fn time_label(t: &I18nStrings, age: u64) -> String {
    if age == 0 {
        t.home_now.to_owned()
    } else {
        t.home_seconds_ago.replace("{}", &age.to_string())
    }
}

fn sample_x(width: f32, age: u64) -> f32 {
    width * (1. - age as f32 / TRAFFIC_HISTORY_CAP as f32)
}

fn sample_y(height: f32, ceiling: f64, rate: u64) -> f32 {
    height * (1. - (rate as f64 / ceiling) as f32)
}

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
        shape = shape.stroke_styled(
            [[0., y], [width, y]],
            false,
            1.,
            StrokeStyle::new().with_dash_array([3., 4.]),
            alpha(p.text_muted, 0.10),
        );
    }
    shape = shape.segment([0., height], [width, height], 1., LineCap::Round, grid);
    let mut down = Vec::with_capacity(samples.len());
    let mut up = Vec::with_capacity(samples.len());
    for sample in samples {
        let x = sample_x(width, sample.age_secs);
        down.push([x, sample_y(height, ceiling, sample.down_bps)]);
        up.push([x, sample_y(height, ceiling, sample.up_bps)]);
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

// Only this overlay changes as the pointer crosses a sample.
fn hover_overlay(
    sample: &TrafficSamplePoint,
    width: f32,
    height: f32,
    ceiling: f64,
    p: Palette,
    t: &'static I18nStrings,
) -> El {
    let x = sample_x(width, sample.age_secs);
    let mut markers = Shape::new().stroke_styled(
        [[x, 0.], [x, height]],
        false,
        0.75,
        StrokeStyle::new().with_dash_array([1., 1.5]),
        alpha(p.text_muted, 0.42),
    );
    let tip_width = 152_f32.min(width);
    let gap = tk::GAP_TOOLBAR;
    let left = if x + gap + tip_width <= width {
        x + gap
    } else {
        (x - gap - tip_width).max(0.)
    };
    let mut tip = col()
        .absolute(left, gap)
        .w(tip_width)
        .padding(tk::GAP_COMPACT)
        .gap(tk::GAP_INLINE)
        .radius(p.sizes.radius)
        .fill(color(p.surface))
        .border(1., p.hairline())
        .shadow(2., 5., p.card_shadow())
        .child(label(
            time_label(t, sample.age_secs),
            p.sizes.text_small,
            600.,
            color(p.text_primary),
        ));
    for (title, rate, ink) in [
        (
            t.home_download,
            sample.down_bps,
            readable(p.colors.chart_download, &[p.surface], 4.5),
        ),
        (t.home_upload, sample.up_bps, p.colors.chart_upload),
    ] {
        let point = [x, sample_y(height, ceiling, rate)];
        for (radius, fill) in [
            (8., alpha(ink, 0.18)),
            (3.5, color(p.surface)),
            (2.75, color(ink)),
        ] {
            markers = markers.fill_path(&Path::arc(point, radius, 0., TAU).close(), fill);
        }
        tip = tip.child(
            row()
                .w_full()
                .items_center()
                .gap(tk::GAP_INLINE)
                .child(el().size(7., 7.).radius(3.5).fill(color(ink)))
                .child(
                    label(title, p.sizes.text_small, 400., color(p.text_muted))
                        .grow(1.)
                        .min_w(0.)
                        .truncate_fade(),
                )
                .child(label(
                    format_speed(rate),
                    p.sizes.text_small,
                    400.,
                    color(p.text_primary),
                )),
        );
    }
    el().w_full().h_full().shape(markers).child(tip)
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
        let plot_width = (width - tk::TRAFFIC_AXIS_W).max(1.);
        let samples = std::rc::Rc::new(samples);
        let points = samples.clone();
        let overlay = self
            .client
            .chart_hover
            .region
            .view("traffic-hover", move |s: &Client, cx| {
                let sample = s
                    .chart_hover
                    .age
                    .and_then(|age| points.iter().find(|pt| pt.age_secs == age));
                // Match the canvas after flex layout, including a resized chart or rail.
                let Some(pt) = sample else { return el() };
                let Some([w, h]) = cx.layout_size("traffic-cursor") else {
                    return el();
                };
                hover_overlay(pt, w, h, ceiling, p, t)
            })
            .absolute(0., 0.)
            .w_full()
            .h_full()
            .instant_changes();
        let palette = [
            p.surface,
            p.border,
            p.text_muted,
            p.colors.chart_download,
            p.colors.chart_upload,
        ]
        .map(|ink| ink.to_hex_u32());
        let plot = rune::memo("traffic-plot", (&samples, palette, p.is_dark), || {
            let samples = samples.clone();
            rune::canvas_with(move |dims, _| paint_chart(&samples, ceiling, dims, p))
                .w_full()
                .h_full()
        });
        let plot = el()
            .key("traffic-cursor")
            .w_full()
            .grow(1.)
            .child(plot)
            .child(overlay)
            .on_pointer_move_local(|s: &mut Client, pos, tx| {
                let age = ((1. - (pos.x / pos.w.max(1.)).clamp(0., 1.))
                    * TRAFFIC_HISTORY_CAP as f32)
                    .round() as u64;
                s.chart_hover.set(Some(age), tx);
            })
            .on_hover_change(|s: &mut Client, inside, tx| {
                if !inside {
                    s.chart_hover.set(None, tx);
                }
            });
        let axis_label =
            |value: String| label(value, p.sizes.text_small, 400., color(p.text_muted));
        let axis = col()
            .w(tk::TRAFFIC_AXIS_W)
            .items_end()
            .justify_between()
            .mt(tk::ROW_PY - p.sizes.text_label / 2.)
            .mb(tk::TRAFFIC_TIME_AXIS_H - p.sizes.text_label / 2.)
            .child(axis_label(format_axis_speed(ceiling)))
            .child(axis_label(format_axis_speed(ceiling * 0.5)))
            .child(axis_label("0".into()));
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
                axis_label(time_label(t, age as u64))
            }));
        let chart = row()
            .role("img")
            .label(t.home_traffic_chart)
            .grow(1.)
            .min_h(tk::TRAFFIC_CHART_H)
            .child(
                col()
                    .flex_basis(0.)
                    .grow(1.)
                    .min_w(0.)
                    .pt(tk::ROW_PY)
                    .child(plot)
                    .child(ticks),
            )
            .child(axis);
        col()
            .gap(tk::GAP_COMPACT)
            .child(row().items_center().h(p.sizes.control_h).child(label(
                t.home_traffic_chart,
                p.sizes.text_section,
                600.,
                color(p.text_primary),
            )))
            .child(chart.w_full())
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
        let rate_ink = color(readable(rate_ink, &[p.surface], 4.5));
        let muted = color(readable(p.text_muted, &[p.surface], 4.5));
        col()
            .min_w(0.)
            .gap(tk::GAP_INLINE)
            .child(
                row()
                    .items_center()
                    .gap(tk::GAP_INLINE)
                    .child(icon_el(ic, p.sizes.text_label, ink))
                    .child(label(title, p.sizes.text_body, 400., muted)),
            )
            .child(
                row()
                    .items_baseline()
                    .gap(tk::GAP_INLINE)
                    .h(tk::HOME_RATE_LINE_H)
                    .child(metric_digits(val, size, rate_ink).shrink().truncate_fade())
                    .child(label(unit, p.sizes.text_body, 400., muted)),
            )
            .child(
                row()
                    .items_baseline()
                    .gap(tk::GAP_INLINE)
                    .child(label(
                        self.strings.home_total_prefix,
                        p.sizes.text_small,
                        400.,
                        muted,
                    ))
                    .child(
                        mono_label(format_bytes(total), p.sizes.text_small, 400., muted)
                            .shrink()
                            .truncate_fade(),
                    ),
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
                .child(self.traffic_chart(inner).w_full().grow(1.))
        };
        card(p)
            .key("home-traffic")
            .padding(inset)
            .child(body.grow(1.))
    }
}
