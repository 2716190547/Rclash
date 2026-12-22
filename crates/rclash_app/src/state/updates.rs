use super::*;
use crate::updater;
use rclash_backend::app_update::{self, Package};
use std::net::{Ipv4Addr, TcpStream};

pub(crate) enum AppUpdate {
    Idle,
    Checking {
        manual: bool,
        abort: tokio::task::AbortHandle,
    },
    Current,
    Ready(String, Package),
    Manual(String),
    Installing,
    Failed,
    RolledBack,
}

impl AppUpdate {
    pub(crate) fn ready_version(&self) -> Option<&str> {
        match self {
            Self::Ready(version, _) => Some(version),
            _ => None,
        }
    }
}

async fn find_update(
    paths: AppPaths,
    proxy: Option<String>,
    include_beta: bool,
) -> Result<AppUpdate, CoreError> {
    let can_install = updater::can_install();
    if can_install {
        let local_paths = paths.clone();
        let cached =
            tokio::task::spawn_blocking(move || app_update::restore(&local_paths, include_beta))
                .await
                .map_err(|err| CoreError::Validation(err.to_string()))?;
        match cached {
            Ok(Some((version, package))) => return Ok(AppUpdate::Ready(version, package)),
            Ok(None) => {}
            Err(err) => eprintln!("Discarding invalid cached update: {err}"),
        }
    }
    let Some(release) = app_update::check(proxy.as_deref(), include_beta).await? else {
        return Ok(AppUpdate::Current);
    };
    if !can_install {
        return Ok(AppUpdate::Manual(release.version));
    }
    let package = release.download(&paths, proxy.as_deref()).await?;
    Ok(AppUpdate::Ready(release.version, package))
}

fn listening(port: u16) -> bool {
    TcpStream::connect_timeout(
        &(Ipv4Addr::LOCALHOST, port).into(),
        Duration::from_millis(300),
    )
    .is_ok()
}

