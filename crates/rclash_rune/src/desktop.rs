//! Desktop ownership is independent from the selected controller and the window.
use futures::{future::BoxFuture, stream::BoxStream};
use rclash_backend::{
    core_supervisor::is_port_available,
    desktop::{
        prepare_config, resolve_trusted_core, restore_selector_selections, validator,
        LaunchRuntime, ManagedLaunch,
    },
    detect_active_tun_collision, managed_controller_endpoint, resolve_core_binary_for_engine,
    CrashSafeSystemProxy, DualTrackTunManager, GeoDbManager, ManagedCoreBackend, ManagedCoreConfig,
    OsSystemProxyDriver, OverridePipeline, ProfileStore, RuntimeInjection,
};
use rclash_core::{
    config::{AppPaths, ConcordRelease, CoreChannel, CoreEngine, DnsPreferences, Preferences},
    models::TrafficTakeover,
    traits::CoreBackend,
    CoreError,
};
use rclash_state::managed::{HostEvent, LocalStatus, ManagedHost};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    runtime::Handle,
    sync::{mpsc, Mutex as AsyncMutex},
};

type Backend = Arc<ManagedCoreBackend>;
type Proxy = CrashSafeSystemProxy<OsSystemProxyDriver>;

pub struct DesktopHost {
    paths: AppPaths,
    startup: Preferences,
    runtime: Handle,
    // Serialize staging, transitions, exit notifications and explicit shutdown.
    operations: Arc<AsyncMutex<()>>,
    current: Arc<Mutex<Option<Backend>>>,
    proxy: Arc<Proxy>,
    sender: mpsc::UnboundedSender<HostEvent>,
    events: Mutex<Option<mpsc::UnboundedReceiver<HostEvent>>>,
}

// On macOS a new user process can fail to bind the service's mixed port
// while connections from the old UID are still closing. Concord can change
// TUN without replacing the listener or the service's controller.
fn can_reload_tunnel(engine: CoreEngine, elevated: bool) -> bool {
    cfg!(target_os = "macos") && elevated && engine == CoreEngine::Concord
}

async fn reload_runtime(
    core: &ManagedCoreBackend,
    path: &std::path::Path,
    expected: Option<(bool, u16)>,
) -> Result<(), CoreError> {
    core.reload_runtime_config(path).await?;
    if let Some((enabled, port)) = expected {
        let config = core.get_configs().await?;
        if config.tun.map(|tun| tun.enable) != Some(enabled) {
            return Err(CoreError::Transport(format!(
                "Concord did not confirm tun.enable={enabled}"
            )));
        }
        core.wait_for_mixed_port(port).await?;
    }
    Ok(())
}

impl DesktopHost {
    pub fn new(paths: AppPaths, startup: Preferences, runtime: Handle) -> Result<Self, CoreError> {
        let proxy = Arc::new(Proxy::new(paths.clone(), Arc::new(OsSystemProxyDriver)));
        proxy.recover_if_dirty()?;
        let (sender, events) = mpsc::unbounded_channel();
        Ok(Self {
            paths,
            startup,
            runtime,
            operations: Default::default(),
            current: Default::default(),
            proxy,
            sender,
            events: Mutex::new(Some(events)),
        })
    }

    pub async fn bootstrap(&self) -> Result<(), CoreError> {
        if self.startup.managed_mode_enabled {
            let allow_prompt =
                rclash_backend::app_updater::resume_directory(&self.startup).is_none();
            self.launch("", None, allow_prompt).await?;
        }
        Ok(())
    }

    fn prefs(&self) -> Preferences {
        let path = self.paths.preferences_file();
        if path.exists() {
            Preferences::load_or_default(&path)
        } else {
            self.startup.clone()
        }
    }
    fn current(&self) -> Option<Backend> {
        self.current.lock().unwrap().clone()
    }

    fn set_proxy(&self, p: &Preferences, enabled: bool) -> Result<(), CoreError> {
        if enabled {
            self.proxy
                .set_system_proxy("127.0.0.1", p.managed_mixed_port, &p.sysproxy_bypass)?;
            if !self
                .proxy
                .matches_system_proxy("127.0.0.1", p.managed_mixed_port)
                .is_ok_and(|on| on)
            {
                self.proxy.recover_if_dirty()?;
                return Err(CoreError::Transport("System proxy was not enabled".into()));
            }
        } else {
            self.proxy.recover_if_dirty()?;
        }
        Ok(())
    }

