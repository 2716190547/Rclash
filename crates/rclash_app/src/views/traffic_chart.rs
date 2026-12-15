use gpui::{
    fill, linear_color_stop, linear_gradient, point, px, size, AnyElement, App, Bounds, Corners,
    Edges, ElementId, Font, FontWeight, Hsla, IntoElement, PathBuilder, Pixels, Point,
    SharedString, TextAlign, TextRun, Window,
};
use gpui_component::plot::{
    tooltip::{CrossLine, Dot, Tooltip, TooltipState},
    Plot, PlotElement,
};
use rclash_core::buffers::{TrafficHistory, TRAFFIC_HISTORY_CAP};
use rclash_core::formatting::format_speed;
use rclash_core::i18n::I18nStrings;

use crate::{platform, tokens as tk};

#[derive(Clone, Debug)]
pub struct TrafficSamplePoint {
    pub age_secs: u64,
    pub down_bps: u64,
    pub up_bps: u64,
}

pub struct TrafficChart {
    id: ElementId,
    points: Vec<TrafficSamplePoint>,
    download_color: Hsla,
    upload_color: Hsla,
    grid_color: Hsla,
    baseline_color: Hsla,
    label_color: Hsla,
    surface_color: Hsla,
    i18n: &'static I18nStrings,
    is_dark: bool,
    zoom: f32,
}

impl TrafficChart {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: impl Into<ElementId>,
        history: &TrafficHistory,
        download_color: Hsla,
        upload_color: Hsla,
        grid_color: Hsla,
        baseline_color: Hsla,
        label_color: Hsla,
        surface_color: Hsla,
        i18n: &'static I18nStrings,
        is_dark: bool,
        zoom: f32,
    ) -> Self {
        let latest = history.latest().unwrap_or_default().timestamp_secs;
        let mut points: Vec<TrafficSamplePoint> = Vec::with_capacity(history.len());
        for sample in history.samples() {
            let age_secs = latest.saturating_sub(sample.timestamp_secs);
            if age_secs > TRAFFIC_HISTORY_CAP as u64 {
                continue;
            }
            // Use the last reading for each second, including after a clock adjustment.
            while points.last().is_some_and(|p| p.age_secs <= age_secs) {
                points.pop();
            }
            points.push(TrafficSamplePoint {
                age_secs,
                up_bps: sample.up,
                down_bps: sample.down,
            });
        }
        Self {
            id: id.into(),
            points,
            download_color,
            upload_color,
            grid_color,
            baseline_color,
            label_color,
            surface_color,
            i18n,
            is_dark,
            zoom,
        }
    }

    fn time_label(&self, age: u64) -> SharedString {
        if age == 0 {
            self.i18n.home_now.into()
        } else {
            self.i18n
                .home_seconds_ago
                .replace("{}", &age.to_string())
                .into()
        }
    }

    fn y_ceiling(&self) -> f64 {
        let max_bps = self
            .points
            .iter()
            .flat_map(|p| [p.down_bps, p.up_bps])
            .max()
            .unwrap_or(0) as f64;
        nice_axis_ceiling(max_bps)
    }

    fn plot_rect(&self, bounds: Bounds<Pixels>) -> (f32, f32, f32, f32) {
        let left = bounds.left().as_f32() + 2.0;
        let right = (bounds.right().as_f32() - tk::TRAFFIC_AXIS_W * self.zoom).max(left + 1.0);
        let top = bounds.top().as_f32() + tk::ROW_PY * self.zoom;
        let bottom =
            (bounds.bottom().as_f32() - tk::TRAFFIC_TIME_AXIS_H * self.zoom).max(top + 1.0);
        (left, top, right, bottom)
    }

    fn map_points(&self, bounds: Bounds<Pixels>, y_max: f64) -> (Vec<Point<f32>>, Vec<Point<f32>>) {
        let (left, top, right, bottom) = self.plot_rect(bounds);
        let width = (right - left).max(1.0);
        let height = (bottom - top).max(1.0);
        let n = self.points.len();
        if n == 0 {
            return (Vec::new(), Vec::new());
        }

        let mut down_pts = Vec::with_capacity(n);
        let mut up_pts = Vec::with_capacity(n);
        for pt in &self.points {
            let x = right - width * pt.age_secs as f32 / TRAFFIC_HISTORY_CAP as f32;
            let down_ratio = (pt.down_bps as f64 / y_max).clamp(0.0, 1.0) as f32;
            let up_ratio = (pt.up_bps as f64 / y_max).clamp(0.0, 1.0) as f32;
            down_pts.push(point(x, bottom - down_ratio * height));
            up_pts.push(point(x, bottom - up_ratio * height));
        }
        (down_pts, up_pts)
    }
}