impl AppStore {
    pub fn start_app_updates(&mut self, cx: &mut Context<Self>) {
        if let Some((dir, settings_match)) = updater::resume_directory(&self.preferences) {
            self.resuming_update = true;
            let rollback = std::env::args_os().any(|a| a == "--update-rollback");
            if rollback {
                self.app_update = AppUpdate::RolledBack;
            }
            let managed = self.preferences.managed_mode_enabled;
            let port = self.preferences.managed_mixed_port;
            let tun = self.preferences.tun_enabled;
            let proxy = self.preferences.sysproxy_enabled;
            updater::log_event(
                "resume",
                format!(
                    "started rollback={rollback} settings_match={settings_match} managed={managed} port={port} tun={tun} sysproxy={proxy}"
                ),
            );
            cx.spawn(async move |this, cx| {
                let start = Instant::now();
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(250))
                        .await;
                    let reachable = !managed
                        || cx
                            .background_executor()
                            .spawn(async move { listening(port) })
                            .await;
                    let done = this.update(cx, |store, cx| {
                        let managed_ready = store.managed_backend.is_some();
                        if settings_match
                            && reachable
                            && (!managed
                                || (managed_ready
                                    && store.tun_enabled == tun
                                    && store.sysproxy_enabled == proxy
                                    && !store.sysproxy_busy
                                    && matches!(store.session.health, EndpointHealth::Connected)))
                        {
                            updater::log_event(
                                "resume",
                                format!(
                                    "ready rollback={rollback} elapsed={}ms",
                                    start.elapsed().as_millis()
                                ),
                            );
                            store.resuming_update = false;
                            updater::acknowledge(dir.clone());
                            return true;
                        }
                        let timed_out = start.elapsed() > updater::RECOVERY_TIMEOUT;
                        let health_err = match &store.session.health {
                            EndpointHealth::Error(err) => Some(err.as_str()),
                            _ => None,
                        };
                        if !settings_match || health_err.is_some() || timed_out {
                            updater::log_event(
                                "resume",
                                format!(
                                    "abort rollback={rollback} elapsed={}ms settings_match={settings_match} timed_out={timed_out} reachable={reachable} managed_ready={managed_ready} tun={}/{tun} sysproxy={}/{proxy} sysproxy_busy={} health={:?}",
                                    start.elapsed().as_millis(),
                                    store.tun_enabled,
                                    store.sysproxy_enabled,
                                    store.sysproxy_busy,
                                    store.session.health
                                ),
                            );
                            if rollback {
                                store.resuming_update = false;
                                let t =
                                    I18nStrings::for_locale(store.preferences.effective_locale());
                                store.last_error = Some(t.update_recovery_failed.into());
                                cx.notify();
                            } else {
                                cx.defer(|cx| cx.quit());
                            }
                            return true;
                        }
                        false
                    });
                    if done.unwrap_or(true) {
                        break;
                    }
                }
            })
            .detach();
        }
        if !app_update::configured() {
            return;
        }
        // An offline restart must not lose a verified download. A rollback
        // must not immediately offer the same failed package again.
        if updater::can_install() {
            let paths = self.paths.clone();
            let resumed = self.resuming_update;
            let include_beta = self.preferences.beta_updates;
            let restore = cx.global::<TokioBridge>().spawn_blocking(move || {
                if resumed {
                    app_update::discard(&paths);
                    return Ok(None);
                }
                app_update::restore(&paths, include_beta)
            });
            cx.spawn(async move |this, cx| match restore.await {
                Ok(Ok(Some((version, package)))) => {
                    let _ = this.update(cx, |store, cx| {
                        if matches!(store.app_update, AppUpdate::Idle) {
                            store.app_update = AppUpdate::Ready(version, package);
                            cx.notify();
                        }
                    });
                }
                Ok(Err(err)) => eprintln!("Discarding invalid cached update: {err}"),
                _ => {}
            })
            .detach();
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(30))
                .await;
            loop {
                if this
                    .update(cx, |store, cx| {
                        if !matches!(store.app_update, AppUpdate::RolledBack) {
                            store.check_app_update(false, cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_secs(6 * 3600))
                    .await;
            }
        })
        .detach();
    }

    pub(crate) fn set_beta_updates(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.preferences.beta_updates == enabled {
            return;
        }
        self.preferences.beta_updates = enabled;
        self.save_preferences();
        if let AppUpdate::Checking { abort, .. } = &self.app_update {
            abort.abort();
            self.app_update = AppUpdate::Idle;
        }
        if enabled {
            self.check_app_update(true, cx);
        } else {
            let drop_ready = match &self.app_update {
                AppUpdate::Ready(version, _) | AppUpdate::Manual(version) => {
                    app_update::is_prerelease(version)
                }
                _ => false,
            };
            if drop_ready {
                let paths = self.paths.clone();
                cx.global::<TokioBridge>().spawn_blocking(move || {
                    app_update::discard(&paths);
                });
                self.app_update = AppUpdate::Idle;
            }
        }
        cx.notify();
    }

    // A delayed click on "Check" must never turn into a restart if the
    // download finishes between rendering the button and handling the click.
    pub(crate) fn request_update_check(&mut self, cx: &mut Context<Self>) {
        if !app_update::configured() {
            cx.open_url(&format!("{}/latest", app_update::RELEASES));
        } else if let AppUpdate::Manual(version) = &self.app_update {
            cx.open_url(&format!("{}/tag/v{version}", app_update::RELEASES));
        } else {
            self.check_app_update(true, cx);
        }
    }

    pub(crate) fn open_update_check(&mut self, cx: &mut Context<Self>) {
        self.set_nav_page(NavPage::Settings, cx);
        self.settings_scroll_to_about = true;
        self.request_update_check(cx);
        cx.notify();
    }

    fn update_error(&mut self, err: impl std::fmt::Display, cx: &mut Context<Self>) {
        if matches!(self.app_update, AppUpdate::Installing) {
            let t = I18nStrings::for_locale(self.preferences.effective_locale());
            self.last_error = Some(t.update_failed.into());
        }
        self.app_update = AppUpdate::Failed;
        updater::log_event("app", &err);
        self.push_app_log(LogLevel::Warning, format!("Rclash update: {err}"));
        cx.notify();
    }

    fn check_app_update(&mut self, manual: bool, cx: &mut Context<Self>) {
        if self.resuming_update {
            return;
        }
        match &mut self.app_update {
            AppUpdate::Ready(..) | AppUpdate::Installing => return,
            AppUpdate::Checking {
                manual: visible, ..
            } => {
                if manual {
                    *visible = true;
                    cx.notify();
                }
                return;
            }
            _ => {}
        }
        let request = cx.global::<TokioBridge>().spawn(find_update(
            self.paths.clone(),
            self.local_proxy_addr(),
            self.preferences.beta_updates,
        ));
        let id = request.id();
        self.app_update = AppUpdate::Checking {
            manual,
            abort: request.abort_handle(),
        };
        if manual {
            cx.notify();
        }
        cx.spawn(async move |this, cx| {
            let result = request
                .await
                .unwrap_or_else(|err| Err(CoreError::Transport(err.to_string())));
            let _ = this.update(cx, |s, cx| {
                let AppUpdate::Checking { manual, ref abort } = s.app_update else {
                    return;
                };
                if abort.id() != id {
                    return;
                }
                match result {
                    Ok(AppUpdate::Current) if !manual => s.app_update = AppUpdate::Idle,
                    Ok(update) => {
                        s.app_update = update;
                        cx.notify();
                    }
                    Err(err) if manual => s.update_error(err, cx),
                    Err(err) => {
                        s.app_update = AppUpdate::Idle;
                        s.push_app_log(LogLevel::Warning, format!("Rclash update: {err}"));
                    }
                }
            });
        })
        .detach();
    }

    fn can_restart(&self) -> bool {
        !self.sysproxy_busy
            && !self.tun_busy
            && !self.service_busy
            && !self.core_download_busy
            && !self.reload_running
            && self.can_import_profiles()
            && !self.managed_stopping
            && self.managed_core_status.as_deref() != Some("Starting...")
            && self.preferences.managed_mode_enabled == self.managed_backend.is_some()
            && (!self.sysproxy_enabled || self.managed_backend.is_some())
            && (self.managed_backend.is_none()
                || (self.preferences.tun_enabled == self.tun_enabled
                    && self.preferences.sysproxy_enabled == self.sysproxy_enabled))
    }

    pub(crate) fn install_update(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.app_update, AppUpdate::Ready(..)) || self.resuming_update {
            return;
        }
        if !self.can_restart() {
            let t = I18nStrings::for_locale(self.preferences.effective_locale());
            self.last_error = Some(t.update_busy.into());
            cx.notify();
            return;
        }
        let AppUpdate::Ready(version, package) =
            std::mem::replace(&mut self.app_update, AppUpdate::Installing)
        else {
            return;
        };
        cx.notify();
        let prefs = self.preferences.clone();
        let epoch = self.session.epoch;
        let managed = self.managed_backend.clone();
        let core = self.resolved_core_binary();
        let bridge = cx.global::<TokioBridge>().clone();
        let task = bridge.spawn(async move {
            let stage = tokio::task::spawn_blocking(move || updater::prepare(package))
                .await
                .map_err(|e| CoreError::Validation(e.to_string()))??;
            if let Some(managed) = managed {
                let core = core.ok_or_else(|| CoreError::NotFound("Managed core".into()))?;
                let binary = match core.path.strip_prefix(&stage.live) {
                    Ok(path) => stage.bundle.join(path),
                    Err(_) => core.path.clone(),
                };
                if !binary.is_file() {
                    return Err(CoreError::NotFound("Core missing from update".into()));
                }
                if prefs.tun_enabled {
                    let running = managed
                        .running_binary_path()
                        .await
                        .ok_or_else(|| CoreError::NotFound("Running TUN core".into()))?;
                    // Both installations must be able to start without prompting.
                    resolve_trusted_core(prefs.core_engine, &core.path, None, false).await?;
                    sync_trusted_core(prefs.core_engine, &binary, Some(&running)).await?;
                    resolve_trusted_core(prefs.core_engine, &core.path, None, false).await?;
                }
                managed
                    .wait_for_mixed_port(prefs.managed_mixed_port)
                    .await?;
            }
            let snapshot = prefs.clone();
            let handoff = tokio::task::spawn_blocking(move || stage.arm(&version, &snapshot))
                .await
                .map_err(|e| CoreError::Validation(e.to_string()))??;
            Ok((handoff, prefs))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                let (handoff, prefs) = match result {
                    Ok(Ok(value)) => value,
                    Ok(Err(err)) => return s.update_error(err, cx),
                    Err(err) => return s.update_error(err, cx),
                };
                if !s.can_restart() || s.session.epoch != epoch || s.preferences != prefs {
                    return s.update_error("Settings changed during update", cx);
                }
                if let Err(err) = prefs.save_atomic(&s.paths.preferences_file()) {
                    return s.update_error(err, cx);
                }
                if let Err(err) = handoff.commit() {
                    return s.update_error(err, cx);
                }
                updater::log_event("app", "handoff committed, quitting for update");
                cx.defer(|cx| cx.quit());
            });
        })
        .detach();
    }
}
