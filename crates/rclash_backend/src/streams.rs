use futures::stream::{self, BoxStream, StreamExt};
use rclash_core::models::{
    ConnectionRow, ConnectionSnapshot, ConnectionSortColumn, ConnectionStatusFilter, LogEntry,
    RuleEntry, SortDirection,
};
use rclash_core::CoreError;
use std::cmp::Ordering;
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

pub const CONNECTIONS_THROTTLE_MS: u64 = 500;
pub const LOGS_THROTTLE_MS: u64 = 250;
pub const SEARCH_DEBOUNCE_MS: u64 = 120;
pub const MAX_CLOSED_CONNECTIONS: usize = 2_000;
pub const MAX_LOG_BATCH_ITEMS: usize = 256;

/// Tracks active and recently closed connections with per-connection speed calculation.
#[derive(Debug, Default)]
pub struct ConnectionsTracker {
    active: HashMap<String, ConnectionRow>,
    closed: VecDeque<ConnectionRow>,
    pub upload_total: u64,
    pub download_total: u64,
}

impl ConnectionsTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn active_count(&self) -> usize {
        self.active.len()
    }

    pub fn closed_count(&self) -> usize {
        self.closed.len()
    }

    pub fn clear(&mut self) {
        self.active.clear();
        self.closed.clear();
        self.upload_total = 0;
        self.download_total = 0;
    }

    /// Releases transient active/closed connection buffers while preserving cumulative totals.
    pub fn clear_and_shrink(&mut self) {
        self.active.clear();
        self.active.shrink_to_fit();
        self.closed.clear();
        self.closed.shrink_to_fit();
    }

    pub fn ingest(&mut self, snap: ConnectionSnapshot, now_secs: u64) {
        self.upload_total = snap.upload_total;
        self.download_total = snap.download_total;

        let mut next_active = HashMap::with_capacity(snap.connections.len());
        for record in snap.connections {
            let (up_speed, down_speed) = if let Some(prev) = self.active.get(&record.id) {
                (
                    record.upload.saturating_sub(prev.record.upload),
                    record.download.saturating_sub(prev.record.download),
                )
            } else {
                (0, 0)
            };
            let id = record.id.clone();
            next_active.insert(
                id,
                ConnectionRow {
                    record,
                    active: true,
                    upload_speed: up_speed,
                    download_speed: down_speed,
                    closed_at_secs: None,
                },
            );
        }

        for (id, mut old) in self.active.drain() {
            if !next_active.contains_key(&id) {
                old.active = false;
                old.upload_speed = 0;
                old.download_speed = 0;
                old.closed_at_secs = Some(now_secs);
                if self.closed.len() >= MAX_CLOSED_CONNECTIONS {
                    self.closed.pop_front();
                }
                self.closed.push_back(old);
            }
        }
        self.active = next_active;
    }

    pub fn filter_and_sort(
        &self,
        status: ConnectionStatusFilter,
        query: &str,
        sort: &[(ConnectionSortColumn, SortDirection)],
    ) -> Vec<ConnectionRow> {
        let q = query.trim().to_ascii_lowercase();
        let matches = |row: &ConnectionRow| -> bool {
            if q.is_empty() {
                return true;
            }
            row.display_host().to_ascii_lowercase().contains(&q)
                || row.record.metadata.process.to_ascii_lowercase().contains(&q)
                || row.record.rule.to_ascii_lowercase().contains(&q)
                || row.record.rule_payload.to_ascii_lowercase().contains(&q)
                || row
                    .record
                    .chains
                    .iter()
                    .any(|c| c.to_ascii_lowercase().contains(&q))
                || row.record.metadata.network.to_ascii_lowercase().contains(&q)
        };

        let mut rows: Vec<ConnectionRow> = match status {
            ConnectionStatusFilter::Active => {
                self.active.values().filter(|r| matches(r)).cloned().collect()
            }
            ConnectionStatusFilter::Closed => {
                self.closed.iter().filter(|r| matches(r)).cloned().collect()
            }
            ConnectionStatusFilter::All => self
                .active
                .values()
                .chain(self.closed.iter())
                .filter(|r| matches(r))
                .cloned()
                .collect(),
        };

        if sort.is_empty() {
            rows.sort_by(|a, b| {
                b.active
                    .cmp(&a.active)
                    .then_with(|| b.record.start.cmp(&a.record.start))
                    .then_with(|| a.record.id.cmp(&b.record.id))
            });
        } else {
            rows.sort_by(|a, b| compare_connection_rows(a, b, sort));
        }

        rows
    }

    /// Returns up to `limit` most recently closed connections (newest first).
    pub fn recent_closed(&self, limit: usize) -> Vec<ConnectionRow> {
        self.closed.iter().rev().take(limit).cloned().collect()
    }

    /// Counts and returns up to `limit` DNS-related connections (port 53, DNS type, or DNS rule).
    pub fn dns_rows(&self, limit: usize) -> (usize, Vec<ConnectionRow>) {
        let is_dns = |row: &ConnectionRow| -> bool {
            row.record.metadata.destination_port == "53"
                || row.record.metadata.conn_type.eq_ignore_ascii_case("dns")
                || row.record.rule.eq_ignore_ascii_case("dns")
        };
        let mut all: Vec<ConnectionRow> = self
            .active
            .values()
            .filter(|r| is_dns(r))
            .chain(self.closed.iter().rev().filter(|r| is_dns(r)))
            .cloned()
            .collect();
        let total = all.len();
        all.truncate(limit);
        (total, all)
    }
}

