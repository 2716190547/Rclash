//! The extension owns the VPN. Only its authenticated loopback controller is
//! exposed to the Rune client. The app's profile library stays in its sandbox.
use futures::future::BoxFuture;
use futures::stream::{self, BoxStream};
use rclash_backend::{
    ExternalCoreBackend, OverridePipeline, ProfileStore, RuntimeInjection, YamlSyntaxValidator,
};
use rclash_core::{
    config::{
        ensure_secure_dir, write_atomic_secure, AppPaths, CoreEngine, DnsPreferences, Preferences,
    },
    models::{CoreEndpoint, EndpointTransport, TlsMode, TrafficTakeover},
    traits::CoreBackend,
    CoreError,
};
use rclash_state::managed::{HostEvent, LocalStatus, ManagedHost};
use serde_json::{json, Value};
use std::{
    ffi::{c_char, c_void, CStr},
    fs,
    net::TcpListener,
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};
use tokio::sync::{broadcast, oneshot, Mutex as AsyncMutex};

extern "C" {
    fn rclash_vpn_directory() -> *const c_char;
    fn rclash_vpn_observe(changed: extern "C" fn(bool));
    fn rclash_vpn_request(
        action: i32,
        context: *mut c_void,
        reply: extern "C" fn(*mut c_void, i32, *const c_char),
    );
    fn arc4random_buf(buf: *mut c_void, n: usize);
}

const STATUS: i32 = 0;
const START: i32 = 1;
const STOP: i32 = 2;
const RELOAD: i32 = 3;
type Reply = oneshot::Sender<Result<bool, CoreError>>;
static CHANGES: OnceLock<broadcast::Sender<bool>> = OnceLock::new();

extern "C" fn changed(connected: bool) {
    if let Some(tx) = CHANGES.get() {
        let _ = tx.send(connected);
    }
}

extern "C" fn reply(context: *mut c_void, state: i32, message: *const c_char) {
    // VPNManager completes each request exactly once on the main queue.
    let sender = unsafe { Box::from_raw(context.cast::<Reply>()) };
    let result = if state >= 0 {
        Ok(state == 1)
    } else {
        let text = if message.is_null() {
            "iOS VPN 操作失败".into()
        } else {
            unsafe { CStr::from_ptr(message) }
                .to_string_lossy()
                .into_owned()
        };
        Err(CoreError::Privilege(text))
    };
    let _ = sender.send(result);
}

async fn request(action: i32) -> Result<bool, CoreError> {
    let (tx, rx) = oneshot::channel::<Result<bool, CoreError>>();
    unsafe {
        rclash_vpn_request(action, Box::into_raw(Box::new(tx)).cast(), reply);
    }
    rx.await
        .map_err(|_| CoreError::Transport("iOS VPN 请求中断".into()))?
}

fn directory() -> Result<PathBuf, CoreError> {
    let raw = unsafe { rclash_vpn_directory() };
    if raw.is_null() {
        return Err(CoreError::Privilege(
            "缺少 VPN 共享容器，请检查应用和扩展的 App Groups 签名权限".into(),
        ));
    }
    let dir =
        PathBuf::from(unsafe { CStr::from_ptr(raw) }.to_string_lossy().as_ref()).join("Rclash");
    ensure_secure_dir(&dir)?;
    Ok(dir)
}

fn invalid() -> CoreError {
    CoreError::Validation("iOS VPN 控制器信息无效，请重新连接".into())
}

fn controller(meta: &Value) -> Result<Arc<ExternalCoreBackend>, CoreError> {
    let port = meta["port"]
        .as_u64()
        .filter(|p| (1..=65535).contains(p))
        .ok_or_else(invalid)?;
    let secret = meta["secret"]
        .as_str()
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(invalid)?;
    Ok(Arc::new(ExternalCoreBackend::ios_tunnel(CoreEndpoint {
        id: "ios-vpn".into(),
        name: "Concord · iOS".into(),
        transport: EndpointTransport::Http {
            base_url: format!("http://127.0.0.1:{port}"),
            tls_mode: TlsMode::SystemRoots,
        },
        secret: Some(secret.to_owned()),
        is_auto_discovered: false,
        is_verge_managed: false,
        allow_runtime_config_patch: Some(true),
    })?))
}

struct Host {
    store: ProfileStore,
    operations: Arc<AsyncMutex<()>>,
    running: Arc<Mutex<Option<Arc<ExternalCoreBackend>>>>,
}

pub fn host(paths: &AppPaths) -> Arc<dyn ManagedHost> {
    CHANGES.get_or_init(|| {
        unsafe {
            rclash_vpn_observe(changed);
        }
        broadcast::channel(8).0
    });
    Arc::new(Host {
        store: ProfileStore::new(paths.clone()),
        operations: Default::default(),
        running: Default::default(),
    })
}

