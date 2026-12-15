use super::*;

impl AppStore {
    pub fn ingest_log_batch(&mut self, batch: Vec<LogEntry>) {
        if !self.log_paused { self.log_view.take(); }
        for entry in batch {
            self.log_buffer.push(entry);
        }
    }

    pub fn push_app_log(&mut self, level: LogLevel, message: impl Into<String>) {
        let payload = message.into();
        eprintln!("[rclash][{}] {}", level.as_mihomo_str(), payload);
        let timestamp_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        if !self.log_paused { self.log_view.take(); }
        self.log_buffer.push(LogEntry {
            level,
            payload,
            timestamp_secs,
        });
    }

    pub fn check_and_log_proxy_env_conflicts(&mut self, force: bool, cx: &mut Context<Self>) {
        let active_mixed_port = if self.core_config.mixed_port > 0 {
            self.core_config.mixed_port
        } else if self.managed_backend.is_some() {
            self.preferences.managed_mixed_port
        } else {
            0
        };
        let tun_enabled = self.effective_tun_enabled();
        if active_mixed_port == 0 && !tun_enabled {
            return;
        }
        let key = (active_mixed_port, tun_enabled);
        if !force && self.last_proxy_env_check_key == Some(key) {
            return;
        }
        self.last_proxy_env_check_key = Some(key);

        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
        let (tx, rx) = async_channel::bounded::<Option<String>>(1);
        bridge.spawn_blocking(move || {
            let conflicts = detect_proxy_env_conflicts(active_mixed_port, tun_enabled);
            let summary =
                format_proxy_env_conflict_summary(&conflicts, active_mixed_port, tun_enabled);
            let _ = tx.send_blocking(summary);
        });

        cx.spawn(async move |this, cx| {
            if let Ok(summary) = rx.recv().await {
                let _ = this.update(cx, |store, cx| {
                    match summary {
                        Some(msg) => {
                            if store.last_logged_proxy_env_warning.as_deref() != Some(msg.as_str())
                            {
                                store.last_logged_proxy_env_warning = Some(msg.clone());
                                store.push_app_log(LogLevel::Warning, msg);
                                cx.notify();
                            }
                        }
                        None => {
                            if store.last_logged_proxy_env_warning.take().is_some() {
                                store.push_app_log(
                                    LogLevel::Info,
                                    format!(
                                        "CLI proxy env conflict cleared (active port {active_mixed_port}, tun={tun_enabled})."
                                    ),
                                );
                                cx.notify();
                            }
                        }
                    }
                });
            }
        })
        .detach();
    }

    pub fn visible_logs(&self) -> Arc<Vec<Arc<LogEntry>>> {
        self.log_view.get_or_init(|| {
            let entries = if self.log_paused {
                let q = self.log_search.trim().to_ascii_lowercase();
                self.log_paused_entries.iter()
                    .filter(|e| q.is_empty() || e.payload.to_ascii_lowercase().contains(&q))
                    .cloned()
                    .collect()
            } else {
                self.log_buffer.filtered(self.log_level, &self.log_search)
            };
            Arc::new(entries)
        }).clone()
    }

    pub fn set_log_level(&mut self, level: LogLevel, cx: &mut Context<Self>) {
        if self.log_level != level {
            self.log_view.take();
            self.log_level = level;
            self.preferences.managed_log_level = level;
            self.save_preferences();
            if self.nav_page == NavPage::Logs && self.window_open {
                self.sync_streams(cx);
            }
            cx.notify();
        }
    }

    pub fn set_log_search(&mut self, query: String, cx: &mut Context<Self>) {
        if self.log_search != query {
            self.log_view.take();
            self.log_search = query;
            self.logs_copied_feedback = false;
            cx.notify();
        }
    }

    pub fn toggle_log_pause(&mut self, cx: &mut Context<Self>) {
        self.log_view.take();
        self.log_paused = !self.log_paused;
        if self.log_paused {
            self.log_paused_entries = self.log_buffer.filtered(self.log_level, "");
        } else {
            self.log_paused_entries.clear();
        }
        cx.notify();
    }

    pub fn clear_logs(&mut self, cx: &mut Context<Self>) {
        self.log_view.take();
        self.log_buffer.clear();
        self.log_paused_entries.clear();
        self.logs_copied_feedback = false;
        self.last_proxy_env_check_key = None;
        self.last_logged_proxy_env_warning = None;
        cx.notify();
    }

    pub fn redacted_visible_logs(&self) -> String {
        self.visible_logs()
            .iter()
            .map(|e| format!("[{}] {}", e.level.as_mihomo_str().to_uppercase(), redact_secrets(&e.payload)))
            .collect::<Vec<_>>()
            .join("\n")
    }
}
