use super::*;
use crate::updater;
use rclash_backend::app_update::{self, Package};
use std::net::{Ipv4Addr, TcpStream};

pub(crate) enum AppUpdate {
    Idle,
    Checking,
    Current,
    Downloading(String),
    Ready(String, Package),
    Manual(String),
    Installing,
    Failed,
    RolledBack,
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
                        if settings_match
                            && reachable
                            && (!managed
                                || (store.managed_backend.is_some()
                                    && store.tun_enabled == tun
                                    && store.sysproxy_enabled == proxy
                                    && !store.sysproxy_busy
                                    && matches!(store.health, EndpointHealth::Connected)))
                        {
                            store.resuming_update = false;
                            updater::acknowledge(dir.clone());
                            return true;
                        }
                        if !settings_match
                            || matches!(store.health, EndpointHealth::Error(_))
                            || start.elapsed() > Duration::from_secs(15)
                        {
                            if rollback {
                                store.resuming_update = false;
                                store.last_error =
                                    Some("Proxy recovery failed after rollback".into());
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
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(30))
                .await;
            loop {
                if this
                    .update(cx, |store, cx| {
                        if store.preferences.auto_update
                            && !matches!(store.app_update, AppUpdate::RolledBack)
                        {
                            store.check_app_update(cx);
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

    pub(crate) fn set_auto_update(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.preferences.auto_update = enabled;
        self.save_preferences();
        if enabled {
            self.check_app_update(cx);
        }
        cx.notify();
    }

    pub(crate) fn app_update_action(&mut self, cx: &mut Context<Self>) {
        if !app_update::configured() {
            cx.open_url(&format!("{}/latest", app_update::RELEASES));
            return;
        }
        match &self.app_update {
            AppUpdate::Ready(..) => self.install_update(cx),
            AppUpdate::Manual(version) => {
                cx.open_url(&format!("{}/tag/v{version}", app_update::RELEASES));
            }
            _ => self.check_app_update(cx),
        }
    }

    fn update_error(&mut self, err: impl std::fmt::Display, cx: &mut Context<Self>) {
        self.app_update = AppUpdate::Failed;
        self.push_app_log(LogLevel::Warning, format!("Rclash update: {err}"));
        cx.notify();
    }

    fn check_app_update(&mut self, cx: &mut Context<Self>) {
        if self.resuming_update
            || !matches!(
                self.app_update,
                AppUpdate::Idle
                    | AppUpdate::Failed
                    | AppUpdate::Current
                    | AppUpdate::RolledBack
                    | AppUpdate::Manual(_)
            )
        {
            return;
        }
        let bridge = cx.global::<TokioBridge>().clone();
        let proxy = self.local_proxy_addr();
        self.app_update = AppUpdate::Checking;
        cx.notify();
        let request_proxy = proxy.clone();
        let request =
            bridge.spawn(async move { app_update::check(request_proxy.as_deref()).await });
        cx.spawn(async move |this, cx| {
            let release = match request.await {
                Ok(Ok(Some(release))) => release,
                result => {
                    let _ = this.update(cx, |s, cx| match result {
                        Ok(Ok(_)) => {
                            s.app_update = AppUpdate::Current;
                            cx.notify();
                        }
                        Ok(Err(err)) => s.update_error(err, cx),
                        Err(err) => s.update_error(err, cx),
                    });
                    return;
                }
            };
            let automatic = updater::installation().is_some();
            if this
                .update(cx, |s, cx| {
                    s.app_update = if automatic {
                        AppUpdate::Downloading(release.version.clone())
                    } else {
                        AppUpdate::Manual(release.version.clone())
                    };
                    cx.notify();
                })
                .is_err()
                || !automatic
            {
                return;
            }
            let version = release.version.clone();
            let download = bridge.spawn(async move { release.download(proxy.as_deref()).await });
            let result = download.await;
            let _ = this.update(cx, |s, cx| match result {
                Ok(Ok(package)) => {
                    s.app_update = AppUpdate::Ready(version, package);
                    cx.notify();
                }
                Ok(Err(err)) => s.update_error(err, cx),
                Err(err) => s.update_error(err, cx),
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
            && self.managed_core_status.as_deref() != Some("Starting...")
            && self.preferences.managed_mode_enabled == self.managed_backend.is_some()
            && (!self.sysproxy_enabled || self.managed_backend.is_some())
            && (self.managed_backend.is_none()
                || (self.preferences.tun_enabled == self.tun_enabled
                    && self.preferences.sysproxy_enabled == self.sysproxy_enabled))
    }

    fn install_update(&mut self, cx: &mut Context<Self>) {
        if !self.can_restart() {
            self.last_error =
                Some("Wait for the proxy and configuration to be ready before updating.".into());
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
        let epoch = self.telemetry_epoch;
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
                if !s.can_restart() || s.telemetry_epoch != epoch || s.preferences != prefs {
                    return s.update_error("Settings changed during update", cx);
                }
                if let Err(err) = prefs.save_atomic(&s.paths.preferences_file()) {
                    return s.update_error(err, cx);
                }
                if let Err(err) = handoff.commit() {
                    return s.update_error(err, cx);
                }
                cx.defer(|cx| cx.quit());
            });
        })
        .detach();
    }
}