    async fn publish(&self, backend: Option<Backend>) {
        *self.current.lock().unwrap() = backend.clone();
        let Some(core) = backend else { return };
        let (sender, operations, current, proxy) = (
            self.sender.clone(),
            self.operations.clone(),
            self.current.clone(),
            self.proxy.clone(),
        );
        let mut exit = core.subscribe_exit().await;
        let weak = Arc::downgrade(&core);
        self.runtime.spawn(async move {
            if let Some(rx) = exit.as_mut() {
                if rx.wait_for(Option::is_some).await.is_err() {
                    return;
                }
            } else {
                loop {
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    let Some(core) = weak.upgrade() else { return };
                    if !current
                        .lock()
                        .unwrap()
                        .as_ref()
                        .is_some_and(|active| Arc::ptr_eq(active, &core))
                    {
                        return;
                    }
                    match core.service_running().await {
                        Ok(true) => continue,
                        Ok(false) => break,
                        Err(_) if core.get_version().await.is_ok() => continue,
                        Err(_) => break,
                    }
                }
            }
            let _guard = operations.lock().await;
            let Some(core) = weak.upgrade() else { return };
            if current
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|active| Arc::ptr_eq(active, &core))
            {
                *current.lock().unwrap() = None;
                if let Err(err) = proxy.recover_if_dirty() {
                    eprintln!("System proxy recovery: {err}");
                }
                let _ = sender.send(HostEvent::Exited);
            }
        });
    }

    async fn launch(
        &self,
        id: &str,
        tunnel: Option<bool>,
        allow_prompt: bool,
    ) -> Result<(), CoreError> {
        let _guard = self.operations.lock().await;
        let current = self.current();
        if tunnel.is_some() && current.is_none() {
            return Err(CoreError::NotFound("Running managed core".into()));
        }
        let p = self.prefs();
        if let Some(core) = current.as_ref() {
            let Some(enabled) = tunnel else {
                return Ok(());
            };
            if can_reload_tunnel(p.core_engine, core.is_service_elevated()) {
                return self
                    .reload_locked(core, &p, "", None, None, None, Some(enabled))
                    .await;
            }
            if enabled == core.is_service_elevated() {
                return Ok(());
            }
        }
        let tun = tunnel.unwrap_or(p.tun_enabled);
        let port = p.managed_mixed_port;
        if current.is_none() && !is_port_available(port, p.managed_allow_lan, tun) {
            return Err(CoreError::Collision(format!("Port {port} is in use")));
        }
        let engine = p.core_engine;
        let binary = resolve_core_binary_for_engine(
            &self.paths,
            engine,
            p.core_channel,
            p.custom_core_path.as_deref(),
        )
        .ok_or_else(|| CoreError::NotFound(format!("{} core binary", engine.display_name())))?
        .path;
        let store = ProfileStore::new(self.paths.clone());
        let index = rclash_backend::profile_sync::open_library(&store)?;
        let profile = if id.is_empty() {
            index.active_profile_or_first()
        } else {
            index.profiles.iter().find(|p| p.id == id)
        }
        .ok_or_else(|| CoreError::NotFound("Active profile".into()))?;
        GeoDbManager::new(self.paths.clone()).initialize_from_bundled(None)?;
        let controller = managed_controller_endpoint(&self.paths, engine)?;
        let pipeline = OverridePipeline::new(store);
        let outcome = prepare_config(
            &pipeline,
            &index,
            profile,
            &RuntimeInjection::managed(&p, tun).with_controller((!tun).then_some(&controller)),
            Some(&binary),
            None,
        )
        .await;
        if !outcome.success {
            return Err(CoreError::Validation(outcome.error.unwrap_or_default()));
        }
        let binary_path = if tun {
            if let Some(device) = detect_active_tun_collision() {
                return Err(CoreError::Collision(device));
            }
            #[cfg(windows)]
            if tunnel == Some(true) && allow_prompt {
                rclash_backend::desktop::prepare_windows_tun_service(engine, &binary).await?;
            }
            let status = DualTrackTunManager::default()
                .detect_available_track()
                .await;
            if !status.supports_engine(engine) {
                return Err(CoreError::Privilege(if status.service_reachable {
                    "Update rclash_service".into()
                } else {
                    status.guidance
                }));
            }
            resolve_trusted_core(engine, &binary, None, allow_prompt).await?
        } else {
            binary
        };
        let launch = ManagedLaunch {
            config: ManagedCoreConfig {
                engine,
                paths: self.paths.clone(),
                binary_path,
                runtime_config_path: self.paths.runtime_config_file(),
                controller_endpoint: controller,
            },
            mixed_port: port,
            elevated: tun,
            socket: None,
            proxy_backup: self.proxy.current_backup_json(),
            runtime: LaunchRuntime::Profile(pipeline.stage(&outcome)?),
        };
        self.replace_locked(launch, current, &p, !id.is_empty())
            .await
    }

    async fn upgrade_concord(&self, release: &ConcordRelease) -> Result<(), CoreError> {
        let _guard = self.operations.lock().await;
        let p = self.prefs();
        let engine = CoreEngine::Concord;
        if p.core_engine != engine
            || p.core_channel != CoreChannel::Stable
            || std::env::var_os(engine.env_override_var()).is_some()
        {
            return Err(CoreError::Unsupported(
                "Concord stable is no longer selected".into(),
            ));
        }
        let old = self
            .current()
            .ok_or_else(|| CoreError::NotFound("Running Concord".into()))?;
        let config = old.get_configs().await?;
        let tun = config
            .tun
            .ok_or_else(|| CoreError::Validation("Missing Concord TUN state".into()))?
            .enable;
        let elevated = old.is_service_elevated();
        if config.mixed_port != p.managed_mixed_port || (tun && !elevated) {
            return Err(CoreError::Validation(
                "Managed core settings changed".into(),
            ));
        }
        let binary = rclash_backend::concord::verified_binary(&self.paths, release)?;
        let engine_version = old.get_version().await?.version;
        let installed = resolve_core_binary_for_engine(&self.paths, engine, p.core_channel, None)
            .and_then(|resolved| {
                rclash_backend::concord::installed_tag(&self.paths, &resolved.path)
            });
        if rclash_backend::concord::newer(&engine_version, &release.tag)
            || installed.is_some_and(|tag| !rclash_backend::concord::newer(&release.tag, &tag))
        {
            return Err(CoreError::Validation(
                "Concord is already current or newer".into(),
            ));
        }
        let runtime_config_path = self.paths.runtime_config_file();
        // Reuse the exact live YAML and endpoint. Do not re-run subscription scripts on update.
        let yaml = std::fs::read_to_string(&runtime_config_path)?;
        tokio::time::timeout(
            Duration::from_secs(30),
            validator(engine, Some(&binary))
                .validate(&self.paths.runtime_dir(), &runtime_config_path),
        )
        .await
        .map_err(|_| CoreError::Validation("Concord configuration check timed out".into()))??;
        let running = old
            .running_binary_path()
            .await
            .ok_or_else(|| CoreError::NotFound("Current Concord binary".into()))?;
        let binary_path = if elevated {
            resolve_trusted_core(engine, &binary, Some(&running), true).await?
        } else {
            binary
        };
        rclash_backend::verify_sha256_file(&binary_path, &release.sha256)?;
        if std::fs::read_to_string(&runtime_config_path)? != yaml {
            return Err(CoreError::Validation(
                "Runtime configuration changed".into(),
            ));
        }
        let controller_endpoint = old
            .endpoint()
            .cloned()
            .ok_or_else(|| CoreError::NotFound("Current controller".into()))?;
        let launch = ManagedLaunch {
            config: ManagedCoreConfig {
                engine,
                paths: self.paths.clone(),
                binary_path,
                runtime_config_path,
                controller_endpoint,
            },
            mixed_port: p.managed_mixed_port,
            elevated,
            socket: None,
            proxy_backup: self.proxy.current_backup_json(),
            runtime: LaunchRuntime::ConcordUpdate {
                release,
                tun,
                yaml: &yaml,
            },
        };
        self.replace_locked(launch, Some(old), &p, false).await
    }

    async fn replace_locked(
        &self,
        launch: ManagedLaunch<'_>,
        mut current: Option<Backend>,
        p: &Preferences,
        starting: bool,
    ) -> Result<(), CoreError> {
        let previous = current.clone();
        let result = launch
            .replace(&mut current, p.core_engine, p.managed_mixed_port)
            .await;
        let core = match result {
            Ok(core) => core,
            Err(err) => {
                if current.is_none() {
                    self.publish(None).await;
                    self.proxy.recover_if_dirty()?;
                } else if !previous
                    .as_ref()
                    .zip(current.as_ref())
                    .is_some_and(|(a, b)| Arc::ptr_eq(a, b))
                {
                    self.publish(current.clone()).await;
                    if let Some(restored) = current {
                        restore_selector_selections(restored.as_ref(), &p.selected_proxies, None)
                            .await;
                    }
                }
                return Err(err);
            }
        };
        // ManagedLaunch has already verified the mixed port. Let the glyph
        // settle while the host finishes takeover, without publishing a
        // backend that might still have to be rolled back.
        if previous.is_none() && starting {
            let _ = self.sender.send(HostEvent::CoreReady);
        }
        if previous.is_none() && p.sysproxy_enabled {
            if let Err(error) = self.set_proxy(p, true) {
                core.stop_managed().await?;
                return Err(error);
            }
        }
        self.publish(Some(core.clone())).await;
        restore_selector_selections(core.as_ref(), &p.selected_proxies, None).await;
        Ok(())
    }

    async fn reload(
        &self,
        id: &str,
        candidate: Option<String>,
        raw: Option<String>,
        dns: Option<DnsPreferences>,
    ) -> Result<(), CoreError> {
        let _guard = self.operations.lock().await;
        let core = self
            .current()
            .ok_or_else(|| CoreError::NotFound("Running managed core".into()))?;
        let p = self.prefs();
        self.reload_locked(&core, &p, id, candidate, raw, dns, None)
            .await
    }

    async fn reload_locked(
        &self,
        core: &Backend,
        p: &Preferences,
        id: &str,
        candidate: Option<String>,
        raw: Option<String>,
        dns: Option<DnsPreferences>,
        tunnel: Option<bool>,
    ) -> Result<(), CoreError> {
        let elevated = core.is_service_elevated();
        // Once TUN has been disabled in place, a profile or DNS reload must
        // preserve the live switch, even before preferences reach disk.
        let active_tun = if can_reload_tunnel(p.core_engine, elevated) {
            core.get_configs()
                .await?
                .tun
                .ok_or_else(|| CoreError::Transport("Missing Concord TUN state".into()))?
                .enable
        } else {
            elevated
        };
        if tunnel == Some(active_tun) {
            return Ok(());
        }
        if tunnel == Some(true) {
            if let Some(device) = detect_active_tun_collision() {
                return Err(CoreError::Collision(device));
            }
        }
        let store = ProfileStore::new(self.paths.clone());
        let index = rclash_backend::profile_sync::open_library(&store)?;
        let profile = index
            .active_profile_or_first()
            .filter(|profile| id.is_empty() || profile.id == id)
            .ok_or_else(|| CoreError::Validation("Active profile changed".into()))?;
        let pipeline = OverridePipeline::new(store);
        let mut injection = RuntimeInjection::managed(p, tunnel.unwrap_or(active_tun));
        if !elevated {
            injection = injection.with_controller(core.endpoint());
        }
        if let Some(dns) = dns {
            injection.dns = dns;
        }
        let binary = core
            .running_binary_path()
            .await
            .filter(|b| b.is_file())
            .ok_or_else(|| CoreError::NotFound("Running core binary".into()))?;
        let mut outcome = if let Some(source) = raw {
            pipeline
                .prepare_raw(
                    &source,
                    &injection,
                    validator(p.core_engine, Some(&binary)).as_ref(),
                )
                .await
        } else {
            prepare_config(
                &pipeline,
                &index,
                profile,
                &injection,
                Some(&binary),
                candidate,
            )
            .await
        };
        let path = self.paths.runtime_config_file();
        let mut expected = tunnel;
        pipeline
            .reload(
                &mut outcome,
                || {
                    // The pipeline invokes this again with the previous YAML on failure.
                    let check = expected.map(|enabled| (enabled, p.managed_mixed_port));
                    expected = tunnel.map(|_| active_tun);
                    reload_runtime(core, &path, check)
                },
                None,
            )
            .await?;
        restore_selector_selections(core.as_ref(), &p.selected_proxies, None).await;
        Ok(())
    }
}

