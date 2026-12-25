//! Renderer-independent traffic history and chart geometry.
use crate::buffers::{TrafficHistory, TRAFFIC_HISTORY_CAP};

#[derive(Clone, Debug, Hash)]
pub struct TrafficSamplePoint {
    pub age_secs: u64,
    pub down_bps: u64,
    pub up_bps: u64,
}

pub fn chart_samples(history: &TrafficHistory) -> Vec<TrafficSamplePoint> {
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
    points
}

/// Returns `(show_down_dot, show_up_dot)` for the latest traffic sample.
/// Idle/zero samples hide endpoint dots so the baseline remains clean.
pub fn endpoint_dot_visibility(last_sample: Option<&TrafficSamplePoint>) -> (bool, bool) {
    match last_sample {
        Some(sample) => (sample.down_bps > 0, sample.up_bps > 0),
        None => (false, false),
    }
}

/// Computes Fritsch-Carlson monotone cubic Bezier control point pairs `(c1, c2)`
/// for each segment `i..i+1`, eliminating overshoot past local extrema.
pub fn monotone_cubic_controls(pts: &[[f32; 2]]) -> Vec<([f32; 2], [f32; 2])> {
    let point = |x, y| [x, y];
    let n = pts.len();
    if n < 2 {
        return Vec::new();
    }
    let mut d = Vec::with_capacity(n - 1);
    for i in 0..n - 1 {
        let dx = pts[i + 1][0] - pts[i][0];
        if dx.abs() <= 1e-6 {
            d.push(0.0);
        } else {
            d.push((pts[i + 1][1] - pts[i][1]) / dx);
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
        let dx = (pts[i + 1][0] - pts[i][0]) / 3.0;
        let lo_y = pts[i][1].min(pts[i + 1][1]);
        let hi_y = pts[i][1].max(pts[i + 1][1]);
        let c1 = point(pts[i][0] + dx, (pts[i][1] + m[i] * dx).clamp(lo_y, hi_y));
        let c2 = point(
            pts[i + 1][0] - dx,
            (pts[i + 1][1] - m[i + 1] * dx).clamp(lo_y, hi_y),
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

pub fn format_axis_speed(bps: f64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let fmt = |val: f64, unit: &str| -> String {
        if (val - val.round()).abs() < 0.05 {
            format!("{:.0} {unit}", val.round())
        } else {
            format!("{val:.1} {unit}")
        }
    };
    if bps >= GB {
        fmt(bps / GB, "GB/s")
    } else if bps >= MB {
        fmt(bps / MB, "MB/s")
    } else if bps >= KB {
        fmt(bps / KB, "KB/s")
    } else {
        format!("{:.0} B/s", bps.max(0.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::TrafficSample;

    #[test]
    fn chart_keeps_real_time_gaps_and_the_last_reading_per_second() {
        let mut history = TrafficHistory::default();
        for (timestamp_secs, down) in [(1, 9), (50, 1), (50, 2), (65, 3), (64, 4), (70, 0)] {
            history.push(TrafficSample {
                timestamp_secs,
                down,
                ..Default::default()
            });
        }
        let points = chart_samples(&history);
        let readings: Vec<_> = points.iter().map(|p| (p.age_secs, p.down_bps)).collect();
        assert_eq!(readings, [(20, 2), (6, 4), (0, 0)]);
        assert_eq!(endpoint_dot_visibility(points.last()), (false, false));
    }
}
