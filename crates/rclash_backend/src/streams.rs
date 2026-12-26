use futures::stream::{self, BoxStream, StreamExt};
use rclash_core::formatting::contains_ignore_ascii_case;
use rclash_core::models::{
    ConnectionKey, ConnectionRecord, ConnectionRow, ConnectionSnapshot, ConnectionSortColumn,
    ConnectionStatusFilter, ConnectionTotals, LogEntry, SortDirection,
};
use rclash_core::CoreError;
use std::cmp::Ordering;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Seed live connections with a GET. Home uses only the slower totals poll.
pub fn connection_samples(
    b: Arc<dyn rclash_core::traits::CoreBackend>,
) -> BoxStream<'static, Result<ConnectionSnapshot, CoreError>> {
    stream::once(async move {
        let snapshot = b.get_connections().await;
        stream::iter([snapshot]).chain(b.subscribe_connections())
    })
    .flatten()
    .boxed()
}

/// Poll lightweight `/connections` totals on Home without decoding per-connection records.
pub fn connection_totals_samples(
    backend: Arc<dyn rclash_core::traits::CoreBackend>,
) -> BoxStream<'static, Result<ConnectionTotals, CoreError>> {
    stream::unfold((backend, Duration::ZERO), |(backend, delay)| async move {
        if !delay.is_zero() {
            tokio::time::sleep(delay).await;
        }
        let result = backend.get_connection_totals().await;
        let next = totals_poll_delay(&result);
        Some((result, (backend, next)))
    })
    .boxed()
}

fn totals_poll_delay(result: &Result<ConnectionTotals, CoreError>) -> Duration {
    match result {
        Ok(totals) if totals.active_count < 1_000 => Duration::from_secs(3),
        _ => Duration::from_secs(8),
    }
}

pub const CONNECTIONS_THROTTLE_MS: u64 = 500;
pub const LOGS_THROTTLE_MS: u64 = 250;
pub const MAX_CLOSED_CONNECTIONS: usize = 500;
pub const MAX_LOG_BATCH_ITEMS: usize = 256;

#[derive(Debug)]
struct ActiveConnection {
    row: Arc<ConnectionRow>,
    seen: bool,
}

/// Counter updates change visible values but not search results or metadata order.
#[derive(Debug, Clone, Copy)]
pub enum ConnectionChanges {
    Unchanged,
    TrafficOnly,
    ActiveOnly,
    ActiveAndClosed,
}

impl ConnectionChanges {
    pub fn affects(self, status: ConnectionStatusFilter) -> bool {
        match self {
            Self::Unchanged => false,
            Self::TrafficOnly | Self::ActiveOnly => status != ConnectionStatusFilter::Closed,
            Self::ActiveAndClosed => true,
        }
    }

    pub fn invalidates_order(
        self,
        status: ConnectionStatusFilter,
        sort: Option<ConnectionSortColumn>,
    ) -> bool {
        use ConnectionSortColumn::{Download, Speed, Upload};
        self.affects(status)
            && (!matches!(self, Self::TrafficOnly)
                || matches!(sort, Some(Upload | Download | Speed)))
    }
}

/// Tracks active and recently closed connections with per-connection speed calculation.
#[derive(Debug, Default)]
pub struct ConnectionsTracker {
    last_sample: Option<Instant>,
    active: HashMap<Arc<str>, ActiveConnection>,
    generation: bool,
    closed: VecDeque<Arc<ConnectionRow>>,
    closed_sequence: u64,
    summary_active_count: Option<usize>,
    pub upload_total: u64,
    pub download_total: u64,
}

