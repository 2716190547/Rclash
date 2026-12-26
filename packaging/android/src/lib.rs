#![cfg(target_os = "android")]

mod concord;
mod scan;
mod vpn;

use concord::Core;
use futures::{future::BoxFuture, stream::BoxStream};
use rclash_backend::{
    override_pipeline::MobileProfile, ExternalCoreBackend, OverridePipeline, ProfileStore,
};
use rclash_core::{
    config::{write_atomic_secure, DnsPreferences, Preferences},
    models::{CoreEndpoint, EndpointTransport, TlsMode, TrafficTakeover},
    traits::CoreBackend,
    CoreError,
};
use rclash_state::managed::{HostEvent, LocalStatus, ManagedHost};
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::json;
use std::{
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};
use tokio::sync::{broadcast, Mutex as AsyncMutex};

static HOST: OnceLock<Arc<AndroidHost>> = OnceLock::new();

struct AndroidHost {
    store: ProfileStore,
    runtime: tokio::runtime::Handle,
    core: AsyncMutex<Option<Core>>,
    running: Mutex<Option<(i64, Arc<ExternalCoreBackend>)>>,
    events: broadcast::Sender<HostEvent>,
}

fn start() {
    let _ =
        rclash_backend::subscription::ANDROID_SUBSCRIPTION_RESOLVER.set(vpn::resolve_subscription);
    let _ = rclash_rune::SCAN_QR.set(vpn::scan_qr);
    let _ = rclash_rune::INSTALL_APK
        .set(|version, package| Box::pin(vpn::install_update(version, package)));
    rclash_rune::run_mobile(|paths, runtime| {
        Some(
            HOST.get_or_init(|| {
                Arc::new(AndroidHost {
                    store: ProfileStore::new(paths.clone()),
                    runtime: runtime.clone(),
                    core: AsyncMutex::new(None),
                    running: Mutex::new(None),
                    events: broadcast::channel(8).0,
                })
            })
            .clone(),
        )
    });
}
rune::android_main!(start);

fn controller() -> Result<CoreEndpoint, CoreError> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let mut secret = [0; 32];
    SystemRandom::new()
        .fill(&mut secret)
        .map_err(|_| CoreError::Transport("无法初始化控制器".into()))?;
    Ok(CoreEndpoint {
        id: "android-vpn".into(),
        name: "Concord · Android".into(),
        transport: EndpointTransport::Http {
            base_url: format!("http://{}", listener.local_addr()?),
            tls_mode: TlsMode::SystemRoots,
        },
        secret: Some(hex::encode(secret)),
        is_auto_discovered: false,
        is_verge_managed: false,
        allow_runtime_config_patch: Some(true),
    })
}

impl AndroidHost {
    fn current(&self) -> Option<(i64, Arc<ExternalCoreBackend>)> {
        self.running.lock().unwrap().clone()
    }