impl ManagedHost for DesktopHost {
    fn running_binary_path(&self) -> BoxFuture<'_, Option<std::path::PathBuf>> {
        Box::pin(async move { self.current()?.running_binary_path().await })
    }

    fn backend(&self) -> Option<Arc<dyn CoreBackend>> {
        self.current().map(|core| core as Arc<dyn CoreBackend>)
    }
    fn start(&self, id: String) -> BoxFuture<'_, Result<(), CoreError>> {
        Box::pin(async move { self.launch(&id, None, true).await })
    }
    fn service_elevated(&self) -> bool {
        self.current()
            .is_some_and(|core| core.is_service_elevated())
    }
    fn install_concord(&self, release: ConcordRelease) -> BoxFuture<'_, Result<(), CoreError>> {
        Box::pin(async move { self.upgrade_concord(&release).await })
    }
    fn set_tunnel(&self, enabled: bool) -> BoxFuture<'_, Result<(), CoreError>> {
        Box::pin(self.launch("", Some(enabled), true))
    }
    fn set_system_proxy(&self, enabled: bool) -> BoxFuture<'_, Result<(), CoreError>> {
        Box::pin(async move {
            let _guard = self.operations.lock().await;
            let core = self
                .current()
                .ok_or_else(|| CoreError::NotFound("Running managed core".into()))?;
            let p = self.prefs();
            if enabled {
                core.wait_for_mixed_port(p.managed_mixed_port).await?;
            }
            self.set_proxy(&p, enabled)
        })
    }
    fn apply(
        &self,
        id: String,
        dns: Option<DnsPreferences>,
    ) -> BoxFuture<'_, Result<(), CoreError>> {
        Box::pin(async move { self.reload(&id, None, None, dns).await })
    }
    fn apply_candidate(
        &self,
        id: String,
        yaml: Arc<String>,
    ) -> BoxFuture<'_, Result<(), CoreError>> {
        Box::pin(async move {
            self.reload(&id, Some(Arc::unwrap_or_clone(yaml)), None, None)
                .await
        })
    }
    fn apply_chain_config(&self, id: String, yaml: String) -> BoxFuture<'_, Result<(), CoreError>> {
        Box::pin(async move { self.reload(&id, None, Some(yaml), None).await })
    }
    fn stop(&self) -> BoxFuture<'_, Result<(), CoreError>> {
        Box::pin(async move {
            let _guard = self.operations.lock().await;
            self.proxy.recover_if_dirty()?;
            if let Some(core) = self.current() {
                core.stop_managed().await?;
                self.publish(None).await;
            }
            Ok(())
        })
    }
    fn on_system_wake(&self) -> BoxFuture<'_, Result<(), CoreError>> {
        Box::pin(async move {
            let _guard = self.operations.lock().await;
            let Some(core) = self.current() else {
                return Ok(());
            };
            core.client().transport().clear_idle_pool();
            let _ =
                tokio::time::timeout(Duration::from_secs(2), core.client().flush_dns_cache()).await;
            if self.proxy.is_dirty() {
                let p = self.prefs();
                let needs_refresh = cfg!(target_os = "windows")
                    || !self
                        .proxy
                        .matches_system_proxy("127.0.0.1", p.managed_mixed_port)
                        .unwrap_or(false);
                if needs_refresh && core.wait_for_mixed_port(p.managed_mixed_port).await.is_ok() {
                    self.set_proxy(&p, true)?;
                }
            }
            Ok(())
        })
    }
    fn status(&self) -> BoxFuture<'_, Result<LocalStatus, CoreError>> {
        Box::pin(async move {
            let _guard = self.operations.lock().await;
            let Some(core) = self.current() else {
                return Ok(LocalStatus::Stopped);
            };
            let config = core.get_configs().await?;
            Ok(LocalStatus::Running(TrafficTakeover {
                system_proxy: self.proxy.is_dirty()
                    && self
                        .proxy
                        .matches_system_proxy("127.0.0.1", self.prefs().managed_mixed_port)?,
                tun: core.is_service_elevated() && config.tun.is_some_and(|tun| tun.enable),
            }))
        })
    }
    fn events(&self) -> BoxStream<'static, HostEvent> {
        match self.events.lock().unwrap().take() {
            Some(rx) => Box::pin(futures::stream::unfold(rx, |mut rx| async move {
                rx.recv().await.map(|ev| (ev, rx))
            })),
            None => Box::pin(futures::stream::empty()),
        }
    }
}
