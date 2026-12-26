//! Bounded local window trace. Sampling never opens files on the UI thread.
use rclash_backend::telemetry::windows_counters;
use std::{
    collections::VecDeque,
    path::PathBuf,
    time::{Duration, Instant},
};
use tokio::{runtime::Handle, sync::mpsc};

#[derive(Clone)]
pub(super) struct Trace {
    started: Instant,
    tx: mpsc::Sender<(&'static str, String)>,
}

fn sample(event: &str, started: Instant) -> String {
    let mut line = format!(
        "{} +{}ms {event}",
        time::OffsetDateTime::now_utc(),
        started.elapsed().as_millis()
    );
    if let Some(c) = windows_counters() {
        use std::fmt::Write;
        let _ = write!(
            line,
            " ws={} private_ws={} commit={} peak_ws={} peak_commit={}",
            c.WorkingSetSize,
            c.PrivateWorkingSetSize,
            c.PrivateUsage,
            c.PeakWorkingSetSize,
            c.PeakPagefileUsage
        );
    }
    line.push('\n');
    line
}

impl Trace {
    pub(super) fn start(runtime: &Handle, path: PathBuf) -> Self {
        let (tx, mut rx) = mpsc::channel::<(&'static str, String)>(16);
        let started = Instant::now();
        runtime.spawn(async move {
            let header = format!(
                "{} pid={} bytes (0 = unavailable)\n",
                crate::build_label(),
                std::process::id()
            );
            let mut lines = VecDeque::new();
            let mut pending = None;
            loop {
                // A new transition supersedes the previous 30-second sample.
                let item = if let Some((event, deadline)) = pending.take() {
                    match tokio::time::timeout_at(deadline, rx.recv()).await {
                        Ok(next) => next,
                        Err(_) => Some(("", sample(&format!("{event}+30s"), started))),
                    }
                } else {
                    rx.recv().await
                };
                let Some((event, line)) = item else { break };
                if !event.is_empty() {
                    pending = Some((event, tokio::time::Instant::now() + Duration::from_secs(30)));
                }
                if lines.len() == 32 {
                    lines.pop_front();
                }
                lines.push_back(line);
                let mut report = header.clone();
                for line in &lines {
                    report.push_str(line);
                }
                let path = path.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    rclash_core::config::write_atomic_secure(&path, report.as_bytes())
                })
                .await;
            }
        });
        Self { started, tx }
    }

    pub(super) fn record(&self, event: &'static str) {
        let _ = self.tx.try_send((event, sample(event, self.started)));
    }
}

impl crate::Client {
    pub(super) fn schedule_heap_trim(&mut self, gpu_delay: Duration) {
        // Keep this independent of page refreshes, including the first
        // controller snapshot after a silent start.
        let tasks = &mut self.window_requests.heap_trim;
        tasks.abort_all();
        while tasks.try_join_next().is_some() {}
        let app = self.app.clone();
        tasks.spawn_on(
            async move {
                tokio::time::sleep(gpu_delay + Duration::from_secs(1)).await;
                if !app.is_visible() || app.is_minimized() == Some(true) {
                    tokio::task::spawn_blocking(rclash_backend::telemetry::optimize_windows_heaps);
                }
            },
            &self.runtime,
        );
    }
}
