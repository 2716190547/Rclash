#![cfg(target_os = "android")]

mod concord;
mod scan;
mod vpn;

use concord::Core;
use futures::{future::BoxFuture, stream::BoxStream};
use rclash_backend::{
    ExternalCoreBackend, OverridePipeline, ProfileStore, RuntimeInjection, YamlSyntaxValidator,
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
        let task = self.runtime.spawn(operation(host));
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
        candidate: Option<String>,
        merged: Option<String>,
        dns: Option<DnsPreferences>,
    ) -> Result<(), CoreError> {
        let mut lock = self.core.lock().await;
        let current = self.current();
        if starting != current.is_none() {
            return Err(CoreError::Validation("VPN 状态已改变".into()));
        }
        let paths = self.store.paths();
        let prefs = Preferences::load_or_default(&paths.preferences_file());
        let index = self.store.try_load_index()?;
        let profile = index
            .profiles
            .iter()
            .find(|p| p.id == id)
            .ok_or_else(|| CoreError::NotFound("配置不存在".into()))?;
        if rclash_backend::override_pipeline::has_script_overrides(&index, profile) {
            return Err(CoreError::Unsupported("请先停用 JS 覆写".into()));
        }
        let mut injection = RuntimeInjection::managed(&prefs, false);
        if let Some(dns) = dns {
            injection.dns = dns;
        }
        injection.allow_lan = false;
        let pipeline = OverridePipeline::new(self.store.clone());
        let mut outcome = if let Some(yaml) = candidate {
            pipeline
                .prepare_candidate(&index, profile, yaml, &injection, &YamlSyntaxValidator)
                .await
        } else if let Some(yaml) = merged {
            pipeline
                .prepare_raw(&yaml, &injection, &YamlSyntaxValidator)
                .await
        } else {
            pipeline
                .prepare(&index, profile, &injection, &YamlSyntaxValidator)
                .await
        };
        outcome.base_yaml = String::new();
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
        staged.confirm()
    }
}

impl ManagedHost for AndroidHost {
    fn backend(&self) -> Option<Arc<dyn CoreBackend>> {
        self.current().map(|(_, b)| b as Arc<dyn CoreBackend>)
    }
    fn start(&self, id: String) -> BoxFuture<'_, Result<(), CoreError>> {
        self.submit(|host| host.apply_profile(id, true, None, None, None))
    }
    fn apply(
        &self,
        id: String,
        dns: Option<DnsPreferences>,
    ) -> BoxFuture<'_, Result<(), CoreError>> {
        self.submit(|host| host.apply_profile(id, false, None, None, dns))
    }
    fn apply_candidate(&self, id: String, yaml: String) -> BoxFuture<'_, Result<(), CoreError>> {
        self.submit(|host| host.apply_profile(id, false, Some(yaml), None, None))
    }
    fn apply_chain_config(&self, id: String, yaml: String) -> BoxFuture<'_, Result<(), CoreError>> {
        self.submit(|host| host.apply_profile(id, false, None, Some(yaml), None))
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
