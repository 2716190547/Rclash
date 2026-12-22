use super::*;

impl AppStore {
    pub fn check_managed_collisions(&mut self, cx: &mut Context<Self>) -> bool {
        let report = detect_collisions(
            self.preferences.managed_mixed_port,
            self.preferences.managed_allow_lan,
            self.preferences.tun_enabled,
            None,
        );
        self.apply_managed_collisions(report, cx)
    }

    pub(super) fn apply_managed_collisions(
        &mut self,
        report: CollisionReport,
        cx: &mut Context<Self>,
    ) -> bool {
        let has_blocking = report.collisions.iter().any(|c| {
            matches!(
                c,
                CollisionKind::PortInUse { .. } | CollisionKind::TunInterfaceInUse { .. }
            )
        });
        let report = has_blocking.then_some(report);
        if self.collision_report != report {
            self.collision_report = report;
            cx.notify();
        }
        if has_blocking && self.managed_backend.is_none() && !self.collision_recheck_running {
            self.collision_recheck_running = true;
            self.collision_recheck_generation = self.collision_recheck_generation.wrapping_add(1);
            let generation = self.collision_recheck_generation;
            cx.spawn(async move |this, cx| loop {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                let keep_checking = this.update(cx, |store, cx| {
                    if generation != store.collision_recheck_generation {
                        return false;
                    }
                    if store.collision_report.is_none()
                        || store.managed_backend.is_some()
                        || store.managed_stopping
                    {
                        store.collision_recheck_running = false;
                        return false;
                    }
                    if store.check_managed_collisions(cx) {
                        return true;
                    }
                    store.collision_recheck_running = false;
                    store.start_managed_core_force(cx);
                    false
                });
                if !matches!(keep_checking, Ok(true)) {
                    break;
                }
            })
            .detach();
        }
        has_blocking
    }

    pub fn dismiss_collision(&mut self, cx: &mut Context<Self>) {
        self.collision_report = None;
        cx.notify();
    }

    pub fn resolve_collision_switch_port(&mut self, port: u16, cx: &mut Context<Self>) {
        if self.managed_backend.is_some() || self.collision_report.is_none() {
            return;
        }
        if !self.check_managed_collisions(cx) {
            self.start_managed_core_force(cx);
            return;
        }
        if self.collision_report.as_ref().is_some_and(|report| {
            report.suggested_port == port
                && report
                    .collisions
                    .iter()
                    .all(|collision| !matches!(collision, CollisionKind::TunInterfaceInUse { .. }))
        }) {
            self.start_managed_core_inner(false, self.preferences.core_engine, port, cx);
        }
    }

    pub fn set_core_engine(&mut self, engine: CoreEngine, cx: &mut Context<Self>) {
        if self.preferences.core_engine == engine {
            return;
        }
        self.core_download_status = None;
        if self.managed_backend.is_some() || self.preferences.managed_mode_enabled {
            self.start_managed_core_inner(false, engine, self.preferences.managed_mixed_port, cx);
        } else {
            self.preferences.core_engine = engine;
            self.save_preferences();
            cx.notify();
        }
    }

    pub fn set_core_channel(
        &mut self,
        channel: CoreChannel,
        custom_path: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.managed_core_status.as_deref() == Some("Starting...")
            || self.managed_stopping
            || self.tun_busy
        {
            return;
        }
        let path = custom_path
            .as_deref()
            .map(str::trim)
            .filter(|path| !path.is_empty());
        self.core_download_status = None;
        if self.managed_backend.is_some() {
            self.pending_core_settings = Some((channel, path.map(Into::into)));
        } else {
            self.preferences.core_channel = channel;
            self.preferences.custom_core_path = path.map(Into::into);
            self.pending_core_settings = None;
            self.save_preferences();
        }
        cx.notify();
    }

    pub(crate) fn selected_core_settings(&self) -> (CoreChannel, Option<&std::path::Path>) {
        match &self.pending_core_settings {
            Some((channel, path)) => (*channel, path.as_deref()),
            None => (
                self.preferences.core_channel,
                self.preferences.custom_core_path.as_deref(),
            ),
        }
    }