impl ConnectionsTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn active_row(&self, id: &str) -> Option<&ConnectionRow> {
        self.active.get(id).map(|entry| entry.row.as_ref())
    }

    pub fn row_for_key(&self, key: &ConnectionKey) -> Option<&ConnectionRow> {
        let Some(seq) = key.closed_sequence else {
            return self.active_row(&key.id);
        };
        // Only the front is evicted, so sequences are consecutive even across wraparound.
        let age = usize::try_from(self.closed_sequence.wrapping_sub(seq)).ok()?;
        let row = self.closed.iter().rev().nth(age)?;
        (row.record.id == key.id).then_some(row.as_ref())
    }

    pub fn selected_row(&self, key: &ConnectionKey) -> Option<&ConnectionRow> {
        self.row_for_key(key).or_else(|| {
            // Only the detail pane follows a live selection into history.
            if key.closed_sequence.is_some() {
                return None;
            }
            self.closed
                .iter()
                .rev()
                .find(|row| row.record.id == key.id)
                .map(Arc::as_ref)
        })
    }

    pub fn active_count(&self) -> usize {
        self.summary_active_count.unwrap_or(self.active.len())
    }

    pub fn totals(&self) -> (usize, u64, u64) {
        (self.active_count(), self.upload_total, self.download_total)
    }

    pub fn apply_totals(&mut self, totals: ConnectionTotals) {
        self.upload_total = totals.upload_total;
        self.download_total = totals.download_total;
        self.summary_active_count = Some(totals.active_count);
    }

    /// Frees the active connection map and row handles while preserving totals and closed history.
    pub fn release_active(&mut self) {
        if !self.active.is_empty() {
            self.summary_active_count = Some(self.active.len());
        }
        self.active = HashMap::new();
    }

    /// Evict only from the front to preserve sequence numbers and totals.
    pub fn retain_recent_closed(&mut self, count: usize) {
        self.closed.drain(..self.closed.len().saturating_sub(count));
        self.closed.shrink_to_fit();
    }

    pub fn closed_count(&self) -> usize {
        self.closed.len()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Releases transient active/closed connection buffers while preserving cumulative totals.
    pub fn totals_only(&self) -> Self {
        Self {
            upload_total: self.upload_total,
            download_total: self.download_total,
            ..Self::default()
        }
    }

    pub fn ingest(&mut self, snap: ConnectionSnapshot, now_secs: u64) -> ConnectionChanges {
        self.ingest_at(snap, now_secs, Instant::now())
    }

    fn ingest_at(
        &mut self,
        snap: ConnectionSnapshot,
        now_secs: u64,
        now: Instant,
    ) -> ConnectionChanges {
        let elapsed = self
            .last_sample
            .replace(now)
            .map(|prev| now.saturating_duration_since(prev).as_secs_f64())
            .unwrap_or_default();
        let rate = |bytes: u64| {
            if elapsed > 0.0 {
                (bytes as f64 / elapsed).round() as u64
            } else {
                0
            }
        };
        self.upload_total = snap.upload_total;
        self.download_total = snap.download_total;
        self.summary_active_count = None;

        // Each survivor flips its bit once. If all IDs survive, there is no sweep.
        self.generation = !self.generation;
        let seen = self.generation;
        let mut missing = self.active.len();
        let mut changes = ConnectionChanges::Unchanged;
        self.active
            .reserve(snap.connections.len().saturating_sub(missing));
        for record in snap.connections {
            let Some(entry) = self.active.get_mut(record.id.as_ref()) else {
                let id = Arc::clone(&record.id);
                self.active.insert(
                    id,
                    ActiveConnection {
                        row: active_row(record, 0, 0),
                        seen,
                    },
                );
                changes = ConnectionChanges::ActiveOnly;
                continue;
            };
            let previous = &mut entry.row;
            let (up, down) = if entry.seen == seen {
                // Duplicate ID in one frame. Preserve last-record-wins with no rate baseline.
                (0, 0)
            } else {
                missing -= 1;
                entry.seen = seen;
                (
                    rate(record.upload.saturating_sub(previous.record.upload)),
                    rate(record.download.saturating_sub(previous.record.download)),
                )
            };
            let old = &previous.record;
            if old.metadata == record.metadata
                && old.start == record.start
                && old.chains == record.chains
                && old.rule == record.rule
                && old.rule_payload == record.rule_payload
            {
                if previous.upload_speed == up
                    && previous.download_speed == down
                    && old.upload == record.upload
                    && old.download == record.download
                {
                    continue;
                }
                if matches!(changes, ConnectionChanges::Unchanged) {
                    changes = ConnectionChanges::TrafficOnly;
                }
                if let Some(row) = Arc::get_mut(previous) {
                    row.record.upload = record.upload;
                    row.record.download = record.download;
                    row.upload_speed = up;
                    row.download_speed = down;
                    continue;
                }
            } else {
                changes = ConnectionChanges::ActiveOnly;
            }
            *previous = active_row(record, up, down);
        }

        if missing == 0 {
            return changes;
        }
        // Rows beyond the history limit can be dropped without cloning shared records.
        let removed = self.active.extract_if(|_, entry| entry.seen != seen);
        for (_, entry) in removed.skip(missing.saturating_sub(MAX_CLOSED_CONNECTIONS)) {
            let mut old = entry.row;
            let row = Arc::make_mut(&mut old);
            row.active = false;
            row.upload_speed = 0;
            row.download_speed = 0;
            row.closed_at_secs = Some(now_secs);
            self.closed_sequence = self.closed_sequence.wrapping_add(1);
            row.closed_sequence = Some(self.closed_sequence);
            if self.closed.len() >= MAX_CLOSED_CONNECTIONS {
                self.closed.pop_front();
            }
            self.closed.push_back(old);
        }
        if self.active.capacity() > self.active.len().max(64) * 4 {
            self.active.shrink_to_fit();
        }
        ConnectionChanges::ActiveAndClosed
    }

    fn rows(&self, status: ConnectionStatusFilter) -> impl Iterator<Item = &Arc<ConnectionRow>> {
        let mut active = self.active.values();
        let mut closed = self.closed.iter();
        match status {
            ConnectionStatusFilter::Active => closed = Default::default(),
            ConnectionStatusFilter::Closed => active = Default::default(),
            ConnectionStatusFilter::All => {}
        }
        active.map(|entry| &entry.row).chain(closed)
    }

    /// Snapshot only row handles. The tracker remains free to process the next sample.
    pub fn rows_for_status(&self, status: ConnectionStatusFilter) -> Vec<Arc<ConnectionRow>> {
        self.rows(status).cloned().collect()
    }

    pub fn filter_and_sort(
        &self,
        status: ConnectionStatusFilter,
        query: &str,
        sort: &[(ConnectionSortColumn, SortDirection)],
    ) -> Vec<Arc<ConnectionRow>> {
        self.sorted_rows(status, query, sort)
            .into_iter()
            .cloned()
            .collect()
    }

    /// Sort borrowed rows so a virtual list can keep only their keys between samples.
    pub fn sorted_rows(
        &self,
        status: ConnectionStatusFilter,
        query: &str,
        sort: &[(ConnectionSortColumn, SortDirection)],
    ) -> Vec<&Arc<ConnectionRow>> {
        let query = query.trim();
        let rows = if query.is_empty() {
            self.rows(status).collect()
        } else {
            self.rows(status)
                .filter(|row| matches_connection(row, query))
                .collect()
        };
        sort_rows(rows, sort)
    }
}

