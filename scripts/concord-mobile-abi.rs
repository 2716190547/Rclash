// Compiled inside concord-android or concord-ios, never linked into the UI.
const _: () = {
    use std::ffi::c_void;
    type Release = unsafe extern "C" fn(*mut c_void);
    type Deliver = unsafe extern "C" fn(*mut c_void, *const u8, usize) -> bool;
    let _: unsafe extern "C" fn(Deliver, *mut c_void, Option<Release>) -> u64 =
        concord_ffi::concord_open_callback;
    let _: unsafe extern "C" fn(u64, *const u8, usize) -> i32 = concord_ffi::concord_send;
    let _: extern "C" fn(u64) = concord_ffi::concord_close;
    let _: extern "C" fn(i32) -> u64 = concord_ffi::concord_adopt_fd;
    #[cfg(target_os = "ios")]
    {
        let _: unsafe extern "C" fn(*const ConcordIosOptions) -> i32 = concord_start;
        let _: extern "C" fn(i32) = concord_memory_pressure;
    }
    #[cfg(target_os = "android")]
    {
        use std::ffi::c_char;
        use std::mem::{offset_of, size_of};
        let _: unsafe extern "C" fn(Option<Release>, *mut c_void) -> i32 = concord_start;
        let _: unsafe extern "C" fn(*const ConcordPlatformHost) -> i32 = concord_set_platform_host;
        let word = size_of::<usize>();
        assert!(size_of::<ConcordPlatformHost>() == 5 * word);
        assert!(offset_of!(ConcordPlatformHost, context) == 0);
        assert!(offset_of!(ConcordPlatformHost, protect) == word);
        assert!(offset_of!(ConcordPlatformHost, resolve_uid) == 2 * word);
        assert!(offset_of!(ConcordPlatformHost, resolve_package) == 3 * word);
        assert!(offset_of!(ConcordPlatformHost, release) == 4 * word);
        let _ = |h: &ConcordPlatformHost| {
            let _: *mut c_void = h.context;
            let _: unsafe extern "C" fn(*mut c_void, i32) -> bool = h.protect;
            let _: unsafe extern "C" fn(*mut c_void, i32, *const c_char, *const c_char) -> i32 =
                h.resolve_uid;
            let _: unsafe extern "C" fn(*mut c_void, i32, *mut u8, usize) -> usize =
                h.resolve_package;
            let _: Option<Release> = h.release;
        };
    }
};