    pub fn save_managed_core_settings(
        &mut self,
        custom_path: String,
        port: u16,
        cx: &mut Context<Self>,
    ) {
        if port == 0
            || self.managed_core_status.as_deref() == Some("Starting...")
            || self.managed_stopping
            || self.tun_busy
            || self.sysproxy_busy
        {
            return;
        }
        let channel = self.selected_core_settings().0;
        let path = custom_path.trim();
        let path = (!path.is_empty()).then(|| std::path::PathBuf::from(path));
        if self.managed_backend.is_none() {
            self.preferences.core_channel = channel;
            self.preferences.custom_core_path = path;
            self.preferences.managed_mixed_port = port;
            self.pending_core_settings = None;
            self.save_preferences();
            cx.notify();
        } else if channel == self.preferences.core_channel
            && path == self.preferences.custom_core_path
            && port == self.preferences.managed_mixed_port
        {
            self.pending_core_settings = None;
            cx.notify();
        } else {
            self.pending_core_settings = Some((channel, path));
            self.start_managed_core_inner(false, self.preferences.core_engine, port, cx);
        }
    }

    pub fn set_managed_mixed_port(&mut self, port: u16, cx: &mut Context<Self>) {
        let path = self
            .selected_core_settings()
            .1
            .map(|path| path.display().to_string())
            .unwrap_or_default();
        self.save_managed_core_settings(path, port, cx);
    }

    pub fn resolved_core_binary(&self) -> Option<ResolvedCoreBinary> {
        resolve_core_binary_for_engine(
            &self.paths,
            self.preferences.core_engine,
            self.preferences.core_channel,
            self.preferences.custom_core_path.as_deref(),
        )
    }

