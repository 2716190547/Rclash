//! Lightweight desktop host for the Rune shell.
//!
//! The UI only talks to ManagedHost. Core startup, profile validation,
//! runtime file promotion and crash-safe system proxy handling stay here so
//! the same lifecycle can be reused by other Rune desktop entry points.

use futures::{future::BoxFuture, stream::BoxStream};
use rclash_backend::{
    managed_controller_endpoint, resolve_core_binary_for_engine, ConcordCliValidator,
    CoreSupervisor, CrashSafeSystemProxy, GeoDbManager, ManagedCoreBackend, MihomoCliValidator,
    MihomoClient, OsSystemProxyDriver, OverridePipeline, RuntimeInjection, ServiceIpcClient,
    SubprocessScriptEngine, YamlSyntaxValidator,
};
use rclash_core::{
    config::{AppPaths, CoreEngine, Preferences, ProfileIndex},
    models::{CoreEndpoint, EndpointTransport, OverrideKind, TlsMode, TrafficTakeover},
    CoreError,
};
use rclash_state::managed::{HostEvent, LocalStatus, ManagedHost};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};
use tokio::{
    runtime::Handle,
    sync::mpsc::{self, UnboundedReceiver, UnboundedSender},
};

struct HostState {
    backend: Option<Arc<ManagedCoreBackend>>,
    status: LocalStatus,
    events: Option<UnboundedReceiver<HostEvent>>,
    event_tx: UnboundedSender<HostEvent>,
}

/// Desktop-local owner of the managed core and OS takeover state.
pub struct DesktopHost {
    paths: AppPaths,
    preferences: Mutex<Preferences>,
    runtime: Handle,
    controller: CoreEndpoint,
    state: Arc<Mutex<HostState>>,
}

impl DesktopHost {
    pub fn new(
        paths: AppPaths,
        preferences: Preferences,
        runtime: Handle,
    ) -> Result<Self, CoreError> {
        let controller = managed_controller_endpoint(&paths, preferences.core_engine)?;
        let (event_tx, event_rx) = mpsc::unbounded_channel();
        let host = Self {
            paths,
            preferences: Mutex::new(preferences),
            runtime,
            controller,
            state: Arc::new(Mutex::new(HostState {
                backend: None,
                status: LocalStatus::Stopped,
                events: Some(event_rx),
                event_tx,
            })),
        };
        let _ = CrashSafeSystemProxy::new(host.paths.clone(), Arc::new(OsSystemProxyDriver))
            .recover_if_dirty();
        Ok(host)
    }

    pub fn controller_endpoint(&self) -> CoreEndpoint {
        self.controller.clone()
    }

    pub fn should_bootstrap(&self) -> bool {
        self.preferences
            .lock()
            .map(|p| p.managed_mode_enabled)
            .unwrap_or(false)
    }

    pub async fn bootstrap(&self) -> Result<(), CoreError> {
        if self.should_bootstrap() {
            let id = self.active_profile_id()?;
            self.start_inner(id).await
        } else {
            Ok(())
        }
    }

    fn active_profile_id(&self) -> Result<String, CoreError> {
        let store = rclash_backend::ProfileStore::new(self.paths.clone());
        let index = rclash_backend::profile_sync::open_library(&store)?;
        index
            .active_profile_or_first()
            .map(|p| p.id.clone())
            .ok_or_else(|| CoreError::NotFound("Active profile".into()))
    }