fn active_row(
    record: ConnectionRecord,
    upload_speed: u64,
    download_speed: u64,
) -> Arc<ConnectionRow> {
    Arc::new(ConnectionRow {
        record,
        active: true,
        upload_speed,
        download_speed,
        closed_at_secs: None,
        closed_sequence: None,
    })
}

fn matches_connection(row: &ConnectionRow, query: &str) -> bool {
    let matches = |text: &str| contains_ignore_ascii_case(text, query);
    let record = &row.record;
    matches(row.display_host())
        || matches(&record.metadata.process)
        || matches(record.metadata.process_path())
        || matches(record.metadata.source_ip())
        || matches(record.metadata.destination_ip())
        || matches(&record.rule)
        || matches(&record.rule_payload)
        || record.chains.iter().any(|c| matches(c))
        || matches(&record.metadata.network)
}

pub fn filter_and_sort_rows(
    mut rows: Vec<Arc<ConnectionRow>>,
    query: &str,
    sort: &[(ConnectionSortColumn, SortDirection)],
) -> Vec<Arc<ConnectionRow>> {
    let query = query.trim();
    if !query.is_empty() {
        rows.retain(|row| matches_connection(row, query));
    }
    sort_rows(rows, sort)
}

fn sort_rows<T: AsRef<ConnectionRow>>(
    mut rows: Vec<T>,
    sort: &[(ConnectionSortColumn, SortDirection)],
) -> Vec<T> {
    if sort.is_empty() {
        rows.sort_unstable_by(|a, b| {
            let (a, b) = (a.as_ref(), b.as_ref());
            b.active
                .cmp(&a.active)
                .then_with(|| b.record.start.cmp(&a.record.start))
                .then_with(|| compare_connection_ties(a, b))
        });
    } else {
        rows.sort_unstable_by(|a, b| compare_connection_rows(a.as_ref(), b.as_ref(), sort));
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
                .bytes()
                .map(|c| c.to_ascii_lowercase())
                .cmp(b.display_host().bytes().map(|c| c.to_ascii_lowercase())),
            ConnectionSortColumn::Network => {
                a.record.metadata.network.cmp(&b.record.metadata.network)
            }
            ConnectionSortColumn::Chain => a
                .record
                .chains
                .first()
                .map_or("", |s| s.as_str())
                .cmp(b.record.chains.first().map_or("", |s| s.as_str())),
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
    compare_connection_ties(a, b)
}

fn compare_connection_ties(a: &ConnectionRow, b: &ConnectionRow) -> Ordering {
    b.active
        .cmp(&a.active)
        .then_with(|| a.record.id.cmp(&b.record.id))
        .then_with(|| b.closed_sequence.cmp(&a.closed_sequence))
}

/// Deliver the first frame immediately and retain only the latest one per interval.
/// No worker or timer remains live while the input is idle.
pub(crate) fn throttle_frames<T: Send + 'static>(
    upstream: BoxStream<'static, Result<T, CoreError>>,
) -> BoxStream<'static, Result<T, CoreError>> {
    use tokio::time::{sleep_until, Instant};

    let interval = Duration::from_millis(CONNECTIONS_THROTTLE_MS);
    stream::unfold(
        (upstream.fuse(), None, None),
        move |(mut upstream, deadline, mut pending_err)| async move {
            if let Some(err) = pending_err.take() {
                return Some((Err(err), (upstream, deadline, None)));
            }
            let mut item = upstream.next().await?;
            if let Some(due) = deadline {
                let timer = sleep_until(due);
                tokio::pin!(timer);
                while item.is_ok() && Instant::now() < due {
                    tokio::select! {
                        biased;
                        _ = &mut timer => break,
                        next = upstream.next() => match next {
                            Some(Ok(latest)) => item = Ok(latest),
                            Some(Err(err)) => {
                                pending_err = Some(err);
                                break;
                            }
                            None => break,
                        },
                    }
                }
            }
            Some((
                item,
                (upstream, Some(Instant::now() + interval), pending_err),
            ))
        },
    )
    .boxed()
}

