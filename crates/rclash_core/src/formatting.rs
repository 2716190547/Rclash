fn compact_rate(bps: u64) -> (String, &'static str) {
    let mut num = bps as f64;
    let mut unit = "B";
    for next in ["KB", "MB", "GB", "TB", "PB", "EB"] {
        if num < 1024. {
            break;
        }
        num /= 1024.;
        unit = next;
    }
    // Leave room for the carry when rounding 99.95 to 100.
    let value = if num >= 99.95 {
        format!("{num:.0}")
    } else {
        format!("{num:.1}")
    };
    (value, unit)
}

fn format_rate_slot(bps: u64) -> String {
    let (value, unit) = compact_rate(bps);
    format!("{value:>5}{}", &unit[..1])
}

/// Nine monospaced cells per row keep the status item steady across unit changes.
pub fn format_speed_rows(up: u64, down: u64) -> [String; 2] {
    [('↑', up), ('↓', down)].map(|(arrow, rate)| {
        let (value, unit) = compact_rate(rate);
        format!("{arrow}{value:>4}{unit:>2}/s")
    })
}

/// Fixed-width speed string for macOS menu bar (`"↑  12.4K ↓  1.82M"` style, constant char width).
pub fn format_speed_fixed(up_bps: u64, down_bps: u64) -> String {
    format!(
        "↑{} ↓{}",
        format_rate_slot(up_bps),
        format_rate_slot(down_bps)
    )
}

pub fn format_speed(bps: u64) -> String {
    format!("{}/s", format_bytes(bps))
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    const TB: f64 = 1024.0 * 1024.0 * 1024.0 * 1024.0;
    let v = bytes as f64;
    if v >= TB {
        format!("{:.2} TB", v / TB)
    } else if v >= GB {
        format!("{:.2} GB", v / GB)
    } else if v >= MB {
        format!("{:.2} MB", v / MB)
    } else if v >= KB {
        format!("{:.1} KB", v / KB)
    } else {
        format!("{bytes} B")
    }
}

/// Compact human-readable byte count for status strips (e.g., `261 MB`, `8.1 MB`, `1.4 GB`).
pub fn format_bytes_compact(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    const TB: f64 = 1024.0 * 1024.0 * 1024.0 * 1024.0;
    let v = bytes as f64;
    if v >= TB {
        format!("{:.1} TB", v / TB)
    } else if v >= GB {
        format!("{:.1} GB", v / GB)
    } else if v >= 10.0 * MB {
        format!("{:.0} MB", v / MB)
    } else if v >= MB {
        format!("{:.1} MB", v / MB)
    } else if v >= KB {
        format!("{:.0} KB", v / KB)
    } else {
        format!("{bytes} B")
    }
}

pub fn format_delay(delay: Option<u32>) -> String {
    match delay {
        Some(ms) if ms > 0 => format!("{ms} ms"),
        _ => "—".to_string(),
    }
}

pub fn format_uptime(secs: u64) -> String {
    let days = secs / 86_400;
    let hours = (secs % 86_400) / 3_600;
    let mins = (secs % 3_600) / 60;
    let s = secs % 60;
    if days > 0 {
        format!("{days}d {hours:02}:{mins:02}:{s:02}")
    } else {
        format!("{hours:02}:{mins:02}:{s:02}")
    }
}

pub fn split_speed_parts(bps: u64) -> (String, &'static str) {
    let (val, unit) = split_bytes_parts(bps);
    let speed_unit = match unit {
        "TB" => "TB/s",
        "GB" => "GB/s",
        "MB" => "MB/s",
        "KB" => "KB/s",
        _ => "B/s",
    };
    (val, speed_unit)
}

/// Case-insensitive for ASCII, exact for other UTF-8 bytes. Callers decide how to trim.
pub fn contains_ignore_ascii_case(text: &str, query: &str) -> bool {
    query.is_empty()
        || text
            .as_bytes()
            .windows(query.len())
            .any(|part| part.eq_ignore_ascii_case(query.as_bytes()))
}

