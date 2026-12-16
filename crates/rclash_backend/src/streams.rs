use futures::stream::{self, BoxStream, StreamExt};
use rclash_core::models::{
    ConnectionRecord, ConnectionRow, ConnectionSnapshot, ConnectionSortColumn, ConnectionStatusFilter, LogEntry,
    RuleEntry, SortDirection,
};
use rclash_core::CoreError;
use std::cmp::Ordering;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const CONNECTIONS_THROTTLE_MS: u64 = 500;
pub const LOGS_THROTTLE_MS: u64 = 250;
pub const SEARCH_DEBOUNCE_MS: u64 = 120;
pub const MAX_CLOSED_CONNECTIONS: usize = 2_000;
pub const MAX_LOG_BATCH_ITEMS: usize = 256;

/// Tracks active and recently closed connections with per-connection speed calculation.
#[derive(Debug, Default)]
pub struct ConnectionsTracker {
    last_sample: Option<Instant>,
    active: HashMap<String, Arc<ConnectionRow>>,
    closed: VecDeque<Arc<ConnectionRow>>,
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

    pub fn totals(&self) -> (usize, u64, u64) {
        (self.active.len(), self.upload_total, self.download_total)
    }

    pub fn closed_count(&self) -> usize {
        self.closed.len()
    }

    pub fn clear(&mut self) {
        self.last_sample = None;
        self.active.clear();
        self.closed.clear();
        self.upload_total = 0;
        self.download_total = 0;
    }

    /// Releases transient active/closed connection buffers while preserving cumulative totals.
    pub fn totals_only(&self) -> Self {
        Self {
            upload_total: self.upload_total,
            download_total: self.download_total,
            ..Self::default()
        }
    }

    pub fn ingest(&mut self, snap: ConnectionSnapshot, now_secs: u64) {
        self.ingest_at(snap, now_secs, Instant::now());
    }

    fn ingest_at(&mut self, snap: ConnectionSnapshot, now_secs: u64, now: Instant) {
        let elapsed = self.last_sample.replace(now)
            .map(|prev| now.saturating_duration_since(prev).as_secs_f64())
            .unwrap_or_default();
        let rate = |bytes: u64| {
            if elapsed > 0.0 { (bytes as f64 / elapsed).round() as u64 } else { 0 }
        };
        self.upload_total = snap.upload_total;
        self.download_total = snap.download_total;

        let mut next_active = HashMap::with_capacity(snap.connections.len());
        for record in snap.connections {
            let (id, row) = match self.active.remove_entry(&record.id) {
                Some((id, mut previous)) => {
                    let up = rate(record.upload.saturating_sub(previous.record.upload));
                    let down = rate(record.download.saturating_sub(previous.record.download));
                    if let Some(row) = Arc::get_mut(&mut previous) {
                        row.record = record;
                        row.upload_speed = up;
                        row.download_speed = down;
                    } else if previous.upload_speed != up || previous.download_speed != down
                        || previous.record != record
                    {
                        previous = active_row(record, up, down);
                    }
                    (id, previous)
                }
                None => (record.id.clone(), active_row(record, 0, 0)),
            };
            next_active.insert(id, row);
        }

        for (_, mut old) in self.active.drain() {
            let row = Arc::make_mut(&mut old);
            row.active = false;
            row.upload_speed = 0;
            row.download_speed = 0;
            row.closed_at_secs = Some(now_secs);
            if self.closed.len() >= MAX_CLOSED_CONNECTIONS {
                self.closed.pop_front();
            }
            self.closed.push_back(old);
        }
        self.active = next_active;
    }

    /// Snapshot only row handles. The tracker remains free to process the next sample.
    pub fn rows_for_status(&self, status: ConnectionStatusFilter) -> Vec<Arc<ConnectionRow>> {
        match status {
            ConnectionStatusFilter::Active => self.active.values().cloned().collect(),
            ConnectionStatusFilter::Closed => self.closed.iter().cloned().collect(),
            ConnectionStatusFilter::All => self.active.values().chain(&self.closed).cloned().collect(),
        }
    }

    pub fn filter_and_sort(
        &self,
        status: ConnectionStatusFilter,
        query: &str,
        sort: &[(ConnectionSortColumn, SortDirection)],
    ) -> Vec<Arc<ConnectionRow>> {
        filter_and_sort_rows(self.rows_for_status(status), query, sort)
    }
}

