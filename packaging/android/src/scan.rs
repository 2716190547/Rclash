use jni::{
    objects::{JByteArray, JObject},
    sys::{jboolean, jlong},
    JNIEnv,
};

#[no_mangle]
pub extern "system" fn Java_com_rclash_remote_QrScanner_complete(
    env: JNIEnv,
    _: JObject,
    id: jlong,
    value: JByteArray,
    failed: jboolean,
) {
    let result = (!value.is_null()).then(|| {
        env.convert_byte_array(value)
            .ok()
            .and_then(|raw| String::from_utf8(raw).ok())
            .unwrap_or_default()
    });
    rclash_rune::scan_finished(id, result, failed != 0);
}