    async fn prepare_runtime(
        &self,
        index: &ProfileIndex,
        profile_id: &str,
    ) -> Result<rclash_backend::override_pipeline::PipelineOutcome, CoreError> {
        let profile = index
            .profiles
            .iter()
            .find(|p| p.id == profile_id)
            .ok_or_else(|| CoreError::NotFound(profile_id.to_owned()))?;
        let prefs = self
            .preferences
            .lock()
            .map_err(|_| CoreError::Transport("preferences lock poisoned".into()))?
            .clone();
        let store = rclash_backend::ProfileStore::new(self.paths.clone());
        let injection = RuntimeInjection {
            engine: prefs.core_engine,
            mixed_port: prefs.managed_mixed_port,
            allow_lan: prefs.managed_allow_lan,
            ipv6: prefs.managed_ipv6,
            log_level: prefs.managed_log_level,
            routing_mode: Some(prefs.routing_mode),
            tun_enable: Some(prefs.tun_enabled),
            ..Default::default()
        };
        let injection = if prefs.tun_enabled {
            injection
        } else {
            injection.with_controller(Some(&self.controller))
        };
        let pipeline = OverridePipeline::new(store);
        let validator = match prefs.core_engine {
            CoreEngine::Mihomo => resolve_core_binary_for_engine(
                &self.paths,
                prefs.core_engine,
                prefs.core_channel,
                prefs.custom_core_path.as_deref(),
            )
            .map(|binary| {
                Box::new(MihomoCliValidator {
                    mihomo_bin: binary.path,
                }) as Box<dyn rclash_backend::override_pipeline::ConfigValidator>
            }),
            CoreEngine::Concord => resolve_core_binary_for_engine(
                &self.paths,
                prefs.core_engine,
                prefs.core_channel,
                prefs.custom_core_path.as_deref(),
            )
            .map(|binary| {
                Box::new(ConcordCliValidator {
                    binary_path: binary.path,
                }) as Box<dyn rclash_backend::override_pipeline::ConfigValidator>
            }),
            _ => None,
        };
        let script_engine = SubprocessScriptEngine::from_discovered().ok();
        let has_script = index
            .global_overrides
            .iter()
            .chain(&profile.overrides)
            .any(|o| o.enabled && o.kind == OverrideKind::JsScript);
        if has_script && script_engine.is_none() {
            return Err(CoreError::ScriptSandbox(
                "rclash_script_runner is required for enabled JavaScript overrides".into(),
            ));
        }
        let script_engine =
            script_engine.unwrap_or_else(|| SubprocessScriptEngine::new(PathBuf::new()));
        if let Some(validator) = validator {
            Ok(pipeline
                .prepare(
                    index,
                    profile,
                    &injection,
                    &script_engine,
                    validator.as_ref(),
                )
                .await)
        } else {
            Ok(pipeline
                .prepare(
                    index,
                    profile,
                    &injection,
                    &script_engine,
                    &YamlSyntaxValidator,
                )
                .await)
        }
    }

    fn validator(
        &self,
        prefs: &Preferences,
    ) -> Box<dyn rclash_backend::override_pipeline::ConfigValidator> {
        match prefs.core_engine {
            CoreEngine::Mihomo => resolve_core_binary_for_engine(
                &self.paths,
                prefs.core_engine,
                prefs.core_channel,
                prefs.custom_core_path.as_deref(),
            )
            .map(|binary| {
                Box::new(MihomoCliValidator {
                    mihomo_bin: binary.path,
                }) as Box<dyn rclash_backend::override_pipeline::ConfigValidator>
            }),
            CoreEngine::Concord => resolve_core_binary_for_engine(
                &self.paths,
                prefs.core_engine,
                prefs.core_channel,
                prefs.custom_core_path.as_deref(),
            )
            .map(|binary| {
                Box::new(ConcordCliValidator {
                    binary_path: binary.path,
                }) as Box<dyn rclash_backend::override_pipeline::ConfigValidator>
            }),
            _ => None,
        }
        .unwrap_or_else(|| Box::new(YamlSyntaxValidator))
    }

    async fn apply_outcome(
        &self,
        backend: &ManagedCoreBackend,
        pipeline: &OverridePipeline,
        outcome: &rclash_backend::PipelineOutcome,
    ) -> Result<(), CoreError> {
        if !outcome.success {
            return Err(CoreError::Validation(
                outcome
                    .error
                    .clone()
                    .unwrap_or_else(|| "Invalid runtime configuration".into()),
            ));
        }
        let update = pipeline.stage(outcome)?;
        backend
            .reload_runtime_config(&self.paths.runtime_config_file())
            .await?;
        update.confirm()?;
        Ok(())
    }

