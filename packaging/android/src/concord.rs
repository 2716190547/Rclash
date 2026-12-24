//! The pinned Concord Android C ABI. The library and its worker callbacks live
//! for the process lifetime. A single serialized RPC session controls the VPN.
use libloading::Library;
use rclash_core::CoreError;
use serde_json::{json, Value};
use std::{
    ffi::{c_char, c_void},
    os::fd::{IntoRawFd, OwnedFd},
    ptr,
    sync::OnceLock,
    time::Duration,
};
use tokio::sync::mpsc;

type Deliver = unsafe extern "C" fn(*mut c_void, *const u8, usize) -> bool;
type Release = unsafe extern "C" fn(*mut c_void);
type Open = unsafe extern "C" fn(Deliver, *mut c_void, Option<Release>) -> u64;
type SendMessage = unsafe extern "C" fn(u64, *const u8, usize) -> i32;
type Adopt = unsafe extern "C" fn(i32) -> u64;

#[repr(C)]
struct Platform {
    context: *mut c_void,
    protect: extern "C" fn(*mut c_void, i32) -> bool,
    uid: extern "C" fn(*mut c_void, i32, *const c_char, *const c_char) -> i32,
    package: extern "C" fn(*mut c_void, i32, *mut u8, usize) -> usize,
    release: Option<Release>,
}

extern "C" fn protect(_: *mut c_void, fd: i32) -> bool {
    crate::vpn::protect(fd)
}
extern "C" fn unknown_uid(_: *mut c_void, _: i32, _: *const c_char, _: *const c_char) -> i32 {
    -1
}
extern "C" fn unknown_package(_: *mut c_void, _: i32, _: *mut u8, _: usize) -> usize {
    0
}

type Replies = mpsc::UnboundedSender<Value>;
unsafe extern "C" fn deliver(context: *mut c_void, data: *const u8, len: usize) -> bool {
    if data.is_null() || len == 0 {
        return false;
    }
    // The bytes are borrowed only until this callback returns.
    let bytes = unsafe { std::slice::from_raw_parts(data, len) };
    let Ok(reply) = serde_json::from_slice::<Value>(bytes) else {
        return false;
    };
    let sender = unsafe { &*context.cast::<Replies>() };
    reply.get("id").is_none() || sender.send(reply).is_ok()
}
unsafe extern "C" fn release(context: *mut c_void) {
    // Concord calls release exactly once, including a failed open.
    drop(unsafe { Box::from_raw(context.cast::<Replies>()) });
}

pub struct Core {
    session: u64,
    serial: u64,
    replies: mpsc::UnboundedReceiver<Value>,
    send: SendMessage,
    adopt: Adopt,
    close: unsafe extern "C" fn(u64),
}

impl Drop for Core {
    fn drop(&mut self) {
        unsafe { (self.close)(self.session) }
    }
}

fn failed(method: &str) -> CoreError {
    CoreError::Transport(format!("Concord 操作失败（{method}）"))
}
impl Core {
    fn open() -> Result<Self, CoreError> {
        static LIB: OnceLock<Library> = OnceLock::new();
        // Never unload a library whose runtime may still have worker threads.
        if LIB.get().is_none() {
            let lib =
                unsafe { Library::new("libconcord.so") }.map_err(|_| failed("libconcord.so"))?;
            let _ = LIB.set(lib);
        }
        let lib = LIB.get().unwrap();
        // Signatures match bins/android/src/abi.rs and crates/ffi/src/abi.rs.
        unsafe {
            macro_rules! symbol {
                ($name:literal,$ty:ty) => {
                    *lib.get::<$ty>($name.as_bytes())
                        .map_err(|_| failed($name))?
                };
            }
            let start = symbol!(
                "concord_start",
                unsafe extern "C" fn(Option<Release>, *mut c_void) -> i32
            );
            let register = symbol!(
                "concord_set_platform_host",
                unsafe extern "C" fn(*const Platform) -> i32
            );
            let open = symbol!("concord_open_callback", Open);
            let send = symbol!("concord_send", SendMessage);
            let adopt = symbol!("concord_adopt_fd", Adopt);
            let close = symbol!("concord_close", unsafe extern "C" fn(u64));
            let host = Platform {
                context: ptr::null_mut(),
                protect,
                uid: unknown_uid,
                package: unknown_package,
                release: None,
            };
            if start(None, ptr::null_mut()) != 0 || register(&host) != 0 {
                return Err(failed("start"));
            }
            let (tx, replies) = mpsc::unbounded_channel::<Value>();
            let session = open(deliver, Box::into_raw(Box::new(tx)).cast(), Some(release));
            if session == 0 {
                return Err(failed("open"));
            }
            Ok(Self {
                session,
                serial: 0,
                replies,
                send,
                adopt,
                close,
            })
        }
    }

    pub async fn init(home: &std::path::Path, sdk: i32) -> Result<Self, CoreError> {
        let mut core = Self::open()?;
        core.call(
            "core.hello",
            json!({
                "protocol": {"min": 1, "max": 1},
                "client": {"name": "Rclash", "version": env!("CARGO_PKG_VERSION")}
            }),
        )
        .await?;
        core.call("core.init", json!({"home":home,"sdkInt":sdk}))
            .await?;
        Ok(core)
    }

    pub async fn call(&mut self, method: &str, params: Value) -> Result<(), CoreError> {
        self.serial += 1;
        let id = self.serial;
        let msg = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}).to_string();
        if unsafe { (self.send)(self.session, msg.as_ptr(), msg.len()) } == 0 {
            return Err(failed(method));
        }
        let reply = tokio::time::timeout(Duration::from_secs(15), async {
            while let Some(v) = self.replies.recv().await {
                if v["id"].as_u64() == Some(id) {
                    return Some(v);
                }
            }
            None
        })
        .await
        .ok()
        .flatten()
        .ok_or_else(|| failed(method))?;
        if reply.get("result").is_none() || reply.get("error").is_some() {
            return Err(failed(method));
        }
        Ok(())
    }

    pub async fn tunnel(&mut self, fd: OwnedFd) -> Result<(), CoreError> {
        // Ownership transfers even if adoption fails.
        let handle = unsafe { (self.adopt)(fd.into_raw_fd()) };
        if handle == 0 {
            return Err(failed("TUN"));
        }
        // InheritedTun.dns feeds Concord's interception matcher. Its wildcard
        // catches apps using a different IPv4 resolver than VpnService's server.
        self.call(
            "tun.start",
            json!({"source":{"kind":"inherited","handle":handle},
            "mtu":1500,"address":["172.19.0.1/30"],"dns":["0.0.0.0"]}),
        )
        .await
    }

    pub async fn stop(&mut self) -> Result<(), CoreError> {
        let result = self.call("tun.stop", json!({})).await;
        let controller = self
            .call("config.patch", json!({"externalController":"","secret":""}))
            .await;
        result.and(controller)
    }
}