/// Returns true if a proxy entry name is an airport subscription metadata pseudo-node
/// (e.g., remaining traffic, expiration date, reset countdown, or website notice).
pub fn is_info_pseudo_node(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    const CN_KEYWORDS: &[&str] = &[
        "剩余流量",
        "套餐到期",
        "距离下次重置",
        "下次重置",
        "过期时间",
        "到期时间",
        "有效日期",
        "重置剩余",
        "官网",
        "最新地址",
        "流量:",
        "流量：",
        "到期:",
        "到期：",
        "重置:",
        "重置：",
        "防失联",
    ];
    if CN_KEYWORDS.iter().any(|kw| trimmed.contains(kw)) {
        return true;
    }
    const EN_KEYWORDS: &[&str] = &[
        "traffic",
        "expire",
        "expired",
        "reset in",
        "days left",
        "remaining",
    ];
    EN_KEYWORDS.iter().any(|kw| lower.contains(kw))
}

pub fn split_bytes_parts(bytes: u64) -> (String, &'static str) {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    const TB: f64 = 1024.0 * 1024.0 * 1024.0 * 1024.0;
    let v = bytes as f64;
    if v >= TB {
        (format!("{:.2}", v / TB), "TB")
    } else if v >= GB {
        (format!("{:.2}", v / GB), "GB")
    } else if v >= MB {
        (format!("{:.2}", v / MB), "MB")
    } else if v >= KB {
        (format!("{:.1}", v / KB), "KB")
    } else {
        (format!("{bytes}"), "B")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_rows_keep_direction_and_width() {
        assert_eq!(format_speed_rows(0, 1536), ["↑ 0.0 B/s", "↓ 1.5KB/s"]);
        for rate in [1023, 1024, 102_399, 1_048_575, 1_048_576, u64::MAX] {
            for row in format_speed_rows(rate, rate) {
                assert_eq!(row.chars().count(), 9);
            }
        }
    }

    #[test]
    fn fixed_speed_has_constant_character_count() {
        let samples = [
            (0, 0),
            (512, 1024),
            (12_700, 1_850_000),
            (999_999_999, 2_500_000_000),
        ];
        let widths: Vec<usize> = samples
            .iter()
            .map(|&(u, d)| format_speed_fixed(u, d).chars().count())
            .collect();
        assert!(widths.windows(2).all(|w| w[0] == w[1]));
    }

    #[test]
    fn uptime_and_split_parts_format_expected_values() {
        assert_eq!(format_uptime(0), "00:00:00");
        assert_eq!(format_uptime(754), "00:12:34");
        assert_eq!(format_uptime(94_530), "1d 02:15:30");

        assert_eq!(split_speed_parts(0), ("0".to_string(), "B/s"));
        assert_eq!(split_speed_parts(1536), ("1.5".to_string(), "KB/s"));
        assert_eq!(
            split_bytes_parts(212 * 1024 * 1024),
            ("212.00".to_string(), "MB")
        );
    }

    #[test]
    fn format_bytes_compact_rounds_cleanly() {
        assert_eq!(format_bytes_compact(512), "512 B");
        assert_eq!(format_bytes_compact(2048), "2 KB");
        assert_eq!(format_bytes_compact(8_500_000), "8.1 MB");
        assert_eq!(format_bytes_compact(261 * 1024 * 1024 + 115_000), "261 MB");
        assert_eq!(format_bytes_compact(1_500_000_000), "1.4 GB");
    }

    #[test]
    fn info_pseudo_node_filters_airport_metadata_entries() {
        assert!(is_info_pseudo_node("剩余流量：474.19 GB"));
        assert!(is_info_pseudo_node("套餐到期：2027-09-11"));
        assert!(is_info_pseudo_node("距离下次重置剩余：2 天"));
        assert!(is_info_pseudo_node("Traffic Remaining: 100GB"));
        assert!(is_info_pseudo_node("Expire: 2027-01-01"));
        assert!(!is_info_pseudo_node("自动选择"));
        assert!(!is_info_pseudo_node("美国凤凰城|高速下载"));
        assert!(!is_info_pseudo_node("新加坡1|高速下载|移动优化"));
        assert!(!is_info_pseudo_node("自定义-美国LA-Reality"));
    }
}

/// Fast background-safe index filter for 100k-scale rule tables without cloning `RuleEntry`s.
pub fn filter_rules_indices(rules: &[crate::models::RuleEntry], query: &str) -> Vec<usize> {
    let q = query.trim();
    if q.is_empty() {
        return (0..rules.len()).collect();
    }
    rules
        .iter()
        .enumerate()
        .filter(|(_, r)| {
            contains_ignore_ascii_case(&r.rule_type, q)
                || contains_ignore_ascii_case(&r.payload, q)
                || contains_ignore_ascii_case(&r.proxy, q)
        })
        .map(|(idx, _)| idx)
        .collect()
}