pub fn throttle_connections_stream(
    upstream: BoxStream<'static, Result<ConnectionSnapshot, CoreError>>,
) -> BoxStream<'static, Result<ConnectionSnapshot, CoreError>> {
    throttle_frames(upstream)
}

/// Start a 250 ms window on the first log, flushing early at the item limit.
/// The consumer owns both the upstream subscription and the current batch.
pub fn batch_logs_stream(
    upstream: BoxStream<'static, Result<LogEntry, CoreError>>,
) -> BoxStream<'static, Result<Vec<LogEntry>, CoreError>> {
    stream::unfold(
        (Some(upstream), None),
        |(upstream, pending_error)| async move {
            let mut upstream = upstream?;
            let first = match pending_error {
                Some(error) => Err(error),
                None => upstream.next().await?,
            };
            let mut batch = match first {
                Ok(entry) => vec![entry],
                Err(error) => {
                    // A malformed frame does not close the underlying WebSocket.
                    let resume = matches!(error, CoreError::Serialization(_)).then_some(upstream);
                    return Some((Err(error), (resume, None)));
                }
            };
            let timer = tokio::time::sleep(Duration::from_millis(LOGS_THROTTLE_MS));
            tokio::pin!(timer);
            while batch.len() < MAX_LOG_BATCH_ITEMS {
                tokio::select! {
                    biased;
                    _ = &mut timer => break,
                    item = upstream.next() => match item {
                        Some(Ok(entry)) => batch.push(entry),
                        // Deliver all buffered entries before reporting the error.
                        Some(Err(error)) => return Some((Ok(batch), (Some(upstream), Some(error)))),
                        None => return Some((Ok(batch), (None, None))),
                    },
                }
            }
            Some((Ok(batch), (Some(upstream), None)))
        },
    )
    .boxed()
}

