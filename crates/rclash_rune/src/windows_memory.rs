//! Bounded local window trace. Sampling never opens files on the UI thread.
use rclash_backend::telemetry::windows_counters;
use std::{
    collections::VecDeque,
    fmt::Write,
    path::PathBuf,
    time::{Duration, Instant},
};
use tokio::{runtime::Handle, sync::mpsc};

#[derive(Clone)]
pub(super) struct Trace {
    started: Instant,
    tx: mpsc::Sender<(&'static str, String)>,
}

fn sample(event: &str, started: Instant, window: Option<&rune::WindowHandle>) -> String {
    let mut line = format!(
        "{} +{}ms {event}",
        time::OffsetDateTime::now_utc(),
        started.elapsed().as_millis()
    );
    if let Some(c) = windows_counters() {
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
    if let Some(p) = window
        .and_then(rune::WindowHandle::placement)
        .filter(|p| p.scale > 0.)
    {
        let (w, h) = p.content_size;
        let _ = write!(
            line,
            " scale_pct={:.0} px={w}x{h} logical={:.1}x{:.1}",
            p.scale * 100.,
            f64::from(w) / p.scale,
            f64::from(h) / p.scale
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
                let item = if let Some((event, deadline)) = pending {
                    match tokio::time::timeout_at(deadline, rx.recv()).await {
                        Ok(next) => next,
                        Err(_) => {
                            pending = None;
                            Some(("", sample(&format!("{event}+30s"), started, None)))
                        }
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
        self.record_window(event, None);
    }

    pub(super) fn record_window(&self, event: &'static str, window: Option<&rune::WindowHandle>) {
        let _ = self
            .tx
            .try_send((event, sample(event, self.started, window)));
    }

    pub(super) fn teardown(&self) {
        let _ = self
            .tx
            .try_send(("", sample("teardown", self.started, None)));
    }
}

// Sample renderer totals on demand, without enabling per-frame tracking.
pub(super) fn read_gpu(tx: &mut rune::Tx) {
    tx.read_gpu_resources(|s: &mut crate::Client, usage, tx| {
        if let Some(usage) = usage {
            let trace = &s.memory_trace;
            let line = format!(
                "+{}ms gpu epoch={} {}\n",
                trace.started.elapsed().as_millis(),
                usage.device_epoch,
                usage.format_summary()
            );
            // Diagnostic details do not restart the stable-state timer.
            let _ = trace.tx.try_send(("", line));
        }
        tx.live_only();
    });
}

impl crate::WindowRequests {
    pub(super) fn native_visible(&self) -> Option<bool> {
        self.native
            .as_ref()
            .and_then(rune::WindowHandle::native_window)
            .and_then(|window| window.is_visible())
    }

    fn reset_cleanup(&mut self) -> &mut tokio::task::JoinSet<()> {
        self.cleanup.abort_all();
        while self.cleanup.try_join_next().is_some() {}
        &mut self.cleanup
    }
}

impl crate::Client {
    pub(super) fn park_window(&mut self) -> bool {
        // AppHandle::hide goes through release_gpu_when_closed too. Hide only
        // the native window here. Rune's Reveal::Open explicitly recognizes
        // a natively hidden HWND and orders it back in with the same device.
        let Some(window) = self
            .window_requests
            .native
            .as_ref()
            .and_then(rune::WindowHandle::native_window)
        else {
            return false;
        };
        window.set_visible(false);
        if window.is_visible() != Some(false) {
            return false;
        }
        self.window_requests.parked = true;
        let revision = self.window_requests.revision;
        let app = self.app.clone();
        self.window_requests.reset_cleanup().spawn_on(
            async move {
                tokio::time::sleep(crate::GPU_RELEASE_DELAY).await;
                app.update_if(move |s, _| {
                    if !s.window_requests.can_release(revision) || s.visible {
                        return false;
                    }
                    if s.window_requests.native_visible() == Some(true) {
                        s.set_window_visible(true);
                        return true;
                    }
                    s.release_tray_window();
                    false
                });
            },
            &self.runtime,
        );
        true
    }

    pub(super) fn release_tray_window(&mut self) {
        self.window_requests.parked = false;
        // AppHandle::open and close share a last-request-wins queue.
        self.app.close();
        self.schedule_heap_trim(Duration::ZERO);
    }

    pub(super) fn schedule_heap_trim(&mut self, gpu_delay: Duration) {
        // Keep this independent of page refreshes, including the first
        // controller snapshot after a silent start.
        let tasks = self.window_requests.reset_cleanup();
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
