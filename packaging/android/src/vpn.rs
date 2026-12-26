//! One process-wide bridge. Never retain an Activity or a thread-local JNIEnv.
use jni::{
    objects::{GlobalRef, JObject, JString, JValue},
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
pub extern "system" fn Java_com_rclash_remote_VpnBridge_purgeIdleHeap(_: JNIEnv, _: JObject) {
    let Some(host) = crate::HOST.get() else {
        return;
    };
    // Rune has dropped its hidden window caches. A full Scudo purge can be
    // slow, so keep it off both the main thread and the VPN runtime workers.
    host.runtime.spawn_blocking(|| {
        rclash_core::purge_android_heap(sdk().is_ok_and(|level| level >= 34));
    });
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

pub fn resolve_subscription(host: &str, encrypted: bool) -> Vec<std::net::IpAddr> {
    let Some(b) = BRIDGE.get() else {
        return Vec::new();
    };
    let Ok(mut env) = b.vm.attach_current_thread() else {
        return Vec::new();
    };
    let result: jni::errors::Result<String> = env.with_local_frame(4, |env| {
        let name = env.new_string(host)?;
        let value = env
            .call_method(
                &b.instance,
                "resolveSubscription",
                "(Ljava/lang/String;Z)Ljava/lang/String;",
                &[JValue::Object(&name), JValue::Bool(encrypted as u8)],
            )?
            .l()?;
        let value = JString::from(value);
        let addresses = env.get_string(&value)?;
        Ok(addresses.into())
    });
    match result {
        Ok(addresses) => addresses.lines().filter_map(|ip| ip.parse().ok()).collect(),
        Err(_) => {
            let _ = env.exception_clear();
            Vec::new()
        }
    }
}

pub fn scan_qr(id: i64) -> bool {
    invoke("scanQr", "(J)Z", JValue::Long(id))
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

// Installation and VPN grants can overlap. Keep their waiters independent.
use rclash_rune::InstallResult;
static INSTALL: Mutex<Option<(i64, oneshot::Sender<InstallResult>)>> = Mutex::new(None);

#[no_mangle]
pub extern "system" fn Java_com_rclash_remote_VpnBridge_installFinished(
    _: JNIEnv,
    _: JObject,
    id: jlong,
    status: jint,
) {
    let mut slot = INSTALL.lock().unwrap();
    if slot.as_ref().is_some_and(|(current, _)| *current == id) {
        let (_, tx) = slot.take().unwrap();
        let _ = tx.send(match status {
            0 => InstallResult::Installed,
            3 => InstallResult::Cancelled, // PackageInstaller.STATUS_FAILURE_ABORTED
            _ => InstallResult::Failed,
        });
    }
}

fn request_install(id: i64, version: &str, package: &rclash_backend::app_update::Package) -> bool {
    let Some(b) = BRIDGE.get() else { return false };
    let Ok(mut env) = b.vm.attach_current_thread() else {
        return false;
    };
    let (build, size, hash) = package.android_metadata();
    let result: jni::errors::Result<bool> = env.with_local_frame(4, |env| {
        let name = env.new_string(version)?;
        let digest = env.new_string(hash)?;
        env.call_method(
            &b.instance,
            "installUpdate",
            "(JLjava/lang/String;IJLjava/lang/String;)Z",
            &[
                JValue::Long(id),
                JValue::Object(&name),
                JValue::Int(build as i32),
                JValue::Long(size as i64),
                JValue::Object(&digest),
            ],
        )?
        .z()
    });
    if result.is_err() {
        let _ = env.exception_clear();
    }
    result.unwrap_or(false)
}

pub async fn install_update(
    version: String,
    package: rclash_backend::app_update::Package,
) -> InstallResult {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let (tx, rx) = oneshot::channel();
    {
        let mut slot = INSTALL.lock().unwrap();
        if slot.is_some() {
            return InstallResult::Failed;
        }
        *slot = Some((id, tx));
    }
    if request_install(id, &version, &package) {
        if let Ok(Ok(result)) = tokio::time::timeout(Duration::from_secs(600), rx).await {
            return result;
        }
    }
    let mut slot = INSTALL.lock().unwrap();
    if slot.as_ref().is_some_and(|(current, _)| *current == id) {
        slot.take();
        invoke("cancelInstall", "(J)Z", JValue::Long(id));
    }
    InstallResult::Failed
}