fn active_row(record: ConnectionRecord, upload_speed: u64, download_speed: u64) -> Arc<ConnectionRow> {
    Arc::new(ConnectionRow {
        record,
        active: true,
        upload_speed,
        download_speed,
        closed_at_secs: None,
    })
}

pub fn filter_and_sort_rows(
    mut rows: Vec<Arc<ConnectionRow>>,
    query: &str,
    sort: &[(ConnectionSortColumn, SortDirection)],
) -> Vec<Arc<ConnectionRow>> {
    let query = query.trim();
    let matches = |text: &str| text.as_bytes().windows(query.len())
        .any(|part| part.eq_ignore_ascii_case(query.as_bytes()));
    if !query.is_empty() {
        rows.retain(|row| {
            let record = &row.record;
            matches(row.display_host()) || matches(&record.metadata.process)
                || matches(&record.rule) || matches(&record.rule_payload)
                || record.chains.iter().any(|c| matches(c)) || matches(&record.metadata.network)
        });
    }

    if sort.is_empty() {
        rows.sort_unstable_by(|a, b| {
            b.active
                .cmp(&a.active)
                .then_with(|| b.record.start.cmp(&a.record.start))
                .then_with(|| a.record.id.cmp(&b.record.id))
        });
    } else {
        rows.sort_unstable_by(|a, b| compare_connection_rows(a, b, sort));
    }

    rows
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
                .bytes().map(|c| c.to_ascii_lowercase())
                .cmp(b.display_host().bytes().map(|c| c.to_ascii_lowercase())),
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
                _ = tx.closed() => break,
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
                _ = tx.closed() => break,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filtered_rows_share_records_and_preserve_previous_state_on_close() {
        let mut tracker = ConnectionsTracker::new();
        let record = ConnectionRecord { rule: "Example".into(), ..Default::default() };
        tracker.ingest(ConnectionSnapshot { connections: vec![record], ..Default::default() }, 10);
        let rows = tracker.filter_and_sort(ConnectionStatusFilter::All, "AMP", &[]);
        assert!(Arc::ptr_eq(&rows[0], &tracker.active[""]));
        tracker.ingest(ConnectionSnapshot::default(), 11);
        assert!(rows[0].active);
        assert_eq!(tracker.closed[0].closed_at_secs, Some(11));
    }

    #[test]
    fn stationary_rows_are_shared_but_changed_metadata_is_published() {
        let mut tracker = ConnectionsTracker::new();
        let sample = |rule: &str| ConnectionSnapshot {
            connections: vec![ConnectionRecord { rule: rule.into(), ..Default::default() }],
            ..Default::default()
        };
        tracker.ingest(sample("first"), 1);
        let rows = tracker.rows_for_status(ConnectionStatusFilter::Active);
        tracker.ingest(sample("first"), 2);
        assert!(Arc::ptr_eq(&rows[0], &tracker.active[""]));
        tracker.ingest(sample("next"), 3);
        assert_eq!(rows[0].record.rule, "first");
        assert_eq!(tracker.active[""].record.rule, "next");
    }

    #[test]
    fn connection_rates_follow_elapsed_time() {
        let mut tracker = ConnectionsTracker::new();
        let start = Instant::now();
        for (ms, bytes, expected) in [(0, 0, 0), (500, 1000, 2000), (3500, 4000, 1000), (4000, 0, 0)] {
            let snap = ConnectionSnapshot {
                connections: vec![ConnectionRecord { download: bytes, ..Default::default() }],
                ..Default::default()
            };
            tracker.ingest_at(snap, ms / 1000, start + Duration::from_millis(ms));
            assert_eq!(tracker.active[""].download_speed, expected);
        }
    }

    #[tokio::test]
    async fn dropping_idle_streams_releases_upstream() {
        let (logs, log_rx) = futures::channel::mpsc::channel(1);
        let (connections, conn_rx) = futures::channel::mpsc::channel(1);
        drop(batch_logs_stream(log_rx.boxed()));
        drop(throttle_connections_stream(conn_rx.boxed()));
        tokio::time::timeout(Duration::from_secs(1), async {
            while !logs.is_closed() || !connections.is_closed() {
                tokio::task::yield_now().await;
            }
        }).await.unwrap();
    }
}
