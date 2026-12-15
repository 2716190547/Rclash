use crate::models::{LogEntry, LogLevel, TrafficSample};
use std::collections::VecDeque;
use std::sync::Arc;

pub const TRAFFIC_HISTORY_CAP: usize = 60;
pub const LOG_BUFFER_CAP: usize = 5_000;

/// Fixed-capacity 60-second ring buffer for traffic chart samples.
#[derive(Debug, Clone)]
pub struct TrafficHistory {
    capacity: usize,
    items: VecDeque<TrafficSample>,
}

impl Default for TrafficHistory {
    fn default() -> Self {
        Self::new(TRAFFIC_HISTORY_CAP)
    }
}

impl TrafficHistory {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            items: VecDeque::with_capacity(capacity.max(1)),
        }
    }

    pub fn push(&mut self, sample: TrafficSample) {
        if self.items.len() == self.capacity {
            self.items.pop_front();
        }
        self.items.push_back(sample);
    }

    pub fn samples(&self) -> impl Iterator<Item = &TrafficSample> {
        self.items.iter()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn latest(&self) -> Option<TrafficSample> {
        self.items.back().copied()
    }

    pub fn peak_bps(&self) -> u64 {
        self.items
            .iter()
            .map(|s| s.up.max(s.down))
            .max()
            .unwrap_or(0)
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    pub fn clear_and_shrink(&mut self) {
        self.items.clear();
        self.items.shrink_to_fit();
    }
}

/// Fixed-capacity 5,000-entry ring buffer for Mihomo logs.
#[derive(Debug, Clone)]
pub struct LogBuffer {
    capacity: usize,
    items: VecDeque<Arc<LogEntry>>,
}

impl Default for LogBuffer {
    fn default() -> Self {
        Self::new(LOG_BUFFER_CAP)
    }
}

impl LogBuffer {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            items: VecDeque::with_capacity(capacity.max(1)),
        }
    }

    pub fn push(&mut self, entry: LogEntry) {
        if self.items.len() == self.capacity {
            self.items.pop_front();
        }
        self.items.push_back(Arc::new(entry));
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    pub fn clear_and_shrink(&mut self) {
        self.items.clear();
        self.items.shrink_to_fit();
    }

    pub fn filtered(&self, level: LogLevel, query: &str) -> Vec<Arc<LogEntry>> {
        let q = query.trim().to_ascii_lowercase();
        let rank = |l: LogLevel| -> u8 {
            match l {
                LogLevel::Silent => 0,
                LogLevel::Error => 1,
                LogLevel::Warning => 2,
                LogLevel::Info => 3,
                LogLevel::Debug => 4,
            }
        };
        let max_rank = rank(level);
        self.items
            .iter()
            .filter(|entry| rank(entry.level) <= max_rank)
            .filter(|entry| q.is_empty() || entry.payload.to_ascii_lowercase().contains(&q))
            .cloned()
            .collect()
    }
}

/// Redacts bearer tokens, URL query secrets, basic-auth URLs, and password fields before logging or copying.
pub fn redact_secrets(input: &str) -> String {
    let url_redacted = redact_url_userinfo(input);
    let mut out = String::with_capacity(url_redacted.len());
    let mut rest = url_redacted.as_str();
    while !rest.is_empty() {
        let lower = rest.to_ascii_lowercase();
        if let Some(pos) = find_next_secret_marker(&lower) {
            let (before, after_pos) = rest.split_at(pos.start);
            out.push_str(before);
            let marker = &after_pos[..pos.prefix_len];
            out.push_str(marker);
            out.push_str("[REDACTED]");
            let value_start = &after_pos[pos.prefix_len..];
            let end = value_start
                .find(|c: char| c.is_whitespace() || matches!(c, '&' | '"' | '\'' | ',' | ';'))
                .unwrap_or(value_start.len());
            rest = &value_start[end..];
        } else {
            out.push_str(rest);
            break;
        }
    }
    out
}

fn redact_url_userinfo(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(scheme_pos) = rest.find("://") {
        let after_scheme = &rest[scheme_pos + 3..];
        let authority_end = after_scheme
            .find(|c: char| c.is_whitespace() || matches!(c, '/' | '?' | '#' | '"' | '\''))
            .unwrap_or(after_scheme.len());
        let authority = &after_scheme[..authority_end];
        if let Some(at_pos) = authority.rfind('@') {
            out.push_str(&rest[..scheme_pos + 3]);
            out.push_str("[REDACTED]@");
            out.push_str(&after_scheme[at_pos + 1..authority_end]);
            rest = &after_scheme[authority_end..];
        } else {
            out.push_str(&rest[..scheme_pos + 3 + authority_end]);
            rest = &after_scheme[authority_end..];
        }
    }
    out.push_str(rest);
    out
}

struct MarkerMatch {
    start: usize,
    prefix_len: usize,
}

fn find_next_secret_marker(lower: &str) -> Option<MarkerMatch> {
    let markers = [
        "authorization: bearer ",
        "authorization: basic ",
        "bearer ",
        "token=",
        "secret=",
        "password=",
        "key=",
        "auth=",
        "pass=",
        "api_key=",
    ];
    let mut best: Option<MarkerMatch> = None;
    for m in markers {
        if let Some(idx) = lower.find(m) {
            if best.as_ref().is_none_or(|b| idx < b.start) {
                best = Some(MarkerMatch {
                    start: idx,
                    prefix_len: m.len(),
                });
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_buffers_enforce_capacity() {
        let mut traffic = TrafficHistory::default();
        for i in 0..80 {
            traffic.push(TrafficSample {
                up: i,
                down: i * 2,
                timestamp_secs: i,
            });
        }
        assert_eq!(traffic.len(), TRAFFIC_HISTORY_CAP);
        assert_eq!(traffic.samples().next().unwrap().up, 20);
        assert_eq!(traffic.latest().unwrap().up, 79);

        let mut logs = LogBuffer::default();
        for i in 0..5_200 {
            logs.push(LogEntry {
                level: LogLevel::Info,
                payload: format!("line {i}"),
                timestamp_secs: i as u64,
            });
        }
        assert_eq!(logs.len(), LOG_BUFFER_CAP);
    }

    #[test]
    fn redact_secrets_masks_tokens() {
        let raw = "Authorization: Bearer abc12345 url=https://user:s3cr3t@ex.com?token=xyz999&key=k123&foo=1 secret=mysec";
        let redacted = redact_secrets(raw);
        assert!(!redacted.contains("abc12345"));
        assert!(!redacted.contains("s3cr3t"));
        assert!(!redacted.contains("xyz999"));
        assert!(!redacted.contains("k123"));
        assert!(!redacted.contains("mysec"));
        assert!(redacted.contains("foo=1"));
        assert!(redacted.contains("https://[REDACTED]@ex.com"));
    }
}