    async fn start_elevated(
        &self,
        prefs: &Preferences,
        runtime_yaml: &str,
    ) -> Result<Arc<ManagedCoreBackend>, CoreError> {
        let binary = rclash_backend::tun_service::trusted_service_core_path(prefs.core_engine);
        if !binary.is_file() {
            return Err(CoreError::Privilege(format!(
                "Trusted {} core is not installed at {}",
                prefs.core_engine.display_name(),
                binary.display()
            )));
        }
        let mut ipc = ServiceIpcClient::connect_default().await?;
        let geodb_sources = GeoDbManager::new(self.paths.clone())
            .statuses()
            .into_iter()
            .filter(|status| status.exists)
            .map(|status| {
                let name =
                    if prefs.core_engine == CoreEngine::Concord && status.name == "geosite.dat" {
                        "GeoSite.dat".to_owned()
                    } else {
                        status.name
                    };
                (name, status.path)
            })
            .collect();
        let started = ipc
            .start_core(
                binary.clone(),
                Some(rclash_backend::sha256_file(&binary)?),
                runtime_yaml.to_owned(),
                geodb_sources,
                CrashSafeSystemProxy::new(self.paths.clone(), Arc::new(OsSystemProxyDriver))
                    .current_backup_json(),
                None,
            )
            .await?;
        let controller_addr = started.controller_addr.ok_or_else(|| {
            CoreError::Privilege("rclash_service did not return controller address".into())
        })?;
        let endpoint = CoreEndpoint {
            id: "managed-service".into(),
            name: "Rclash Managed Core (TUN)".into(),
            transport: EndpointTransport::Http {
                base_url: format!("http://{controller_addr}"),
                tls_mode: TlsMode::SystemRoots,
            },
            secret: started.controller_secret,
            is_auto_discovered: false,
            is_verge_managed: false,
            allow_runtime_config_patch: Some(true),
        };
        let client = Arc::new(MihomoClient::new(endpoint)?);
        let managed = Arc::new(ManagedCoreBackend::from_service_elevated(
            client,
            ipc,
            binary,
            started.pid,
            started.isolated_runtime_dir,
        ));
        managed
            .wait_for_mixed_port(prefs.managed_mixed_port)
            .await?;
        Ok(managed)
    }

    async fn start_inner(&self, profile_id: String) -> Result<(), CoreError> {
        {
            let state = self
                .state
                .lock()
                .map_err(|_| CoreError::Transport("host lock poisoned".into()))?;
            if state.backend.is_some() {
                return Ok(());
            }
        }
        let prefs = self
            .preferences
            .lock()
            .map_err(|_| CoreError::Transport("preferences lock poisoned".into()))?
            .clone();
        GeoDbManager::new(self.paths.clone()).initialize_from_bundled(None)?;
        let resolved = resolve_core_binary_for_engine(
            &self.paths,
            prefs.core_engine,
            prefs.core_channel,
            prefs.custom_core_path.as_deref(),
        )
        .ok_or_else(|| {
            CoreError::NotFound(format!("{} core binary", prefs.core_engine.display_name()))
        })?;
        let store = rclash_backend::ProfileStore::new(self.paths.clone());
        let index = rclash_backend::profile_sync::open_library(&store)?;
        let outcome = self.prepare_runtime(&index, &profile_id).await?;
        if !outcome.success {
            return Err(CoreError::Validation(
                outcome
                    .error
                    .unwrap_or_else(|| "Invalid runtime configuration".into()),
            ));
        }
        let pipeline = OverridePipeline::new(store);
        let update = pipeline.stage(&outcome)?;
        let config = rclash_backend::ManagedCoreConfig {
            engine: prefs.core_engine,
            paths: self.paths.clone(),
            binary_path: resolved.path,
            runtime_config_path: self.paths.runtime_config_file(),
            controller_endpoint: self.controller.clone(),
        };
        let backend = if prefs.tun_enabled {
            self.start_elevated(&prefs, update.yaml()).await?
        } else {
            let supervisor =
                CoreSupervisor::spawn_and_wait(config, std::time::Duration::from_secs(10)).await?;
            let backend = Arc::new(ManagedCoreBackend::from_supervisor(supervisor));
            if let Err(err) = backend.wait_for_mixed_port(prefs.managed_mixed_port).await {
                let _ = backend.stop_managed().await;
                return Err(err);
            }
            backend
        };
        if prefs.sysproxy_enabled {
            CrashSafeSystemProxy::new(self.paths.clone(), Arc::new(OsSystemProxyDriver))
                .set_system_proxy(
                    "127.0.0.1",
                    prefs.managed_mixed_port,
                    &prefs.sysproxy_bypass,
                )?;
        }
        update.confirm()?;
        let (tx, state_ptr) = {
            let mut state = self
                .state
                .lock()
                .map_err(|_| CoreError::Transport("host lock poisoned".into()))?;
            state.status = LocalStatus::Running(TrafficTakeover {
                system_proxy: prefs.sysproxy_enabled,
                tun: prefs.tun_enabled,
            });
            state.backend = Some(backend.clone());
            (state.event_tx.clone(), self.state.clone())
        };
        if let Some(mut exit) = backend.subscribe_exit().await {
            let exit_tx = tx.clone();
            self.runtime.spawn(async move {
                if exit.changed().await.is_ok() && exit.borrow().is_some() {
                    if let Ok(mut guard) = state_ptr.lock() {
                        guard.backend = None;
                        guard.status = LocalStatus::Stopped;
                    }
                    let _ = exit_tx.send(HostEvent::Exited);
                }
            });
        }
        let _ = tx.send(HostEvent::Changed);
        Ok(())
    }