impl IntoElement for TrafficChart {
    type Element = PlotElement<Self>;

    fn into_element(self) -> Self::Element {
        PlotElement::new(self)
    }
}

impl Plot for TrafficChart {
    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn interactive(&self) -> bool {
        true
    }

    fn paint(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let (left, top, right, bottom) = self.plot_rect(bounds);
        let mid_y = top + (bottom - top) * 0.5;
        let y_max = self.y_ceiling();

        // Subtle dashed horizontal gridlines (top & mid) + solid baseline
        paint_dashed_hline(left, right, top, 3.0, 4.0, self.grid_color, window);
        paint_dashed_hline(left, right, mid_y, 3.0, 4.0, self.grid_color, window);
        window.paint_quad(fill(
            Bounds::new(
                point(px(left), px(bottom - 0.5)),
                size(px(right - left), px(1.0)),
            ),
            self.baseline_color,
        ));

        // Labels sit outside the shared paint and hit-test rectangle.
        let font_size = px(tk::TEXT_SMALL * self.zoom);
        for (y, text) in [
            (top, format_axis_speed(y_max)),
            (mid_y, format_axis_speed(y_max * 0.5)),
            (bottom, "0".into()),
        ] {
            paint_axis_label(
                text,
                point(bounds.right().as_f32(), y - font_size.as_f32() * 0.5),
                1.,
                font_size,
                self.label_color,
                window,
                cx,
            );
        }
        let width = right - left;
        let tick_w = tk::TRAFFIC_TIME_TICK_W * self.zoom;
        let steps = if width >= tick_w * 4. {
            4
        } else if width >= tick_w * 2. {
            2
        } else {
            1
        };
        for i in 0..=steps {
            let age = TRAFFIC_HISTORY_CAP * (steps - i) / steps;
            let x = left + width * i as f32 / steps as f32;
            let alignment = if i == 0 {
                0.
            } else if i == steps {
                1.
            } else {
                0.5
            };
            paint_axis_label(
                self.time_label(age as u64),
                point(x, bottom + tk::GAP_TOOLBAR * self.zoom),
                alignment,
                font_size,
                self.label_color,
                window,
                cx,
            );
        }
        let (down_pts, up_pts) = self.map_points(bounds, y_max);

        // 1. Download vertical gradient area fill
        let max_down_bps = self.points.iter().map(|p| p.down_bps).max().unwrap_or(0);
        if down_pts.len() >= 2 && max_down_bps > 0 {
            let down_controls = monotone_cubic_controls(&down_pts);
            let mut area = PathBuilder::fill();
            area.move_to(point(px(down_pts[0].x), px(down_pts[0].y)));
            for (i, (c1, c2)) in down_controls.iter().enumerate() {
                let p2 = down_pts[i + 1];
                area.cubic_bezier_to(
                    point(px(p2.x), px(p2.y)),
                    point(px(c1.x), px(c1.y)),
                    point(px(c2.x), px(c2.y)),
                );
            }
            area.line_to(point(px(down_pts[down_pts.len() - 1].x), px(bottom)));
            area.line_to(point(px(down_pts[0].x), px(bottom)));
            area.close();
            if let Ok(path) = area.build() {
                let top_alpha = if self.is_dark { 0.24 } else { 0.20 };
                let gradient = linear_gradient(
                    180.0,
                    linear_color_stop(self.download_color.opacity(top_alpha), 0.0),
                    linear_color_stop(self.download_color.opacity(0.0), 1.0),
                );
                window.paint_path(path, gradient);
            }
        }

        // 2. Upload line (secondary, 1.25px, no fill)
        if let Some(up_path) = build_monotone_stroke_path(&up_pts, 1.25) {
            window.paint_path(up_path, self.upload_color);
        }

        // 3. Download line (primary, 1.85px)
        if let Some(down_path) = build_monotone_stroke_path(&down_pts, 1.85) {
            window.paint_path(down_path, self.download_color);
        }

        // 4. Clean single-layer endpoint dots only when live traffic is non-zero
        let (show_down_dot, show_up_dot) = endpoint_dot_visibility(self.points.last());
        if show_down_dot {
            if let Some(&last_down) = down_pts.last() {
                let dot_size = 5.5;
                let mut core = fill(
                    Bounds::new(
                        point(
                            px(last_down.x - dot_size * 0.5),
                            px(last_down.y - dot_size * 0.5),
                        ),
                        size(px(dot_size), px(dot_size)),
                    ),
                    self.download_color,
                );
                core.corner_radii = Corners::all(px(dot_size * 0.5));
                core.border_widths = Edges::all(px(1.25));
                core.border_color = self.surface_color;
                window.paint_quad(core);
            }
        }

        if show_up_dot {
            if let Some(&last_up) = up_pts.last() {
                let dot_size = 4.5;
                let mut up_dot = fill(
                    Bounds::new(
                        point(
                            px(last_up.x - dot_size * 0.5),
                            px(last_up.y - dot_size * 0.5),
                        ),
                        size(px(dot_size), px(dot_size)),
                    ),
                    self.upload_color,
                );
                up_dot.corner_radii = Corners::all(px(dot_size * 0.5));
                up_dot.border_widths = Edges::all(px(1.0));
                up_dot.border_color = self.surface_color;
                window.paint_quad(up_dot);
            }
        }
    }

