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
        if self.preferences.dns.strategy != rclash_core::config::DnsStrategy::Follow
            && !rclash_backend::override_pipeline::dns::supported(engine)
        {
            self.last_error = Some(
                if self.preferences.effective_locale() == SupportedLocale::ZhCn {
                    "请先将 DNS 策略切换为跟随配置"
                } else {
                    "Set DNS to Follow profile before switching cores"
                }
                .into(),
            );
            cx.notify();
            return;
        }
        if self.preferences.core_engine == engine {
            return;
        }
        self.session.chain_delays.invalidate();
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
        let proxy_mode = SubscriptionProxyMode::AutoFallback;
        let proxy_addr = self.local_proxy_addr();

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
                            store.last_error = Some(format!("Core download: {err}"));
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn reload_managed_core_config(&mut self, cx: &mut Context<Self>) {
        self.reload_profile(None, cx);
    }

    pub(super) fn reload_profile(
        &mut self,
        selection: Option<ProfileIndex>,
        cx: &mut Context<Self>,
    ) {
        self.apply_profile(selection, None, false, cx);
    }

    pub fn apply_dns(&mut self, custom_yaml: String, cx: &mut Context<Self>) {
        use rclash_core::config::DnsStrategy;
        let zh = self.preferences.effective_locale() == SupportedLocale::ZhCn;
        if self.reload_running
            || self.activating_profile
            || self.importing_profiles
            || self.subscription_task.is_some()
            || self.tun_busy
            || self.managed_stopping
            || self.session.pending_mode().is_some()
            || self.managed_core_status.as_deref() == Some("Starting...")
        {
            self.last_error = Some(
                if zh {
                    "请等待当前操作完成后再应用 DNS"
                } else {
                    "Wait for the current operation before applying DNS"
                }
                .into(),
            );
            cx.notify();
            return;
        }
        self.dns_report = None;
        let mut dns = self.dns_draft.clone();
        if dns.strategy == DnsStrategy::Custom {
            dns.custom_yaml = custom_yaml;
        }
        let mut injection = RuntimeInjection::managed(&self.preferences, self.tun_enabled);
        injection.dns = dns.clone();
        if let Err(err) = rclash_backend::override_pipeline::dns::validate(&injection) {
            self.last_error = Some(err.to_string());
            cx.notify();
            return;
        }
        if self.managed_backend.is_none() {
            self.preferences.dns = dns;
            self.save_preferences();
            self.last_error = None;
            self.dns_report = Some(
                if zh {
                    "已保存，启动托管内核时校验并应用。"
                } else {
                    "Saved. Validation and application run at managed startup."
                }
                .into(),
            );
            cx.notify();
        } else if self.session.capabilities.can_manage_profiles
            && self.profile_index.active_profile_or_first().is_some()
        {
            self.apply_profile_inner(None, None, false, Some(dns), cx);
        } else {
            self.last_error = Some(
                if zh {
                    "请先切换到本地托管配置"
                } else {
                    "Select the local managed profile first"
                }
                .into(),
            );
            cx.notify();
        }
    }

    pub fn inspect_dns(&mut self, cx: &mut Context<Self>) {
        if !self.session.capabilities.is_managed || self.managed_backend.is_none() {
            return;
        }
        let engine = self.preferences.core_engine;
        let path = self.paths.runtime_config_file();
        let epoch = self.session.epoch;
        let zh = self.preferences.effective_locale() == SupportedLocale::ZhCn;
        let lock = self.config_lock.clone();
        let task = cx.background_spawn(async move {
            let _guard = lock.lock().await;
            let raw = std::fs::read_to_string(path)?;
            rclash_backend::override_pipeline::dns::warnings(&raw, engine, zh)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                if s.session.epoch != epoch || s.reload_running {
                    return;
                }
                s.dns_report = Some(match result {
                    Ok(items) if items.is_empty() => if zh {
                        "运行配置未发现上述风险。实际出口仍需实测。"
                    } else {
                        "No flagged settings. Actual routing still needs verification."
                    }
                    .into(),
                    Ok(items) => items.join(" · "),
                    Err(error) => error.to_string(),
                });
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn apply_profile(
        &mut self,
        selection: Option<ProfileIndex>,
        candidate: Option<rclash_backend::profile_sync::Candidate>,
        background: bool,
        cx: &mut Context<Self>,
    ) {
        self.apply_profile_inner(selection, candidate, background, None, cx);
    }

    fn apply_profile_inner(
        &mut self,
        selection: Option<ProfileIndex>,
        candidate: Option<rclash_backend::profile_sync::Candidate>,
        background: bool,
        dns: Option<rclash_core::config::DnsPreferences>,
        cx: &mut Context<Self>,
    ) {
        if !self.session.capabilities.can_manage_profiles {
            return;
        }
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
        let index = selection
            .clone()
            .unwrap_or_else(|| self.profile_index.clone());
        let active_prof = index.active_profile_or_first().cloned();
        let Some(profile) = active_prof else {
            return;
        };

        let mut injection = RuntimeInjection::managed(&self.preferences, self.tun_enabled)
            .with_controller(
                managed
                    .endpoint()
                    .filter(|_| !managed.is_service_elevated()),
            );
        if let Some(policy) = &dns {
            injection.dns = policy.clone();
        }
        let saved_selections = self.preferences.selected_proxies.clone();
        let resolved_bin = self.resolved_core_binary().map(|r| r.path);

        if self.reload_running {
            self.reload_pending = true;
            return;
        }
        self.reload_running = true;
        self.session.chain_delays.invalidate();
        self.activating_profile = selection.is_some();
        cx.notify();
        let epoch = self.session.epoch;
        let window_epoch = self.window_epoch;
        let config_lock = self.config_lock.clone();
        let switching = selection.is_some() && candidate.is_none();
        let previous_index = switching.then(|| self.profile_index.clone());
        let refresh_id = candidate.as_ref().map(|update| update.id.clone());
        let task = bridge.spawn(async move {
            let _guard = config_lock.lock().await;
            if let Some(previous) = &previous_index {
                if store.try_load_index()? != *previous {
                    return Err(CoreError::Validation("Profile library changed".into()));
                }
            }
            let geodb = GeoDbManager::new(paths.clone());
            let _ = geodb.initialize_from_bundled(None);
            let pipeline = OverridePipeline::new(store).with_candidate(candidate);
            let mut outcome = prepare_runtime(
                &pipeline,
                &index,
                &profile,
                &injection,
                resolved_bin.as_deref(),
            )
            .await;
            if outcome.success {
                let path = paths.runtime_config_file();
                let result = pipeline
                    .reload(
                        &mut outcome,
                        || managed.reload_runtime_config(&path),
                        switching.then_some(&index),
                    )
                    .await;
                restore_selector_selections(managed.as_ref(), &saved_selections, None).await;
                result?;
            }
            Ok::<_, CoreError>(outcome)
        });

        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |store, cx| {
                if let Some(index) = selection {
                    store.activating_profile = false;
                    if let Some(id) = &refresh_id {
                        if !matches!(&res, Ok(Ok(outcome)) if outcome.success) {
                            store.subscription_failed(id);
                        }
                    }
                    // The local index is independent of the currently viewed endpoint.
                    if matches!(&res, Ok(Ok(outcome)) if outcome.success) {
                        store.profile_index = index;
                        if let Some(id) = &refresh_id {
                            if store.editing_target.as_ref()
                                == Some(&EditorTarget::Profile(id.clone()))
                            {
                                store.open_editor_target(EditorTarget::Profile(id.clone()), cx);
                            }
                        }
                    }
                    cx.notify();
                }
                if store.session.epoch != epoch {
                    return;
                }
                store.reload_running = false;
                let previous_error = background.then(|| store.last_error.clone());
                match res {
                    Ok(Ok(mut outcome)) => {
                        if outcome.success {
                            store.dns_report = None;
                            if let Some(policy) = dns {
                                store.preferences.dns = policy;
                                store.save_preferences();
                                store.dns_report =
                                    Some(
                                        if store.preferences.effective_locale()
                                            == SupportedLocale::ZhCn
                                        {
                                            "托管内核已接受 DNS 配置"
                                        } else {
                                            "DNS settings accepted by the managed core"
                                        }
                                        .into(),
                                    );
                            }
                            store.last_error = None;
                            if switching {
                                if let Some(id) = store.profile_index.active_profile_id.clone() {
                                    store.select_profile(id, cx);
                                }
                            }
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
                if let Some(error) = previous_error {
                    store.last_error = error;
                }
                if std::mem::take(&mut store.reload_pending) {
                    store.reload_managed_core_config(cx);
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
        let watched = Arc::downgrade(managed);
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
                    // The user may be viewing another endpoint while the local core runs.
                    if !store
                        .managed_backend
                        .as_ref()
                        .is_some_and(|m| watched.ptr_eq(&Arc::downgrade(m)))
                    {
                        return;
                    }
                    store.managed_exit_watcher = None;
                    store.managed_backend = None;
                    store.managed_core_status = None;
                    if store.session.capabilities.is_managed {
                        store.reset_runtime_telemetry();
                        store.session.health = EndpointHealth::Error(msg.clone());
                    }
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
            || self.activating_profile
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
        let injection = RuntimeInjection {
            engine,
            mixed_port,
            ..RuntimeInjection::managed(&self.preferences, want_tun)
        };
        let saved_selections = self.preferences.selected_proxies.clone();
        let mut prev_managed = self.managed_backend.clone();
        let switching_engine = engine != self.preferences.core_engine;
        let previous_engine = self.preferences.core_engine;
        let previous_port = self.preferences.managed_mixed_port;

        self.managed_core_status = Some("Starting...".into());
        self.session.chain_delays.invalidate();
        self.session.health = EndpointHealth::Reconnecting;
        self.last_error = None;
        self.managed_start_generation = self.managed_start_generation.wrapping_add(1);
        let start_gen = self.managed_start_generation;
        cx.notify();

        let config_lock = self.config_lock.clone();
        let orphan_config_lock = config_lock.clone();
        let task = bridge.spawn(async move {
            let _guard = config_lock.lock().await;
            let runtime_path = paths.runtime_config_file();
            let mut tun_guidance = None;
            let result = async {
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
                    let running = match &prev_managed {
                        Some(prev) => prev.running_binary_path().await,
                        None => None,
                    };
                    resolve_trusted_core(engine, &binary_path, running.as_deref(), allow_prompt)
                        .await?
                } else {
                    binary_path.clone()
                };
                let injection = RuntimeInjection {
                    tun_enable: Some(use_elevated),
                    ..injection
                }
                .with_controller((!use_elevated).then_some(&ctrl_ep));
                let pipeline = OverridePipeline::new(store);
                let outcome =
                    prepare_runtime(&pipeline, &index, &profile, &injection, Some(&binary_path))
                        .await;
                let previous_proxies =
                    if let Some(prev) = prev_managed.as_ref().filter(|_| switching_engine) {
                        tokio::time::timeout(Duration::from_secs(1), prev.get_proxies())
                            .await
                            .ok()
                            .and_then(Result::ok)
                    } else {
                        None
                    };
                let launch = ManagedLaunch {
                    config: ManagedCoreConfig {
                        engine,
                        paths,
                        binary_path: launch_path,
                        runtime_config_path: runtime_path,
                        controller_endpoint: ctrl_ep,
                    },
                    mixed_port,
                    elevated: use_elevated,
                    socket: tun_sock_override.as_deref(),
                    proxy_backup: sysproxy_backup_json,
                };
                let managed = launch
                    .replace(
                        &pipeline,
                        &outcome,
                        &mut prev_managed,
                        previous_engine,
                        previous_port,
                    )
                    .await?;
                restore_selector_selections(managed.as_ref(), &saved_selections, previous_proxies)
                    .await;
                Ok::<_, CoreError>(managed)
            }
            .await;
            let fallback = prev_managed;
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
                                        store.session.health = EndpointHealth::Connected;
                                        store.managed_core_status = Some("Running".into());
                                    } else {
                                        store.attach_running_managed_backend(previous, cx);
                                    }
                                } else {
                                    store.managed_exit_watcher = None;
                                    if store.managed_backend.take().is_some() {
                                        store.reset_runtime_telemetry();
                                    }
                                    store.session.health = EndpointHealth::Error(err.to_string());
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
        self.session
            .connect(managed.clone(), HostCapabilities::DESKTOP);
        self.managed_backend = Some(managed.clone());
        self.session.health = EndpointHealth::Connected;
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
        self.tun_enabled = false;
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
        self.stop_recording_hotkey();
        if let Some(host) = cx.try_global::<crate::hotkeys::GlobalHotkeyHost>() {
            host.0.shutdown();
        }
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
        self.save_preferences();
    }

    pub fn disconnect_external_endpoint(&mut self, cx: &mut Context<Self>) {
        if self.session.capabilities.is_managed {
            return;
        }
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
        } else if matches!(self.session.health, EndpointHealth::Connected) {
            if self.session.capabilities.is_managed {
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