pub use rclash_core::formatting::filter_rules_indices;

#[cfg(test)]
mod tests {
    use super::*;
    use rclash_core::models::RuleEntry;

    #[test]
    fn home_slows_large_or_failed_polls_and_recovers_on_small_snapshots() {
        let delay = |active_count| {
            totals_poll_delay(&Ok(ConnectionTotals {
                active_count,
                ..Default::default()
            }))
        };
        assert_eq!(delay(999), Duration::from_secs(3));
        assert_eq!(delay(1_000), Duration::from_secs(8));
        assert_eq!(
            totals_poll_delay(&Err(CoreError::Unauthorized)),
            Duration::from_secs(8)
        );
        assert_eq!(delay(0), Duration::from_secs(3));
    }

    #[test]
    fn rule_search_matches_fields_in_original_order_without_folding_non_ascii() {
        let rules = [
            RuleEntry {
                rule_type: "DOMAIN".into(),
                ..Default::default()
            },
            RuleEntry {
                payload: "sub.domain.例子".into(),
                ..Default::default()
            },
            RuleEntry {
                proxy: "节点-Domain-Ä".into(),
                ..Default::default()
            },
        ];
        assert_eq!(filter_rules_indices(&rules, " DoMaIn "), [0, 1, 2]);
        assert_eq!(filter_rules_indices(&rules, "节点-d"), [2]);
        assert_eq!(filter_rules_indices(&rules, "例子"), [1]);
        assert!(filter_rules_indices(&rules, "ä").is_empty());
        assert_eq!(filter_rules_indices(&rules, " "), [0, 1, 2]);
    }

    #[test]
    fn filtered_rows_share_records_and_preserve_previous_state_on_close() {
        let mut tracker = ConnectionsTracker::new();
        let record = ConnectionRecord {
            rule: "Example".into(),
            ..Default::default()
        };
        tracker.ingest(
            ConnectionSnapshot {
                connections: vec![record],
                ..Default::default()
            },
            10,
        );
        let rows = tracker.filter_and_sort(ConnectionStatusFilter::All, "AMP", &[]);
        assert!(Arc::ptr_eq(&rows[0], &tracker.active[""].row));
        tracker.ingest(ConnectionSnapshot::default(), 11);
        assert!(rows[0].active);
        assert_eq!(tracker.closed[0].closed_at_secs, Some(11));
    }