    fn tooltip_state(
        &self,
        position: Point<Pixels>,
        bounds: Bounds<Pixels>,
        _cx: &App,
    ) -> Option<TooltipState> {
        if self.points.is_empty() {
            return None;
        }
        let local_bounds = Bounds::new(point(px(0.0), px(0.0)), bounds.size);
        let (left, _, right, bottom) = self.plot_rect(local_bounds);
        if position.x.as_f32() > right + tk::TITLE_GAP * self.zoom
            || position.y.as_f32() > bottom + tk::TITLE_GAP * self.zoom
        {
            return None;
        }
        let width = (right - left).max(1.0);
        let age = ((right - position.x.as_f32()) / width * TRAFFIC_HISTORY_CAP as f32)
            .round()
            .max(0.) as u64;
        let idx = self.points.iter().position(|point| point.age_secs == age)?;

        let y_max = self.y_ceiling();
        let (down_pts, up_pts) = self.map_points(local_bounds, y_max);
        let d_pt = down_pts.get(idx)?;
        let u_pt = up_pts.get(idx)?;

        Some(TooltipState::new(
            idx,
            point(px(d_pt.x), position.y),
            vec![point(px(d_pt.x), px(d_pt.y)), point(px(u_pt.x), px(u_pt.y))],
        ))
    }