    // Activity recreation drops the UI JoinSet. Complete an admitted VPN
    // operation on the process runtime so it cannot strand a descriptor.
    fn submit<F>(
        &self,
        operation: impl FnOnce(&'static AndroidHost) -> F,
    ) -> BoxFuture<'static, Result<(), CoreError>>
    where
        F: std::future::Future<Output = Result<(), CoreError>> + Send + 'static,
    {
        let host = HOST.get().expect("Android host initialized before client");
        let operation = operation(host);
        let task = self.runtime.spawn(async move {
            let result = operation.await;
            // The parsed YAML, staged bytes and rollback buffer have been
            // dropped. Return free pages even when the dashboard stays open.
            tokio::task::spawn_blocking(rclash_core::trim_process_working_set);
            result
        });
        Box::pin(async move {
            task.await
                .map_err(|_| CoreError::Transport("VPN 任务中断".into()))?
        })
    }

    async fn revoked(&self, id: i64) {
        let mut lock = self.core.lock().await;
        if self.current().is_some_and(|(active, _)| active == id) {
            self.running.lock().unwrap().take();
            if let Some(core) = lock.as_mut() {
                let _ = core.stop().await;
            }
            let _ = self.events.send(HostEvent::PermissionRevoked);
        }
    }

    async fn apply_profile(
        &self,
        id: String,
        starting: bool,
        source: MobileProfile,
        dns: Option<DnsPreferences>,
    ) -> Result<(), CoreError> {
        let mut lock = self.core.lock().await;
        let current = self.current();
        if starting != current.is_none() {
            return Err(CoreError::Validation("VPN 状态已改变".into()));
        }
        let paths = self.store.paths();
        let prefs = Preferences::load_or_default(&paths.preferences_file());
        let pipeline = OverridePipeline::new(self.store.clone());
        let outcome = pipeline.prepare_mobile(&id, source, &prefs, dns)?;
        let staged = pipeline.stage(&outcome)?;
        let core = match lock.as_mut() {
            Some(core) => core,
            None => lock.insert(Core::init(&paths.runtime_dir(), vpn::sdk()?).await?),
        };
        let backend = match &current {
            Some((_, backend)) => backend.clone(),
            None => Arc::new(ExternalCoreBackend::embedded_android(controller()?)?),
        };
        let endpoint = backend.client().endpoint();
        let EndpointTransport::Http { base_url, .. } = &endpoint.transport else {
            unreachable!()
        };
        let config = paths.runtime_dir().join("config.yaml");
        let params = json!({
            "source": {
                "whole": {
                    "path": config,
                    "selection": prefs.selected_proxies,
                    "host": {
                        "externalController": base_url.trim_start_matches("http://"),
                        "secret": endpoint.secret,
                        "externalControllerCors": {"allowOrigins": [], "allowPrivateNetwork": false}
                    }
                }
            }
        });
        write_atomic_secure(&config, staged.yaml().as_bytes())?;
        let mut grant = None;
        let result = async {
            core.call("config.apply", params.clone()).await?;
            if starting {
                let (generation, fd) = vpn::establish().await?;
                grant = Some(generation);
                core.tunnel(fd).await?;
                if !vpn::alive(generation) {
                    return Err(CoreError::Privilege("系统已撤销 VPN 授权".into()));
                }
                tokio::time::timeout(Duration::from_secs(5), async {
                    while backend.get_version().await.is_err() {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                })
                .await
                .map_err(|_| CoreError::Transport("本机控制器未就绪".into()))?;
            }
            Ok::<_, CoreError>(())
        }
        .await;
        if let Err(error) = result {
            if starting {
                let _ = core.stop().await;
                if let Some(generation) = grant {
                    vpn::finish(generation)
                }
            }
            if let Some(previous) = staged.previous() {
                write_atomic_secure(&config, previous)?;
                if !starting {
                    core.call("config.apply", params).await?;
                }
            } else {
                let _ = std::fs::remove_file(config);
            }
            staged.rollback()?;
            return Err(error);
        }
        if let Some(id) = grant {
            *self.running.lock().unwrap() = Some((id, backend));
        }
        // The core already accepted the update. A backup failure must not leave
        // the library pointing at the old subscription while the VPN uses the new one.
        if let Err(error) = staged.confirm() {
            eprintln!("Cannot save last good VPN configuration: {error}");
        }
        Ok(())
    }
}

impl ManagedHost for AndroidHost {
    fn backend(&self) -> Option<Arc<dyn CoreBackend>> {
        self.current().map(|(_, b)| b as Arc<dyn CoreBackend>)
    }
    fn start(&self, id: String) -> BoxFuture<'_, Result<(), CoreError>> {
        self.submit(|host| host.apply_profile(id, true, MobileProfile::Saved, None))
    }
    fn apply(
        &self,
        id: String,
        dns: Option<DnsPreferences>,
    ) -> BoxFuture<'_, Result<(), CoreError>> {
        self.submit(|host| host.apply_profile(id, false, MobileProfile::Saved, dns))
    }
    fn apply_candidate(
        &self,
        id: String,
        yaml: Arc<String>,
    ) -> BoxFuture<'_, Result<(), CoreError>> {
        self.submit(|host| host.apply_profile(id, false, MobileProfile::Candidate(yaml), None))
    }
    fn apply_chain_config(&self, id: String, yaml: String) -> BoxFuture<'_, Result<(), CoreError>> {
        self.submit(|host| host.apply_profile(id, false, MobileProfile::Merged(yaml), None))
    }
    fn stop(&self) -> BoxFuture<'_, Result<(), CoreError>> {
        self.submit(|host| async move {
            let mut core = host.core.lock().await;
            if let Some((id, _)) = host.current() {
                let result = if let Some(c) = core.as_mut() {
                    c.stop().await
                } else {
                    Ok(())
                };
                host.running.lock().unwrap().take();
                vpn::finish(id);
                return result;
            }
            Ok(())
        })
    }
    fn try_release_memory(&self) -> BoxFuture<'_, bool> {
        Box::pin(async move {
            let Ok(mut slot) = self.core.try_lock() else {
                return false;
            };
            let Some(core) = slot.as_mut() else {
                return false;
            };
            matches!(
                tokio::time::timeout(
                    Duration::from_millis(200),
                    core.call("core.releaseMemory", json!({})),
                )
                .await,
                Ok(Ok(()))
            )
        })
    }
    fn status(&self) -> BoxFuture<'_, Result<LocalStatus, CoreError>> {
        Box::pin(async move {
            let _guard = self.core.lock().await;
            Ok(match self.current() {
                Some((id, _)) if vpn::alive(id) => LocalStatus::Running(TrafficTakeover {
                    tun: true,
                    system_proxy: false,
                }),
                _ => LocalStatus::Stopped,
            })
        })
    }
    fn events(&self) -> BoxStream<'static, HostEvent> {
        Box::pin(futures::stream::unfold(
            self.events.subscribe(),
            |mut rx| async move {
                match rx.recv().await {
                    Ok(event) => Some((event, rx)),
                    Err(broadcast::error::RecvError::Lagged(_)) => Some((HostEvent::Changed, rx)),
                    Err(_) => None,
                }
            },
        ))
    }
}