fn compare_connection_rows(
    a: &ConnectionRow,
    b: &ConnectionRow,
    sort: &[(ConnectionSortColumn, SortDirection)],
) -> Ordering {
    for &(col, dir) in sort {
        let ord = match col {
            ConnectionSortColumn::Host => a
                .display_host()
                .to_ascii_lowercase()
                .cmp(&b.display_host().to_ascii_lowercase()),
            ConnectionSortColumn::Network => a
                .record
                .metadata
                .network
                .cmp(&b.record.metadata.network),
            ConnectionSortColumn::Chain => a
                .record
                .chains
                .first()
                .map(String::as_str)
                .unwrap_or("")
                .cmp(b.record.chains.first().map(String::as_str).unwrap_or("")),
            ConnectionSortColumn::Rule => a.record.rule.cmp(&b.record.rule),
            ConnectionSortColumn::Upload => a.record.upload.cmp(&b.record.upload),
            ConnectionSortColumn::Download => a.record.download.cmp(&b.record.download),
            ConnectionSortColumn::Speed => a.total_speed().cmp(&b.total_speed()),
            ConnectionSortColumn::Start => a.record.start.cmp(&b.record.start),
        };
        let directed = match dir {
            SortDirection::Ascending => ord,
            SortDirection::Descending => ord.reverse(),
        };
        if directed != Ordering::Equal {
            return directed;
        }
    }
    a.record.id.cmp(&b.record.id)
}

/// Coalesces a `/connections` stream to at most 2Hz (500ms interval), emitting the first item immediately.
pub fn throttle_connections_stream(
    mut upstream: BoxStream<'static, Result<ConnectionSnapshot, CoreError>>,
) -> BoxStream<'static, Result<ConnectionSnapshot, CoreError>> {
    let min_interval = Duration::from_millis(CONNECTIONS_THROTTLE_MS);
    let (tx, rx) = tokio::sync::mpsc::channel(4);

    tokio::spawn(async move {
        let mut last_emit: Option<Instant> = None;
        let mut pending: Option<ConnectionSnapshot> = None;
        let mut ticker = tokio::time::interval(min_interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            tokio::select! {
                item = upstream.next() => {
                    match item {
                        Some(Ok(snap)) => {
                            let now = Instant::now();
                            let can_emit_now = last_emit
                                .is_none_or(|t| now.duration_since(t) >= min_interval);
                            if can_emit_now {
                                last_emit = Some(now);
                                pending = None;
                                if tx.send(Ok(snap)).await.is_err() {
                                    break;
                                }
                            } else {
                                pending = Some(snap);
                            }
                        }
                        Some(Err(err)) => {
                            let _ = tx.send(Err(err)).await;
                            break;
                        }
                        None => {
                            if let Some(snap) = pending.take() {
                                let _ = tx.send(Ok(snap)).await;
                            }
                            break;
                        }
                    }
                }
                _ = ticker.tick() => {
                    if let Some(snap) = pending.take() {
                        last_emit = Some(Instant::now());
                        if tx.send(Ok(snap)).await.is_err() {
                            break;
                        }
                    }
                }
            }
        }
    });

    Box::pin(stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|item| (item, rx))
    }))
}

/// Batches `/logs` stream items to at most 4Hz (250ms cadence) to prevent UI thread flooding.
pub fn batch_logs_stream(
    mut upstream: BoxStream<'static, Result<LogEntry, CoreError>>,
) -> BoxStream<'static, Result<Vec<LogEntry>, CoreError>> {
    let flush_interval = Duration::from_millis(LOGS_THROTTLE_MS);
    let (tx, rx) = tokio::sync::mpsc::channel(8);

    tokio::spawn(async move {
        let mut buf: Vec<LogEntry> = Vec::with_capacity(64);
        let mut ticker = tokio::time::interval(flush_interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            tokio::select! {
                item = upstream.next() => {
                    match item {
                        Some(Ok(entry)) => {
                            buf.push(entry);
                            if buf.len() >= MAX_LOG_BATCH_ITEMS {
                                let batch = std::mem::take(&mut buf);
                                if tx.send(Ok(batch)).await.is_err() {
                                    break;
                                }
                            }
                        }
                        Some(Err(err)) => {
                            if !buf.is_empty() {
                                let batch = std::mem::take(&mut buf);
                                let _ = tx.send(Ok(batch)).await;
                            }
                            let _ = tx.send(Err(err)).await;
                            break;
                        }
                        None => {
                            if !buf.is_empty() {
                                let batch = std::mem::take(&mut buf);
                                let _ = tx.send(Ok(batch)).await;
                            }
                            break;
                        }
                    }
                }
                _ = ticker.tick() => {
                    if !buf.is_empty() {
                        let batch = std::mem::take(&mut buf);
                        if tx.send(Ok(batch)).await.is_err() {
                            break;
                        }
                    }
                }
            }
        }
    });

    Box::pin(stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|item| (item, rx))
    }))
}

/// Fast background-safe index filter for 100k-scale rule tables without cloning `RuleEntry`s.
pub fn filter_rules_indices(rules: &[RuleEntry], query: &str) -> Vec<usize> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return (0..rules.len()).collect();
    }
    rules
        .iter()
        .enumerate()
        .filter(|(_, r)| {
            r.rule_type.to_ascii_lowercase().contains(&q)
                || r.payload.to_ascii_lowercase().contains(&q)
                || r.proxy.to_ascii_lowercase().contains(&q)
        })
        .map(|(idx, _)| idx)
        .collect()
}