impl Host {
    async fn install(
        &self,
        id: String,
        starting: bool,
        candidate: Option<String>,
        merged: Option<String>,
        dns: Option<DnsPreferences>,
    ) -> Result<(), CoreError> {
        let _guard = self.operations.lock().await;
        let dir = directory()?;
        let manifest = dir.join("session.json");
        let previous = match fs::read(&manifest) {
            Ok(bytes) => Some(bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        let mut session: Value = previous
            .as_deref()
            .and_then(|bytes| serde_json::from_slice(bytes).ok())
            .unwrap_or(Value::Null);
        let file = if session["file"] == "a.yaml" {
            "b.yaml"
        } else {
            "a.yaml"
        };
        if starting {
            let mut key = [0u8; 32];
            unsafe {
                arc4random_buf(key.as_mut_ptr().cast(), key.len());
            }
            let secret: String = key.iter().map(|byte| format!("{byte:02x}")).collect();
            let port = TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
            session = json!({"port":port,"secret":secret});
        }
        let backend = controller(&session)?;
        let prefs = Preferences::load_or_default(&self.store.paths().preferences_file());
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
        injection.engine = CoreEngine::Concord;
        injection.allow_lan = false;
        if let Some(dns) = dns {
            injection.dns = dns;
        }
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
        if request(STATUS).await? == starting {
            return Err(CoreError::Validation("VPN 状态已改变".into()));
        }
        let staged = pipeline.stage(&outcome)?;
        // A single atomic manifest selects one complete YAML file, including
        // when Settings starts the extension while the app is suspended.
        session["file"] = file.into();
        session["selection"] = json!(prefs.selected_proxies);
        write_atomic_secure(&dir.join(file), staged.yaml().as_bytes())?;
        write_atomic_secure(&manifest, session.to_string().as_bytes())?;
        let result = async {
            if !request(if starting { START } else { RELOAD }).await? {
                return Err(CoreError::Transport("iOS VPN 未连接".into()));
            }
            tokio::time::timeout(Duration::from_secs(5), async {
                while backend.get_version().await.is_err() {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            })
            .await
            .map_err(|_| CoreError::Transport("VPN 控制器未就绪".into()))?;
            Ok::<_, CoreError>(())
        }
        .await;
        if let Err(error) = result {
            match previous {
                Some(bytes) => write_atomic_secure(&manifest, &bytes)?,
                None => fs::remove_file(&manifest)?,
            }
            if starting {
                let _ = request(STOP).await;
            } else if let Err(restore) = request(RELOAD).await {
                return Err(CoreError::Transport(format!(
                    "{error}，恢复配置失败：{restore}"
                )));
            }
            staged.rollback()?;
            return Err(error);
        }
        if starting {
            *self.running.lock().unwrap() = Some(backend);
        }
        if let Err(error) = staged.confirm() {
            eprintln!("Cannot save last good VPN configuration: {error}");
        }
        Ok(())
    }
}

impl ManagedHost for Host {
    fn backend(&self) -> Option<Arc<dyn CoreBackend>> {
        self.running
            .lock()
            .unwrap()
            .clone()
            .map(|b| b as Arc<dyn CoreBackend>)
    }
    fn start(&self, id: String) -> BoxFuture<'_, Result<(), CoreError>> {
        Box::pin(self.install(id, true, None, None, None))
    }
    fn apply(
        &self,
        id: String,
        dns: Option<DnsPreferences>,
    ) -> BoxFuture<'_, Result<(), CoreError>> {
        Box::pin(self.install(id, false, None, None, dns))
    }
    fn apply_candidate(&self, id: String, yaml: String) -> BoxFuture<'_, Result<(), CoreError>> {
        Box::pin(self.install(id, false, Some(yaml), None, None))
    }
    fn apply_chain_config(&self, id: String, yaml: String) -> BoxFuture<'_, Result<(), CoreError>> {
        Box::pin(self.install(id, false, None, Some(yaml), None))
    }
    fn stop(&self) -> BoxFuture<'_, Result<(), CoreError>> {
        Box::pin(async move {
            let _guard = self.operations.lock().await;
            if request(STOP).await? {
                return Err(CoreError::Transport("iOS VPN 仍在运行".into()));
            }
            self.running.lock().unwrap().take();
            Ok(())
        })
    }
    fn status(&self) -> BoxFuture<'_, Result<LocalStatus, CoreError>> {
        Box::pin(async move {
            let _guard = self.operations.lock().await;
            if !request(STATUS).await? {
                self.running.lock().unwrap().take();
                return Ok(LocalStatus::Stopped);
            }
            let mut current = self.running.lock().unwrap();
            if current.is_none() {
                // Even if the shared files are missing, keep Stop available.
                if let Ok(meta) = directory().and_then(|d| Ok(fs::read(d.join("session.json"))?)) {
                    *current = serde_json::from_slice(&meta)
                        .ok()
                        .and_then(|v| controller(&v).ok());
                }
            }
            Ok(LocalStatus::Running(TrafficTakeover {
                tun: true,
                system_proxy: false,
            }))
        })
    }
    fn events(&self) -> BoxStream<'static, HostEvent> {
        let rx = CHANGES.get().unwrap().subscribe();
        let state = (rx, self.operations.clone(), self.running.clone());
        Box::pin(stream::unfold(
            state,
            |(mut rx, operations, running)| async move {
                loop {
                    let connected = match rx.recv().await {
                        Ok(value) => value,
                        Err(broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(_) => return None,
                    };
                    // Our commands read back the status themselves. Only system
                    // transitions outside a command require a separate refresh.
                    if operations.try_lock().is_ok()
                        && connected != running.lock().unwrap().is_some()
                    {
                        return Some((HostEvent::Changed, (rx, operations, running)));
                    }
                }
            },
        ))
    }
}