    async fn stop_inner(&self) -> Result<(), CoreError> {
        let backend = self
            .state
            .lock()
            .map_err(|_| CoreError::Transport("host lock poisoned".into()))?
            .backend
            .clone();
        if let Some(backend) = backend {
            backend.stop_managed().await?;
        }
        CrashSafeSystemProxy::new(self.paths.clone(), Arc::new(OsSystemProxyDriver))
            .clear_system_proxy()?;
        let mut state = self
            .state
            .lock()
            .map_err(|_| CoreError::Transport("host lock poisoned".into()))?;
        state.backend = None;
        state.status = LocalStatus::Stopped;
        let _ = state.event_tx.send(HostEvent::Changed);
        Ok(())
    }
}

impl ManagedHost for DesktopHost {
    fn start(&self, profile: String) -> BoxFuture<'_, Result<(), CoreError>> {
        Box::pin(async move { self.start_inner(profile).await })
    }

    fn apply(&self, profile: String) -> BoxFuture<'_, Result<(), CoreError>> {
        Box::pin(async move {
            let backend = self
                .state
                .lock()
                .map_err(|_| CoreError::Transport("host lock poisoned".into()))?
                .backend
                .clone()
                .ok_or_else(|| CoreError::Transport("managed core is not running".into()))?;
            let id = if profile.is_empty() {
                self.active_profile_id()?
            } else {
                profile
            };
            let store = rclash_backend::ProfileStore::new(self.paths.clone());
            let index = rclash_backend::profile_sync::open_library(&store)?;
            let outcome = self.prepare_runtime(&index, &id).await?;
            let pipeline = OverridePipeline::new(store);
            self.apply_outcome(&backend, &pipeline, &outcome).await?;
            let _ = self
                .state
                .lock()
                .map_err(|_| CoreError::Transport("host lock poisoned".into()))?
                .event_tx
                .send(HostEvent::Changed);
            Ok(())
        })
    }

    fn apply_candidate(
        &self,
        profile: String,
        yaml: String,
    ) -> BoxFuture<'_, Result<(), CoreError>> {
        Box::pin(async move {
            let backend = self
                .state
                .lock()
                .map_err(|_| CoreError::Transport("host lock poisoned".into()))?
                .backend
                .clone()
                .ok_or_else(|| CoreError::Transport("managed core is not running".into()))?;
            let store = rclash_backend::ProfileStore::new(self.paths.clone());
            let index = rclash_backend::profile_sync::open_library(&store)?;
            let id = if profile.is_empty() {
                self.active_profile_id()?
            } else {
                profile
            };
            let selected = index
                .profiles
                .iter()
                .find(|item| item.id == id)
                .ok_or_else(|| CoreError::NotFound(id.clone()))?;
            let prefs = self
                .preferences
                .lock()
                .map_err(|_| CoreError::Transport("preferences lock poisoned".into()))?
                .clone();
            let injection = RuntimeInjection {
                engine: prefs.core_engine,
                mixed_port: prefs.managed_mixed_port,
                allow_lan: prefs.managed_allow_lan,
                ipv6: prefs.managed_ipv6,
                log_level: prefs.managed_log_level,
                routing_mode: Some(prefs.routing_mode),
                tun_enable: Some(prefs.tun_enabled),
                ..Default::default()
            };
            let injection = if prefs.tun_enabled {
                injection
            } else {
                injection.with_controller(Some(&self.controller))
            };
            let script_engine = SubprocessScriptEngine::from_discovered().ok();
            let has_script = index
                .global_overrides
                .iter()
                .chain(&selected.overrides)
                .any(|item| item.enabled && item.kind == OverrideKind::JsScript);
            if has_script && script_engine.is_none() {
                return Err(CoreError::ScriptSandbox(
                    "rclash_script_runner is required for enabled JavaScript overrides".into(),
                ));
            }
            let script_engine =
                script_engine.unwrap_or_else(|| SubprocessScriptEngine::new(PathBuf::new()));
            let validator = self.validator(&prefs);
            let pipeline = OverridePipeline::new(store);
            let outcome = pipeline
                .prepare_candidate(
                    &index,
                    selected,
                    yaml,
                    &injection,
                    &script_engine,
                    validator.as_ref(),
                )
                .await;
            self.apply_outcome(&backend, &pipeline, &outcome).await?;
            let _ = self
                .state
                .lock()
                .map_err(|_| CoreError::Transport("host lock poisoned".into()))?
                .event_tx
                .send(HostEvent::Changed);
            Ok(())
        })
    }

    fn apply_chain_config(
        &self,
        profile: String,
        yaml: String,
    ) -> BoxFuture<'_, Result<(), CoreError>> {
        Box::pin(async move {
            let backend = self
                .state
                .lock()
                .map_err(|_| CoreError::Transport("host lock poisoned".into()))?
                .backend
                .clone()
                .ok_or_else(|| CoreError::Transport("managed core is not running".into()))?;
            let prefs = self
                .preferences
                .lock()
                .map_err(|_| CoreError::Transport("preferences lock poisoned".into()))?
                .clone();
            let injection = RuntimeInjection {
                engine: prefs.core_engine,
                mixed_port: prefs.managed_mixed_port,
                allow_lan: prefs.managed_allow_lan,
                ipv6: prefs.managed_ipv6,
                log_level: prefs.managed_log_level,
                routing_mode: Some(prefs.routing_mode),
                tun_enable: Some(prefs.tun_enabled),
                ..Default::default()
            };
            let injection = if prefs.tun_enabled {
                injection
            } else {
                injection.with_controller(Some(&self.controller))
            };
            let validator = self.validator(&prefs);
            let pipeline =
                OverridePipeline::new(rclash_backend::ProfileStore::new(self.paths.clone()));
            let outcome = pipeline
                .prepare_raw(&yaml, &injection, validator.as_ref())
                .await;
            self.apply_outcome(&backend, &pipeline, &outcome).await?;
            let _ = self
                .state
                .lock()
                .map_err(|_| CoreError::Transport("host lock poisoned".into()))?
                .event_tx
                .send(HostEvent::Changed);
            let _ = profile;
            Ok(())
        })
    }

    fn stop(&self) -> BoxFuture<'_, Result<(), CoreError>> {
        Box::pin(async move { self.stop_inner().await })
    }

    fn status(&self) -> BoxFuture<'_, Result<LocalStatus, CoreError>> {
        Box::pin(async move {
            Ok(self
                .state
                .lock()
                .map_err(|_| CoreError::Transport("host lock poisoned".into()))?
                .status)
        })
    }

    fn events(&self) -> BoxStream<'static, HostEvent> {
        let receiver = self
            .state
            .lock()
            .ok()
            .and_then(|mut state| state.events.take());
        match receiver {
            Some(receiver) => Box::pin(futures::stream::unfold(receiver, |mut rx| async move {
                rx.recv().await.map(|event| (event, rx))
            })),
            None => Box::pin(futures::stream::empty()),
        }
    }
}

pub fn make_managed_backend(
    host: &DesktopHost,
) -> Result<Arc<dyn rclash_core::traits::CoreBackend>, CoreError> {
    Ok(Arc::new(rclash_backend::ExternalCoreBackend::new(
        host.controller_endpoint(),
    )?))
}
