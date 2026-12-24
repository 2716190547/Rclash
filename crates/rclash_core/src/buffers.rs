use crate::formatting::contains_ignore_ascii_case;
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
            items: VecDeque::new(),
        }
    }

    pub fn push(&mut self, entry: LogEntry) {
        self.push_filtered(entry, None, LogLevel::Debug, "");
    }

    /// Returns whether an existing filtered view gained or lost a row.
    pub fn push_filtered(
        &mut self,
        entry: LogEntry,
        mut view: Option<&mut Arc<VecDeque<Arc<LogEntry>>>>,
        level: LogLevel,
        query: &str,
    ) -> bool {
        let mut changed = false;
        if self.items.len() == self.capacity {
            let oldest = self.items.pop_front().unwrap();
            if let Some(rows) = view.as_deref_mut() {
                if rows.front().is_some_and(|row| Arc::ptr_eq(row, &oldest)) {
                    Arc::make_mut(rows).pop_front();
                    changed = true;
                }
            }
        }
        let entry = Arc::new(entry);
        if let Some(rows) = view {
            if matches_log(&entry, level, query) {
                Arc::make_mut(rows).push_back(entry.clone());
                changed = true;
            }
        }
        self.items.push_back(entry);
        changed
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

    pub fn filtered(&self, level: LogLevel, query: &str) -> VecDeque<Arc<LogEntry>> {
        self.items
            .iter()
            .filter(|e| matches_log(e, level, query))
            .cloned()
            .collect()
    }

    pub fn snapshot_filtered(&self, level: LogLevel, query: &str) -> Self {
        Self {
            capacity: self.capacity,
            items: self.filtered(level, query),
        }
    }
}

pub fn matches_log(entry: &LogEntry, level: LogLevel, query: &str) -> bool {
    entry.level <= level && contains_ignore_ascii_case(&entry.payload, query.trim())
}

const SECRET_MARKERS: [&str; 10] = [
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

/// Fast zero-allocation check for whether `redact_secrets` may modify `input`.
pub fn may_contain_secret(input: &str) -> bool {
    input.contains("://")
        || SECRET_MARKERS
            .iter()
            .any(|marker| contains_ignore_ascii_case(input, marker))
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
    let mut best: Option<MarkerMatch> = None;
    for m in SECRET_MARKERS {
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
    fn incremental_log_view_matches_full_filter_across_evictions() {
        let mut logs = LogBuffer::new(3);
        let mut view = Arc::new(VecDeque::new());
        for (i, payload) in ["hello", "SKIP", "Hello", "HELLO", "skip", "skip", "skip"]
            .iter()
            .enumerate()
        {
            let entry = LogEntry {
                level: if i == 2 {
                    LogLevel::Debug
                } else {
                    LogLevel::Info
                },
                payload: payload.to_string(),
                timestamp_secs: i as u64,
            };
            let changed = logs.push_filtered(entry, Some(&mut view), LogLevel::Info, " HeL ");
            assert_eq!(changed, matches!(i, 0 | 3 | 6));
            assert_eq!(*view, logs.filtered(LogLevel::Info, "hel"));
        }
        assert!(view.is_empty());
    }

    #[test]
    fn filtered_snapshot_is_independent_of_later_log_pushes() {
        let mut logs = LogBuffer::new(4);
        for (level, payload) in [
            (LogLevel::Error, "error"),
            (LogLevel::Warning, "warning"),
            (LogLevel::Info, "info"),
            (LogLevel::Debug, "debug"),
        ] {
            logs.push(LogEntry {
                level,
                payload: payload.into(),
                ..Default::default()
            });
        }
        let mut paused = logs.snapshot_filtered(LogLevel::Info, "");
        logs.push(LogEntry {
            level: LogLevel::Error,
            payload: "new".into(),
            ..Default::default()
        });
        assert_eq!(paused.len(), 3);
        assert_eq!(
            paused
                .filtered(LogLevel::Debug, "")
                .iter()
                .map(|entry| entry.payload.as_str())
                .collect::<Vec<_>>(),
            ["error", "warning", "info"]
        );
        paused.push(LogEntry {
            level: LogLevel::Warning,
            payload: "paused".into(),
            ..Default::default()
        });
        assert_eq!(logs.len(), 4);
        assert_eq!(paused.len(), 4);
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