    pub fn download_core_binary(&mut self, cx: &mut Context<Self>) {
        if self.core_download_busy {
            return;
        }
        let engine = self.preferences.core_engine;
        let channel = self.selected_core_settings().0;
        if channel == CoreChannel::Custom || !engine.supports_release_download() {
            return;
        }
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
        let paths = self.paths.clone();
        let proxy_mode = self.preferences.subscription_proxy_mode;
        let proxy_addr = (self.preferences.managed_mixed_port > 0)
            .then(|| format!("127.0.0.1:{}", self.preferences.managed_mixed_port));

        self.core_download_busy = true;
        self.core_download_status = None;
        cx.notify();

        let task = bridge.spawn(async move {
            CoreReleaseManager::for_engine(engine)
                .download_and_install_for_engine(
                    &paths,
                    engine,
                    channel,
                    proxy_addr.as_deref(),
                    proxy_mode,
                )
                .await
        });

        cx.spawn(async move |this, cx| {
            if let Ok(res) = task.await {
                let _ = this.update(cx, |store, cx| {
                    store.core_download_busy = false;
                    match res {
                        Ok((_path, version)) => {
                            store.core_download_status = Some(version);
                            store.last_error = None;
                        }
                        Err(err) => {
                            store.last_error = Some(err.to_string());
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn reload_managed_core_config(&mut self, cx: &mut Context<Self>) {
        if self.managed_core_status.as_deref() == Some("Starting...") || self.managed_stopping {
            return;
        }
        let Some(managed) = self.managed_backend.clone() else {
            return;
        };
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
        let paths = self.paths.clone();
        let store = ProfileStore::new(paths.clone());
        let index = self.profile_index.clone();
        let active_prof = index.active_profile_or_first().cloned();
        let Some(profile) = active_prof else {
            return;
        };

        let injection = RuntimeInjection {
            engine: self.preferences.core_engine,
            mixed_port: self.preferences.managed_mixed_port,
            allow_lan: self.preferences.managed_allow_lan,
            ipv6: self.preferences.managed_ipv6,
            log_level: self.preferences.managed_log_level,
            routing_mode: Some(self.preferences.routing_mode),
            tun_enable: Some(self.tun_enabled),
            ..Default::default()
        }
        .with_controller(
            managed
                .endpoint()
                .filter(|_| !managed.is_service_elevated()),
        );
        let saved_selections = self.preferences.selected_proxies.clone();
        let resolved_bin = self.resolved_core_binary().map(|r| r.path);

        if self.reload_running {
            self.reload_pending = true;
            return;
        }
        self.reload_running = true;
        let epoch = self.telemetry_epoch;
        let window_epoch = self.window_epoch;
        let (tx, rx) = async_channel::bounded::<Result<PipelineOutcome, CoreError>>(1);
        let config_lock = self.config_lock.clone();
        bridge.spawn(async move {
            let _guard = config_lock.lock().await;
            let geodb = GeoDbManager::new(paths.clone());
            let _ = geodb.initialize_from_bundled(None);
            let outcome = run_pipeline_with_best_validator(
                store,
                &index,
                &profile,
                &injection,
                resolved_bin.as_deref(),
            )
            .await;
            if !outcome.success {
                let _ = tx.send(Ok(outcome)).await;
                return;
            }
            if let Err(err) = managed
                .reload_runtime_config(&paths.runtime_config_file())
                .await
            {
                let _ = tx.send(Err(err)).await;
                return;
            }
            restore_selector_selections(managed.as_ref(), &saved_selections, None).await;
            let _ = tx.send(Ok(outcome)).await;
        });

        cx.spawn(async move |this, cx| {
            let res = rx.recv().await;
            let _ = this.update(cx, |store, cx| {
                if store.telemetry_epoch != epoch {
                    return;
                }
                store.reload_running = false;
                if std::mem::take(&mut store.reload_pending) {
                    store.reload_managed_core_config(cx);
                    return;
                }
                match res {
                    Ok(Ok(mut outcome)) => {
                        if outcome.success {
                            store.last_error = None;
                            store.refresh_all_snapshot(cx);
                        } else {
                            store.last_error = outcome.error.clone();
                        }
                        if store.window_open && window_epoch == store.window_epoch {
                            outcome.base_yaml = String::new();
                            outcome.runtime_yaml = None;
                            store.last_pipeline_outcome = Some(outcome);
                        }
                    }
                    Ok(Err(err)) => store.last_error = Some(err.to_string()),
                    Err(err) => store.last_error = Some(err.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn attach_managed_exit_watcher(
        &mut self,
        managed: &Arc<ManagedCoreBackend>,
        cx: &mut Context<Self>,
    ) {
        self.managed_exit_watcher = None;
        if self.disable_exit_watcher {
            return;
        }
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
        let managed_clone = managed.clone();
        let epoch = self.telemetry_epoch;
        let (tx, rx) = async_channel::bounded::<String>(1);

        let handle = bridge.spawn_cancellable(async move {
            let Some(mut exit_rx) = managed_clone.subscribe_exit().await else {
                return;
            };
            while exit_rx.changed().await.is_ok() {
                let maybe_msg = { exit_rx.borrow().clone() };
                if let Some(msg) = maybe_msg {
                    if !msg.is_empty() {
                        let _ = tx.send(msg).await;
                    }
                    break;
                }
            }
        });
        self.managed_exit_watcher = Some(handle);

        cx.spawn(async move |this, cx| {
            if let Ok(msg) = rx.recv().await {
                let _ = this.update(cx, |store, cx| {
                    if store.telemetry_epoch != epoch {
                        return;
                    }
                    store.cancel_telemetry_tasks();
                    store.managed_exit_watcher = None;
                    store.managed_backend = None;
                    store.backend = None;
                    store.active_endpoint = None;
                    store.managed_core_status = None;
                    store.health = EndpointHealth::Error(msg.clone());
                    store.last_error = Some(msg);
                    store.notify_tray(cx);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(super) fn check_before_start(&mut self, cx: &mut Context<Self>) {
        // The macOS TUN probe launches netstat. Publish the pending state before
        // waiting, and never apply a report to a different port or TUN setting.
        let port = self.preferences.managed_mixed_port;
        let lan = self.preferences.managed_allow_lan;
        let tun = self.preferences.tun_enabled;
        let previous = self.managed_core_status.replace("Starting...".into());
        let generation = self.collision_recheck_generation;
        self.managed_collision_probe = true;
        cx.notify();
        let probe = cx
            .background_executor()
            .spawn(async move { detect_collisions(port, lan, tun, None) });
        cx.spawn(async move |this, cx| {
            let report = probe.await;
            let _ = this.update(cx, |store, cx| {
                if generation != store.collision_recheck_generation
                    || !store.managed_collision_probe
                    || store.managed_stopping
                    || store.managed_core_status.as_deref() != Some("Starting...")
                {
                    return;
                }
                store.managed_collision_probe = false;
                store.managed_core_status = previous;
                cx.notify();
                if port != store.preferences.managed_mixed_port
                    || lan != store.preferences.managed_allow_lan
                    || tun != store.preferences.tun_enabled
                {
                    store.start_managed_core(cx);
                    return;
                }
                if !store.apply_managed_collisions(report, cx) {
                    store.start_managed_core_force(cx);
                }
            });
        })
        .detach();
    }

    pub fn start_managed_core(&mut self, cx: &mut Context<Self>) {
        self.start_managed_core_inner(
            true,
            self.preferences.core_engine,
            self.preferences.managed_mixed_port,
            cx,
        );
    }

    pub fn start_managed_core_force(&mut self, cx: &mut Context<Self>) {
        self.start_managed_core_inner(
            false,
            self.preferences.core_engine,
            self.preferences.managed_mixed_port,
            cx,
        );
    }

    pub(super) fn start_managed_core_inner(
        &mut self,
        check_collisions: bool,
        engine: CoreEngine,
        mixed_port: u16,
        cx: &mut Context<Self>,
    ) {
        if self.tun_busy
            || self.sysproxy_busy
            || self.managed_stopping
            || self.managed_core_status.as_deref() == Some("Starting...")
        {
            return;
        }
        if check_collisions && !self.profile_index.profiles.is_empty() {
            self.check_before_start(cx);
            return;
        }
        let paths = self.paths.clone();
        let store = ProfileStore::new(paths.clone());
        let index = self.profile_index.clone();
        let active_prof = index.active_profile_or_first().cloned();

        let Some(profile) = active_prof else {
            self.last_error = Some(
                "No active profile available for Managed Core. Import from Clash Verge or add a subscription in Profiles."
                    .into(),
            );
            cx.notify();
            return;
        };

        let (channel, selected_custom_path) =
            self.pending_core_settings.take().unwrap_or_else(|| {
                (
                    self.preferences.core_channel,
                    self.preferences.custom_core_path.clone(),
                )
            });
        let Some(resolved) = resolve_core_binary_for_engine(
            &paths,
            engine,
            channel,
            selected_custom_path.as_deref(),
        ) else {
            self.last_error = Some(format!(
                "No {} sidecar or custom core binary found. Configure a path in Settings.",
                engine.display_name()
            ));
            cx.notify();
            return;
        };
        let binary_path = resolved.path;

        self.collision_report = None;
        self.managed_collision_probe = false;
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            eprintln!("[rclash] TokioBridge missing");
            return;
        };

        let ctrl_ep = match managed_controller_endpoint(&paths, engine) {
            Ok(endpoint) => endpoint,
            Err(err) => {
                self.last_error = Some(err.to_string());
                cx.notify();
                return;
            }
        };
        let want_tun = self.preferences.tun_enabled;
        let allow_prompt = !self.resuming_update;
        let update_guidance =
            I18nStrings::for_locale(self.preferences.effective_locale()).home_tun_update_guidance;
        let tun_sock_override = self.tun_service_socket_override.clone();
        let sysproxy_backup_json =
            CrashSafeSystemProxy::new(paths.clone(), Arc::new(OsSystemProxyDriver))
                .current_backup_json();

        let allow_lan = self.preferences.managed_allow_lan;
        let changing_port = mixed_port != self.preferences.managed_mixed_port;
        if changing_port && !is_port_available(mixed_port, allow_lan, want_tun) {
            self.last_error = Some(format!("Port {mixed_port} is unavailable"));
            cx.notify();
            return;
        }
        let ipv6 = self.preferences.managed_ipv6;
        let log_level = self.preferences.managed_log_level;
        let routing_mode = self.preferences.routing_mode;
        let saved_selections = self.preferences.selected_proxies.clone();
        let prev_managed = self.managed_backend.clone();
        let switching_engine = engine != self.preferences.core_engine;
        let previous_engine = self.preferences.core_engine;
        let previous_port = self.preferences.managed_mixed_port;

        self.managed_core_status = Some("Starting...".into());
        self.health = EndpointHealth::Reconnecting;
        self.last_error = None;
        self.managed_start_generation = self.managed_start_generation.wrapping_add(1);
        let start_gen = self.managed_start_generation;
        cx.notify();

        let config_lock = self.config_lock.clone();
        let orphan_config_lock = config_lock.clone();
        let task = bridge.spawn(async move {
            let _guard = config_lock.lock().await;
            let runtime_path = paths.runtime_config_file();
            let previous_config = if let Some(managed) = &prev_managed {
                managed
                    .running_binary_path()
                    .await
                    .zip(managed.endpoint())
                    .map(|(binary_path, endpoint)| ManagedCoreConfig {
                        engine: previous_engine,
                        paths: paths.clone(),
                        binary_path,
                        runtime_config_path: runtime_path.clone(),
                        controller_endpoint: endpoint.clone(),
                    })
            } else {
                None
            };
            let previous_yaml = prev_managed
                .as_ref()
                .and_then(|_| std::fs::read(&runtime_path).ok());
            let mut stopped = false;
            let mut tun_guidance = None;
            let result = async {
                if prev_managed.is_some()
                    && (previous_yaml.is_none()
                        || !previous_config
                            .as_ref()
                            .is_some_and(|config| config.binary_path.is_file()))
                {
                    return Err(CoreError::Validation(
                        "Cannot prepare managed core rollback".into(),
                    ));
                }
                GeoDbManager::new(paths.clone()).initialize_from_bundled(None)?;
                let use_elevated = if want_tun {
                    let mgr = match tun_sock_override.as_ref() {
                        Some(s) => DualTrackTunManager::new(s.clone()),
                        None => DualTrackTunManager::default(),
                    };
                    let status = mgr.detect_available_track().await;
                    if status.supports_engine(engine) {
                        true
                    } else {
                        if status.service_reachable && prev_managed.is_some() {
                            return Err(CoreError::Privilege(update_guidance.into()));
                        }
                        tun_guidance = Some(if status.service_reachable {
                            update_guidance.into()
                        } else {
                            status.guidance
                        });
                        false
                    }
                } else {
                    false
                };
                let launch_path = if use_elevated && tun_sock_override.is_none() {
                    let running = previous_config
                        .as_ref()
                        .map(|config| config.binary_path.as_path());
                    resolve_trusted_core(engine, &binary_path, running, allow_prompt).await?
                } else {
                    binary_path.clone()
                };
                let injection = RuntimeInjection {
                    engine,
                    mixed_port,
                    allow_lan,
                    ipv6,
                    log_level,
                    routing_mode: Some(routing_mode),
                    tun_enable: Some(use_elevated),
                    ..Default::default()
                }
                .with_controller((!use_elevated).then_some(&ctrl_ep));
                let outcome = run_pipeline_with_best_validator(
                    store,
                    &index,
                    &profile,
                    &injection,
                    Some(&binary_path),
                )
                .await;
                let runtime_yaml = outcome
                    .runtime_yaml
                    .filter(|_| outcome.success)
                    .ok_or_else(|| {
                        CoreError::Validation(
                            outcome
                                .error
                                .unwrap_or_else(|| "override pipeline failed".into()),
                        )
                    })?;

                let previous_proxies =
                    if let Some(prev) = prev_managed.as_ref().filter(|_| switching_engine) {
                        tokio::time::timeout(Duration::from_secs(1), prev.get_proxies())
                            .await
                            .ok()
                            .and_then(Result::ok)
                    } else {
                        None
                    };
                if let Some(prev) = &prev_managed {
                    stopped = true;
                    prev.stop_managed().await?;
                }
                let managed = launch_managed_backend(
                    ManagedCoreConfig {
                        engine,
                        paths: paths.clone(),
                        binary_path: launch_path,
                        runtime_config_path: runtime_path.clone(),
                        controller_endpoint: ctrl_ep,
                    },
                    mixed_port,
                    use_elevated,
                    tun_sock_override.as_deref(),
                    &runtime_yaml,
                    sysproxy_backup_json.clone(),
                )
                .await?;
                restore_selector_selections(managed.as_ref(), &saved_selections, previous_proxies)
                    .await;
                Ok::<_, CoreError>(managed)
            }
            .await;
            let fallback = if result.is_ok() {
                None
            } else if !stopped {
                prev_managed
            } else if let (Some(prev), Some(config), Some(yaml)) =
                (prev_managed, previous_config, previous_yaml)
            {
                let restore = async {
                    write_atomic_secure(&runtime_path, &yaml)?;
                    write_atomic_secure(&paths.last_good_config_file(), &yaml)?;
                    launch_managed_backend(
                        config,
                        previous_port,
                        prev.is_service_elevated(),
                        tun_sock_override.as_deref(),
                        &String::from_utf8_lossy(&yaml),
                        sysproxy_backup_json,
                    )
                    .await
                }
                .await;
                if let Err(err) = &restore {
                    eprintln!("[rclash] previous managed core could not be restored: {err}");
                }
                restore.ok()
            } else {
                None
            };
            (result, fallback, tun_guidance)
        });

        cx.spawn(async move |this, cx| {
            if let Ok((res, fallback, tun_guidance)) = task.await {
                let stale_managed = this
                    .update(cx, |store, cx| {
                        if store.managed_start_generation != start_gen {
                            return res.ok().or(fallback);
                        }
                        match res {
                            Ok(managed) => {
                                store.preferences.core_engine = engine;
                                store.preferences.core_channel = channel;
                                store.preferences.custom_core_path = selected_custom_path;
                                store.preferences.managed_mixed_port = mixed_port;
                                store.attach_running_managed_backend(managed, cx);
                                store.tun_guidance = tun_guidance;
                                store.collision_report = None;
                                store.last_error = None;
                                bridge.spawn_blocking(store.preference_write());
                                store.push_app_log(
                                    LogLevel::Info,
                                    format!(
                                        "Managed core started (engine={}, port={}, tun={}).",
                                        engine.display_name(),
                                        store.preferences.managed_mixed_port,
                                        store.tun_enabled
                                    ),
                                );
                                if store.preferences.sysproxy_enabled {
                                    if !store.sysproxy_enabled {
                                        store.toggle_system_proxy(cx);
                                    } else {
                                        store.sync_system_proxy_if_enabled(cx);
                                    }
                                }
                                store.check_and_log_proxy_env_conflicts(true, cx);
                            }
                            Err(err) => {
                                eprintln!("[rclash] start_managed_core failed: {err}");
                                if let Some(previous) = fallback {
                                    if store
                                        .managed_backend
                                        .as_ref()
                                        .is_some_and(|m| Arc::ptr_eq(m, &previous))
                                    {
                                        store.health = EndpointHealth::Connected;
                                        store.managed_core_status = Some("Running".into());
                                    } else {
                                        store.attach_running_managed_backend(previous, cx);
                                    }
                                } else {
                                    store.managed_exit_watcher = None;
                                    if store.managed_backend.take().is_some() {
                                        store.cancel_telemetry_tasks();
                                        store.backend = None;
                                        store.active_endpoint = None;
                                        store.capabilities = BackendCapabilities::default();
                                    }
                                    store.health = EndpointHealth::Error(err.to_string());
                                    store.managed_core_status = None;
                                }
                                store.last_error = Some(err.to_string());
                            }
                        }
                        store.notify_tray(cx);
                        cx.notify();
                        None
                    })
                    .ok()
                    .flatten();
                if let Some(orphan) = stale_managed {
                    let config_lock = orphan_config_lock.clone();
                    bridge.spawn(async move {
                        let _guard = config_lock.lock().await;
                        let _ = tokio::time::timeout(Duration::from_secs(6), orphan.stop_managed())
                            .await;
                    });
                }
            }
        })
        .detach();
    }

    pub(super) fn attach_running_managed_backend(
        &mut self,
        managed: Arc<ManagedCoreBackend>,
        cx: &mut Context<Self>,
    ) {
        self.managed_exit_watcher = None;
        self.reset_runtime_telemetry();
        self.capabilities = managed.capabilities();
        self.active_endpoint = managed.endpoint().cloned();
        self.managed_backend = Some(managed.clone());
        self.backend = Some(managed.clone());
        self.health = EndpointHealth::Connected;
        self.connected_since = Some(Instant::now());
        self.tun_enabled = managed.is_service_elevated();
        self.preferences.tun_enabled = self.tun_enabled;
        self.preferences.managed_mode_enabled = true;
        self.managed_core_status = Some("Running".into());
        if !self.tun_enabled {
            self.attach_managed_exit_watcher(&managed, cx);
        }
        self.refresh_all_snapshot(cx);
        self.sync_streams(cx);
    }

    pub fn stop_managed_core(&mut self, cx: &mut Context<Self>) {
        if self.sysproxy_busy || self.tun_busy || self.managed_stopping {
            return;
        }
        self.managed_start_generation = self.managed_start_generation.wrapping_add(1);
        self.collision_recheck_generation = self.collision_recheck_generation.wrapping_add(1);
        self.managed_collision_probe = false;
        self.collision_recheck_running = false;
        self.collision_report = None;
        self.last_error = None;
        self.managed_exit_watcher = None;
        self.reset_runtime_telemetry();
        let mut waiting_stop = false;
        if let Some(managed) = self.managed_backend.take() {
            if let Some(bridge) = cx.try_global::<TokioBridge>().cloned() {
                let config_lock = self.config_lock.clone();
                waiting_stop = true;
                self.managed_stopping = true;
                self.managed_core_status = Some("Stopping...".into());
                let task = bridge.spawn(async move {
                    let _guard = config_lock.lock().await;
                    let _ =
                        tokio::time::timeout(Duration::from_secs(6), managed.stop_managed()).await;
                });
                cx.spawn(async move |this, cx| {
                    let _ = task.await;
                    let _ = this.update(cx, |store, cx| {
                        store.managed_stopping = false;
                        if store.managed_core_status.as_deref() == Some("Stopping...") {
                            store.managed_core_status = None;
                        }
                        store.notify_tray(cx);
                        cx.notify();
                    });
                })
                .detach();
            }
        }
        self.backend = None;
        self.active_endpoint = None;
        self.capabilities = BackendCapabilities::default();
        self.health = EndpointHealth::Disconnected;
        self.preferences.managed_mode_enabled = false;
        if !waiting_stop {
            self.managed_core_status = None;
        }
        if self.sysproxy_enabled {
            self.sysproxy_enabled = false;
            self.preferences.sysproxy_enabled = false;
            self.apply_system_proxy(false, cx);
        }
        cx.background_executor()
            .spawn({
                let write = self.preference_write();
                async move { write() }
            })
            .detach();
        self.notify_tray(cx);
        cx.notify();
    }

    pub fn shutdown_for_quit(&mut self, cx: &mut Context<Self>) {
        if let Some(operation) = self.pending_proxy_operation.take() {
            let _ = cx.foreground_executor().block_on(operation);
        }
        self.managed_exit_watcher = None;
        self.cancel_telemetry_tasks();
        let proxy = CrashSafeSystemProxy::new(self.paths.clone(), Arc::new(OsSystemProxyDriver));
        if proxy.is_dirty() {
            let _ = proxy.clear_system_proxy();
        }
        self.sysproxy_enabled = false;
        self.sysproxy_busy = false;
        if let Some(managed) = self.managed_backend.take() {
            if let Some(bridge) = cx.try_global::<TokioBridge>().cloned() {
                let stop_res = bridge.block_on(async move {
                    tokio::time::timeout(Duration::from_secs(6), managed.stop_managed()).await
                });
                match stop_res {
                    Ok(Ok(())) => {}
                    Ok(Err(err)) => {
                        crate::updater::log_event(
                            "shutdown",
                            format!("stop_managed failed during quit: {err}"),
                        );
                    }
                    Err(_) => {
                        crate::updater::log_event(
                            "shutdown",
                            "stop_managed timed out after 6s during quit",
                        );
                    }
                }
            }
        } else if self.managed_stopping {
            if let Some(bridge) = cx.try_global::<TokioBridge>().cloned() {
                let config_lock = self.config_lock.clone();
                let _ = bridge.block_on(async move {
                    let _ = tokio::time::timeout(Duration::from_secs(6), config_lock.lock()).await;
                });
            }
            self.managed_stopping = false;
        }
        self.backend = None;
        self.save_preferences();
    }

    pub fn disconnect_external_endpoint(&mut self, cx: &mut Context<Self>) {
        self.backend = None;
        self.active_endpoint = None;
        self.capabilities = BackendCapabilities::default();
        self.health = EndpointHealth::Disconnected;
        self.reset_runtime_telemetry();
        self.notify_tray(cx);
        cx.notify();
    }

    pub fn toggle_proxy_power(&mut self, cx: &mut Context<Self>) {
        if self.managed_stopping {
            return;
        }
        if self.managed_core_status.as_deref() == Some("Starting...") {
            self.stop_managed_core(cx);
        } else if matches!(self.health, EndpointHealth::Connected) {
            if self.capabilities.is_managed {
                self.stop_managed_core(cx);
            } else {
                self.disconnect_external_endpoint(cx);
            }
        } else if self.preferences.managed_mode_enabled || !self.profile_index.profiles.is_empty() {
            self.start_managed_core(cx);
        } else {
            self.discover_and_connect(cx);
        }
    }
}
