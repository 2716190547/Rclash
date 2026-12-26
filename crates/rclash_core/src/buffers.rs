use crate::formatting::contains_ignore_ascii_case;
use crate::models::{LogEntry, LogLevel, TrafficSample};
use std::borrow::Cow;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

pub const TRAFFIC_HISTORY_CAP: usize = 60;
pub const LOG_BUFFER_CAP: usize = 5_000;

const STDERR_TAIL_LIMIT: usize = 4096;

#[derive(Clone, Default)]
pub struct StderrTail(Arc<Mutex<VecDeque<u8>>>);

impl StderrTail {
    pub fn push(&self, chunk: &[u8]) {
        let Ok(mut bytes) = self.0.lock() else { return };
        let chunk = &chunk[chunk.len().saturating_sub(STDERR_TAIL_LIMIT)..];
        let overflow = (bytes.len() + chunk.len()).saturating_sub(STDERR_TAIL_LIMIT);
        bytes.drain(..overflow);
        bytes.extend(chunk);
    }

    pub fn read(&self) -> String {
        let Ok(mut bytes) = self.0.lock() else {
            return String::new();
        };
        String::from_utf8_lossy(bytes.make_contiguous())
            .trim()
            .to_string()
    }
}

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

    /// Keep the newest entries without lowering the normal ring capacity.
    pub fn retain_recent(&mut self, count: usize) {
        self.items.drain(..self.items.len().saturating_sub(count));
        self.items.shrink_to_fit();
    }

    pub fn filtered(&self, level: LogLevel, query: &str) -> VecDeque<Arc<LogEntry>> {
        self.items
            .iter()
            .filter(|e| matches_log(e, level, query))
            .cloned()
            .collect()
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
    (input.contains('@') && input.contains("://"))
        || SECRET_MARKERS
            .iter()
            .any(|marker| contains_ignore_ascii_case(input, marker))
}

/// Redacts bearer tokens, URL query secrets, basic-auth URLs, and password fields before logging or copying.
pub fn redact_secrets(input: &str) -> String {
    redact_secrets_cow(input).into_owned()
}

/// Borrow ordinary lines so buffering and copying them need no temporary string.
pub fn redact_secrets_cow(input: &str) -> Cow<'_, str> {
    if !may_contain_secret(input) {
        return Cow::Borrowed(input);
    }
    let url_redacted = redact_url_userinfo(input);
    let lower = url_redacted.to_ascii_lowercase();
    let mut out = String::with_capacity(url_redacted.len());
    let mut cursor = 0usize;
    while let Some((offset, len)) = SECRET_MARKERS
        .iter()
        .filter_map(|&marker| lower[cursor..].find(marker).map(|i| (i, marker.len())))
        .min_by_key(|&(i, _)| i)
    {
        let marker_end = cursor + offset + len;
        out.push_str(&url_redacted[cursor..marker_end]);
        out.push_str("[REDACTED]");
        let value = &url_redacted[marker_end..];
        cursor = marker_end
            + value
                .find(|c: char| c.is_whitespace() || matches!(c, '&' | '"' | '\'' | ',' | ';'))
                .unwrap_or(value.len());
    }
    out.push_str(&url_redacted[cursor..]);
    Cow::Owned(out)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stderr_tail_retains_the_last_bytes_across_chunks() {
        let tail = StderrTail::default();
        let writer = tail.clone();
        writer.push(&[b'x'; STDERR_TAIL_LIMIT + 10]);
        writer.push(b"end");
        assert_eq!(
            tail.read(),
            format!("{}end", "x".repeat(STDERR_TAIL_LIMIT - 3))
        );
        writer.push(&[b' '; STDERR_TAIL_LIMIT]);
        assert!(tail.read().is_empty());
    }

    #[test]
    fn ring_buffers_enforce_capacity() {
        let mut traffic = TrafficHistory::default();
        for i in 0..80 {
            traffic.push(TrafficSample {
                up: i,
                down: i * 2,
                timestamp_secs: i,
                ..Default::default()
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
        logs.retain_recent(2);
        assert_eq!(logs.items.front().unwrap().timestamp_secs, 5198);
        assert_eq!(logs.len(), 2);
        logs.push(LogEntry::default());
        assert_eq!(logs.len(), 3);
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
    fn paused_logs_share_entries_but_not_later_pushes() {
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
        let paused = logs.clone();
        assert!(Arc::ptr_eq(&logs.items[0], &paused.items[0]));
        logs.push(LogEntry {
            level: LogLevel::Error,
            payload: "new".into(),
            ..Default::default()
        });
        assert_eq!(
            paused
                .filtered(LogLevel::Info, "")
                .iter()
                .map(|entry| entry.payload.as_str())
                .collect::<Vec<_>>(),
            ["error", "warning", "info"]
        );
        assert_eq!(logs.items[0].payload, "warning");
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

    #[test]
    fn plain_urls_are_borrowed_but_userinfo_and_query_secrets_are_masked() {
        let input = "GET https://example.com/path";
        assert!(matches!(redact_secrets_cow(input), Cow::Borrowed(s) if s == input));
        assert_eq!(
            redact_secrets("https://name@example.com"),
            "https://[REDACTED]@example.com"
        );
        assert_eq!(
            redact_secrets("节点?ToKeN=abc&foo=1"),
            "节点?ToKeN=[REDACTED]&foo=1"
        );
    }
}