    fn tooltip(
        &self,
        state: &TooltipState,
        cursor: Point<Pixels>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Option<AnyElement> {
        let pt = self.points.get(state.index)?;
        let colors = [self.download_color, self.upload_color];
        let dots = state.dots.iter().enumerate().map(|(i, p)| {
            Dot::new(*p)
                .size(px(7.0))
                .halo(px(16.0))
                .stroke(self.surface_color)
                .fill(colors[i.min(1)])
        });
        let tooltip = Tooltip::new(cursor, bounds.size)
            .gap(px(8.0))
            .title(self.time_label(pt.age_secs))
            .cross_line(CrossLine::new(state.cross_line).height(bounds.size.height.as_f32()))
            .dots(dots)
            .row(
                self.download_color,
                self.i18n.home_download,
                format_speed(pt.down_bps),
            )
            .row(
                self.upload_color,
                self.i18n.home_upload,
                format_speed(pt.up_bps),
            );
        Some(tooltip.into_any_element())
    }
}

/// Returns `(show_down_dot, show_up_dot)` for the latest traffic sample.
/// Idle/zero samples hide endpoint dots so the baseline remains clean.
pub fn endpoint_dot_visibility(last_sample: Option<&TrafficSamplePoint>) -> (bool, bool) {
    match last_sample {
        Some(sample) => (sample.down_bps > 0, sample.up_bps > 0),
        None => (false, false),
    }
}

fn paint_dashed_hline(
    left: f32,
    right: f32,
    y: f32,
    dash: f32,
    gap: f32,
    color: Hsla,
    window: &mut Window,
) {
    let mut x = left;
    while x < right {
        let seg_end = (x + dash).min(right);
        window.paint_quad(fill(
            Bounds::new(point(px(x), px(y - 0.5)), size(px(seg_end - x), px(1.0))),
            color,
        ));
        x += dash + gap;
    }
}

fn paint_axis_label(
    text: SharedString,
    anchor: Point<f32>,
    alignment: f32,
    font_size: Pixels,
    color: Hsla,
    window: &mut Window,
    cx: &mut App,
) {
    if text.is_empty() {
        return;
    }
    let font = Font {
        family: platform::DEFAULT_MONO_FONT.into(),
        weight: FontWeight::NORMAL,
        ..Default::default()
    };
    let run = TextRun {
        len: text.len(),
        font,
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let shaped = window
        .text_system()
        .shape_line(text, font_size, &[run], None);
    let origin = point(px(anchor.x) - shaped.width() * alignment, px(anchor.y));
    let _ = shaped.paint(origin, font_size, TextAlign::Right, None, window, cx);
}

fn build_monotone_stroke_path(pts: &[Point<f32>], stroke_width: f32) -> Option<gpui::Path> {
    if pts.len() < 2 {
        return None;
    }
    let controls = monotone_cubic_controls(pts);
    let mut builder = PathBuilder::stroke(px(stroke_width));
    builder.move_to(point(px(pts[0].x), px(pts[0].y)));
    for (i, (c1, c2)) in controls.iter().enumerate() {
        let p2 = pts[i + 1];
        builder.cubic_bezier_to(
            point(px(p2.x), px(p2.y)),
            point(px(c1.x), px(c1.y)),
            point(px(c2.x), px(c2.y)),
        );
    }
    builder.build().ok()
}

/// Computes Fritsch-Carlson monotone cubic Bezier control point pairs `(c1, c2)`
/// for each segment `i..i+1`, eliminating overshoot past local extrema.
pub fn monotone_cubic_controls(pts: &[Point<f32>]) -> Vec<(Point<f32>, Point<f32>)> {
    let n = pts.len();
    if n < 2 {
        return Vec::new();
    }
    let mut d = Vec::with_capacity(n - 1);
    for i in 0..n - 1 {
        let dx = pts[i + 1].x - pts[i].x;
        if dx.abs() <= 1e-6 {
            d.push(0.0);
        } else {
            d.push((pts[i + 1].y - pts[i].y) / dx);
        }
    }

    let mut m = vec![0.0_f32; n];
    m[0] = d[0];
    m[n - 1] = d[n - 2];
    for i in 1..n - 1 {
        if d[i - 1] * d[i] <= 0.0 {
            m[i] = 0.0;
        } else {
            m[i] = 0.5 * (d[i - 1] + d[i]);
        }
    }

    for i in 0..n - 1 {
        if d[i].abs() < 1e-9 {
            m[i] = 0.0;
            m[i + 1] = 0.0;
        } else {
            let a = m[i] / d[i];
            let b = m[i + 1] / d[i];
            let sq = a * a + b * b;
            if sq > 9.0 {
                let tau = 3.0 / sq.sqrt();
                m[i] = tau * a * d[i];
                m[i + 1] = tau * b * d[i];
            }
        }
    }

    let mut controls = Vec::with_capacity(n - 1);
    for i in 0..n - 1 {
        let dx = (pts[i + 1].x - pts[i].x) / 3.0;
        let lo_y = pts[i].y.min(pts[i + 1].y);
        let hi_y = pts[i].y.max(pts[i + 1].y);
        let c1 = point(pts[i].x + dx, (pts[i].y + m[i] * dx).clamp(lo_y, hi_y));
        let c2 = point(
            pts[i + 1].x - dx,
            (pts[i + 1].y - m[i + 1] * dx).clamp(lo_y, hi_y),
        );
        controls.push((c1, c2));
    }
    controls
}

pub fn nice_axis_ceiling(max_bps: f64) -> f64 {
    const KB: f64 = 1024.0;
    const STEPS: &[f64] = &[1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0];
    if max_bps <= KB {
        return KB;
    }
    let mut unit = KB;
    for _ in 0..4 {
        for &step in STEPS {
            let candidate = step * unit;
            if candidate >= max_bps {
                return candidate;
            }
        }
        unit *= 1024.0;
    }
    max_bps
}

pub fn format_axis_speed(bps: f64) -> SharedString {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let fmt = |val: f64, unit: &str| -> SharedString {
        if (val - val.round()).abs() < 0.05 {
            format!("{:.0} {unit}", val.round()).into()
        } else {
            format!("{val:.1} {unit}").into()
        }
    };
    if bps >= GB {
        fmt(bps / GB, "GB/s")
    } else if bps >= MB {
        fmt(bps / MB, "MB/s")
    } else if bps >= KB {
        fmt(bps / KB, "KB/s")
    } else {
        format!("{:.0} B/s", bps.max(0.0)).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monotone_cubic_never_overshoots_on_spike_to_zero() {
        let pts = vec![
            point(0.0, 100.0),
            point(10.0, 20.0),
            point(20.0, 100.0),
            point(30.0, 100.0),
        ];
        let controls = monotone_cubic_controls(&pts);
        assert_eq!(controls.len(), 3);
        for (i, (c1, c2)) in controls.iter().enumerate() {
            let lo = pts[i].y.min(pts[i + 1].y);
            let hi = pts[i].y.max(pts[i + 1].y);
            assert!(
                c1.y >= lo && c1.y <= hi,
                "c1.y={} out of [{lo}, {hi}]",
                c1.y
            );
            assert!(
                c2.y >= lo && c2.y <= hi,
                "c2.y={} out of [{lo}, {hi}]",
                c2.y
            );
        }
    }

    #[test]
    fn nice_axis_ceiling_and_format_match_expected_steps() {
        assert_eq!(nice_axis_ceiling(0.0), 1024.0);
        assert_eq!(format_axis_speed(nice_axis_ceiling(0.0)), "1 KB/s");

        assert_eq!(nice_axis_ceiling(47_900.0), 51_200.0);
        assert_eq!(format_axis_speed(51_200.0), "50 KB/s");
        assert_eq!(format_axis_speed(25_600.0), "25 KB/s");

        assert_eq!(nice_axis_ceiling(1_500_000.0), 2_097_152.0);
        assert_eq!(format_axis_speed(2_097_152.0), "2 MB/s");
    }

    #[test]
    fn endpoint_dot_visibility_hides_dots_when_idle_or_zero() {
        assert_eq!(endpoint_dot_visibility(None), (false, false));
        let idle = TrafficSamplePoint {
            age_secs: 0,
            down_bps: 0,
            up_bps: 0,
        };
        assert_eq!(endpoint_dot_visibility(Some(&idle)), (false, false));

        let down_only = TrafficSamplePoint {
            age_secs: 1,
            down_bps: 1024,
            up_bps: 0,
        };
        assert_eq!(endpoint_dot_visibility(Some(&down_only)), (true, false));

        let up_only = TrafficSamplePoint {
            age_secs: 2,
            down_bps: 0,
            up_bps: 512,
        };
        assert_eq!(endpoint_dot_visibility(Some(&up_only)), (false, true));

        let both = TrafficSamplePoint {
            age_secs: 3,
            down_bps: 1024,
            up_bps: 512,
        };
        assert_eq!(endpoint_dot_visibility(Some(&both)), (true, true));
    }
}
