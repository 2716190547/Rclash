//! One process-wide bridge. Never retain an Activity or a thread-local JNIEnv.
use jni::{
    objects::{GlobalRef, JObject, JValue},
    sys::{jint, jlong},
    JNIEnv, JavaVM,
};
use rclash_core::CoreError;
use std::{
    os::fd::{FromRawFd, OwnedFd},
    sync::{
        atomic::{AtomicI64, Ordering},
        Mutex, OnceLock,
    },
    time::Duration,
};
use tokio::sync::oneshot;

struct Bridge {
    vm: JavaVM,
    instance: GlobalRef,
    sdk: i32,
}
static BRIDGE: OnceLock<Bridge> = OnceLock::new();
static PENDING: Mutex<Option<(i64, oneshot::Sender<Option<OwnedFd>>)>> = Mutex::new(None);
static NEXT: AtomicI64 = AtomicI64::new(1);

#[no_mangle]
pub extern "system" fn Java_com_rclash_remote_VpnBridge_register(
    env: JNIEnv,
    object: JObject,
    sdk: jint,
) {
    if let (Ok(vm), Ok(instance)) = (env.get_java_vm(), env.new_global_ref(object)) {
        let _ = BRIDGE.set(Bridge { vm, instance, sdk });
    }
}

#[no_mangle]
pub extern "system" fn Java_com_rclash_remote_VpnBridge_ready(
    _: JNIEnv,
    _: JObject,
    id: jlong,
    fd: jint,
) -> u8 {
    // Kotlin detached the descriptor. Even a stale grant must be closed.
    let descriptor = (fd >= 0).then(|| unsafe { OwnedFd::from_raw_fd(fd) });
    let mut slot = PENDING.lock().unwrap();
    if slot.as_ref().is_some_and(|(current, _)| *current == id) {
        let (_, tx) = slot.take().unwrap();
        return tx.send(descriptor).is_ok() as u8;
    }
    0
}

#[no_mangle]
pub extern "system" fn Java_com_rclash_remote_VpnBridge_revoked(_: JNIEnv, _: JObject, id: jlong) {
    if let Some(host) = crate::HOST.get() {
        host.runtime.spawn(host.revoked(id));
    }
}

fn denied() -> CoreError {
    CoreError::Privilege("VPN 未获授权或系统未能建立隧道，请重试".into())
}
pub fn sdk() -> Result<i32, CoreError> {
    BRIDGE.get().map(|b| b.sdk).ok_or_else(denied)
}
fn invoke(name: &str, signature: &str, argument: JValue) -> bool {
    let Some(b) = BRIDGE.get() else { return false };
    let Ok(mut env) = b.vm.attach_current_thread() else {
        return false;
    };
    match env
        .call_method(&b.instance, name, signature, &[argument])
        .and_then(|v| v.z())
    {
        Ok(value) => value,
        Err(_) => {
            let _ = env.exception_clear();
            false
        }
    }
}
pub fn protect(fd: i32) -> bool {
    invoke("protectSocket", "(I)Z", JValue::Int(fd))
}
pub fn finish(id: i64) {
    invoke("finish", "(J)Z", JValue::Long(id));
}
pub fn alive(id: i64) -> bool {
    invoke("active", "(J)Z", JValue::Long(id))
}
pub async fn establish() -> Result<(i64, OwnedFd), CoreError> {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let (tx, rx) = oneshot::channel();
    *PENDING.lock().unwrap() = Some((id, tx));
    if invoke("request", "(J)Z", JValue::Long(id)) {
        if let Ok(Ok(Some(fd))) = tokio::time::timeout(Duration::from_secs(90), rx).await {
            return Ok((id, fd));
        }
    }
    PENDING.lock().unwrap().take();
    finish(id);
    Err(denied())
}
