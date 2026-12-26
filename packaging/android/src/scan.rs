use jni::{
    objects::{JByteArray, JObject},
    sys::{jboolean, jbyteArray, jint, jlong},
    JNIEnv,
};
use std::cell::RefCell;

thread_local! {
    static DECODER: RefCell<(quircs::Quirc, Vec<i8>)> = RefCell::default();
}

#[no_mangle]
pub extern "system" fn Java_com_rclash_remote_QrScanner_decode(
    env: JNIEnv,
    _: JObject,
    frame: JByteArray,
    width: jint,
    height: jint,
) -> jbyteArray {
    let decode = || {
        let (width, height) = (width as usize, height as usize);
        let pixels = width.checked_mul(height)?;
        if pixels == 0
            || pixels > 1280 * 720
            || pixels > env.get_array_length(&frame).ok()? as usize
        {
            return None;
        }
        let payload = DECODER.with_borrow_mut(|(decoder, buffer)| {
            buffer.resize(pixels, 0);
            env.get_byte_array_region(&frame, 0, buffer).ok()?;
            let luma = unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), pixels) };
            decoder
                .identify(width, height, luma)
                .flatten()
                .find_map(|code| code.decode().ok())
        })?;
        env.byte_array_from_slice(&payload.payload)
            .ok()
            .map(|array| array.into_raw())
    };
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(decode))
        .ok()
        .flatten()
        .unwrap_or(std::ptr::null_mut())
}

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