    #[test]
    fn stationary_rows_are_shared_but_changed_metadata_is_published() {
        let mut tracker = ConnectionsTracker::new();
        let sample = |rule: &str| ConnectionSnapshot {
            connections: vec![ConnectionRecord {
                rule: rule.into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        tracker.ingest(sample("first"), 1);
        let rows = tracker.rows_for_status(ConnectionStatusFilter::Active);
        tracker.ingest(sample("first"), 2);
        assert!(Arc::ptr_eq(&rows[0], &tracker.active[""].row));
        tracker.ingest(sample("next"), 3);
        assert_eq!(rows[0].record.rule, "first");
        assert_eq!(tracker.active[""].row.record.rule, "next");
    }

    #[test]
    fn only_changed_statuses_need_new_rows() {
        use ConnectionStatusFilter::{Active, All, Closed};
        let mut tracker = ConnectionsTracker::new();
        let start = Instant::now();
        let mut sample = |seconds, bytes, total| {
            tracker.ingest_at(
                ConnectionSnapshot {
                    download_total: total,
                    connections: vec![ConnectionRecord {
                        download: bytes,
                        ..Default::default()
                    }],
                    ..Default::default()
                },
                seconds,
                start + Duration::from_secs(seconds),
            )
        };
        assert!(sample(0, 0, 0).affects(Active));
        assert!(!sample(1, 0, 10).affects(All));
        let traffic = sample(2, 10, 20);
        assert!(traffic.affects(Active));
        assert!(!traffic.affects(Closed));
        assert!(!traffic.invalidates_order(All, None));
        assert!(!traffic.invalidates_order(Active, Some(ConnectionSortColumn::Host)));
        assert!(traffic.invalidates_order(All, Some(ConnectionSortColumn::Speed)));
        assert!(traffic.invalidates_order(Active, Some(ConnectionSortColumn::Download)));
        assert!(sample(3, 10, 20).affects(All)); // speed returns to zero
        assert!(!sample(4, 10, 20).affects(All));
        let closed = tracker.ingest(ConnectionSnapshot::default(), 5);
        assert!(closed.affects(Active) && closed.affects(Closed));
        assert!(!tracker
            .ingest(ConnectionSnapshot::default(), 6)
            .affects(All));
        assert_eq!(tracker.closed_count(), 1);
    }

    #[test]
    fn duplicate_ids_do_not_hide_closed_connections() {
        let mut tracker = ConnectionsTracker::new();
        let sample = |records: &[(&str, u64)]| ConnectionSnapshot {
            connections: records
                .iter()
                .map(|&(id, upload)| ConnectionRecord {
                    id: id.into(),
                    upload,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        tracker.ingest(sample(&[("a", 1), ("b", 2)]), 1);
        tracker.ingest(sample(&[("a", 3), ("a", 4), ("c", 5)]), 2);
        assert_eq!(tracker.active_count(), 2);
        assert_eq!(tracker.active["a"].row.record.upload, 4);
        assert_eq!(tracker.active["a"].row.upload_speed, 0);
        assert_eq!(tracker.closed[0].record.id.as_ref(), "b");
        tracker.ingest(sample(&[("c", 5)]), 3);
        assert_eq!(tracker.closed[1].record.id.as_ref(), "a");
    }

    #[test]
    fn closed_selection_survives_id_reuse_and_same_second_closures() {
        let mut tracker = ConnectionsTracker::new();
        let frame = |upload| ConnectionSnapshot {
            connections: vec![ConnectionRecord {
                id: "one".into(),
                upload,
                ..Default::default()
            }],
            ..Default::default()
        };
        tracker.ingest(frame(5), 1);
        let live = tracker.active_row("one").unwrap().key();
        tracker.ingest(ConnectionSnapshot::default(), 2);
        assert!(tracker.row_for_key(&live).is_none());
        let closed = tracker.selected_row(&live).unwrap().key();
        assert_ne!(live, closed);
        tracker.ingest(frame(9), 2);
        assert!(tracker.selected_row(&live).unwrap().active);
        assert!(!tracker.selected_row(&closed).unwrap().active);
        tracker.ingest(ConnectionSnapshot::default(), 2);
        assert_eq!(tracker.selected_row(&live).unwrap().record.upload, 9);
        assert_eq!(tracker.selected_row(&closed).unwrap().record.upload, 5);
        let rows = tracker.filter_and_sort(ConnectionStatusFilter::Closed, "", &[]);
        assert_eq!(
            rows.iter().map(|row| row.record.upload).collect::<Vec<_>>(),
            [9, 5]
        );
        tracker.clear();
        assert!(tracker.selected_row(&live).is_none());
    }

    #[test]
    fn connection_search_matches_detail_metadata() {
        let row = Arc::new(ConnectionRow {
            record: ConnectionRecord {
                metadata: rclash_core::models::ConnectionMetadata {
                    detail: Some(Box::new(rclash_core::models::ConnectionDetail {
                        process_path: "/Applications/Example.app".into(),
                        source_ip: "192.0.2.8".into(),
                        destination_ip: "2001:db8::8".into(),
                        ..Default::default()
                    })),
                    ..Default::default()
                },
                ..Default::default()
            },
            active: true,
            ..Default::default()
        });
        for query in ["example.app", "192.0.2", "2001:db8"] {
            assert_eq!(filter_and_sort_rows(vec![row.clone()], query, &[]).len(), 1);
        }
    }

    #[test]
    fn mass_close_caps_history_and_releases_the_active_table() {
        let mut tracker = ConnectionsTracker::new();
        tracker.closed_sequence = u64::MAX - 1;
        tracker.ingest(
            ConnectionSnapshot {
                connections: (0..MAX_CLOSED_CONNECTIONS + 100)
                    .map(|id| ConnectionRecord {
                        id: id.to_string().into(),
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            },
            1,
        );
        let snapshot = tracker.rows_for_status(ConnectionStatusFilter::Active);
        tracker.ingest(ConnectionSnapshot::default(), 2);
        assert_eq!(tracker.closed_count(), MAX_CLOSED_CONNECTIONS);
        assert_eq!(tracker.active.capacity(), 0);
        assert!(snapshot.iter().all(|row| row.active));
        let last = tracker.closed.back().unwrap().key();
        tracker.retain_recent_closed(2);
        assert_eq!(tracker.closed_count(), 2);
        assert!(tracker.row_for_key(&last).is_some());
        for row in &tracker.closed {
            assert_eq!(tracker.row_for_key(&row.key()), Some(row.as_ref()));
        }
    }

    #[test]
    fn connection_rates_follow_elapsed_time() {
        let mut tracker = ConnectionsTracker::new();
        let start = Instant::now();
        for (ms, bytes, expected) in [
            (0, 0, 0),
            (500, 1000, 2000),
            (3500, 4000, 1000),
            (4000, 0, 0),
        ] {
            let snap = ConnectionSnapshot {
                connections: vec![ConnectionRecord {
                    download: bytes,
                    ..Default::default()
                }],
                ..Default::default()
            };
            tracker.ingest_at(snap, ms / 1000, start + Duration::from_millis(ms));
            assert_eq!(tracker.active[""].row.download_speed, expected);
        }
    }

    #[tokio::test]
    async fn burst_preserves_first_and_last_frame() {
        let input = stream::iter([Ok(1), Ok(2), Ok(3)]).boxed();
        let mut frames = throttle_frames(input);
        assert_eq!(frames.next().await.unwrap().unwrap(), 1);
        assert_eq!(frames.next().await.unwrap().unwrap(), 3);
        assert!(frames.next().await.is_none());
    }

    #[tokio::test]
    async fn logs_flush_full_and_partial_batches_before_terminal_error() {
        let logs = (0..=MAX_LOG_BATCH_ITEMS).map(|i| {
            Ok(LogEntry {
                timestamp_secs: i as u64,
                ..Default::default()
            })
        });
        let input =
            stream::iter(logs.chain([Err(CoreError::Unauthorized), Ok(LogEntry::default())]));
        let mut batches = batch_logs_stream(input.boxed());
        let first = batches.next().await.unwrap().unwrap();
        assert_eq!(first.len(), MAX_LOG_BATCH_ITEMS);
        let last = batches.next().await.unwrap().unwrap();
        assert_eq!(last.len(), 1);
        assert_eq!(last[0].timestamp_secs, MAX_LOG_BATCH_ITEMS as u64);
        assert!(matches!(
            batches.next().await,
            Some(Err(CoreError::Unauthorized))
        ));
        assert!(batches.next().await.is_none());
    }

    #[tokio::test]
    async fn malformed_logs_report_errors_without_ending_the_subscription() {
        let invalid = || Err(CoreError::Serialization("bad frame".into()));
        let log = |time| {
            Ok(LogEntry {
                timestamp_secs: time,
                ..Default::default()
            })
        };
        let input = stream::iter([invalid(), log(1), invalid(), log(2)]);
        let mut batches = batch_logs_stream(input.boxed());
        for time in [1, 2] {
            assert!(matches!(
                batches.next().await,
                Some(Err(CoreError::Serialization(_)))
            ));
            let batch = batches.next().await.unwrap().unwrap();
            assert_eq!(batch.len(), 1);
            assert_eq!(batch[0].timestamp_secs, time);
        }
        assert!(batches.next().await.is_none());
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
        })
        .await
        .unwrap();
    }
}
