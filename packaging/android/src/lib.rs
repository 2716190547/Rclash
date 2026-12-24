#![cfg(target_os = "android")]

fn start() {
    rclash_rune::run_remote();
}

rune::android_main!(start);
