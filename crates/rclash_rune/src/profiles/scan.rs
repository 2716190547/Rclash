use super::{Client, ProfilesTab, SupportedLocale, TextEdit};
use rclash_core::navigation::NavPage;
use std::sync::{
    atomic::{AtomicI64, Ordering},
    Mutex,
};

static NEXT: AtomicI64 = AtomicI64::new(1);
static PENDING: Mutex<Option<(i64, rune::AppHandle<Client>)>> = Mutex::new(None);

#[cfg(target_os = "android")]
pub static SCAN_QR: std::sync::OnceLock<fn(i64) -> bool> = std::sync::OnceLock::new();

impl Client {
    pub(super) fn scan_subscription(&mut self) {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let mut pending = PENDING.lock().unwrap();
        if pending.is_some() || self.profiles.busy || !self.can_manage_profiles() {
            return;
        }
        self.profiles.scanning = true;
        *pending = Some((id, self.app.clone()));
        drop(pending);
        #[cfg(target_os = "android")]
        if !SCAN_QR.get().is_some_and(|start| start(id)) {
            scan_finished(id, None, true);
        }
        #[cfg(target_os = "ios")]
        unsafe {
            rclash_scan_qr(id, ios_result);
        }
    }
}

pub fn scan_finished(id: i64, result: Option<String>, failed: bool) {
    let Some((_, app)) = PENDING
        .lock()
        .unwrap()
        .take_if(|(current, _)| *current == id)
    else {
        return;
    };
    app.update(move |client, _| {
        client.profiles.scanning = false;
        if (!failed && result.is_none())
            || client.page != NavPage::Profiles
            || client.profiles_tab != ProfilesTab::Managed
            || client.profiles.locked
            || client.profiles.busy
        {
            return;
        }
        let zh = client.preferences.effective_locale() == SupportedLocale::ZhCn;
        let library = &mut client.profiles;
        if let Some((url, origin)) = result
            .as_deref()
            .filter(|_| !failed)
            .and_then(rclash_backend::subscription::scanned_subscription)
        {
            library.url = TextEdit::new(url).secure();
            library.scanned_origin = Some((library.url.content_revision(), origin));
            client.add_subscription();
        } else {
            library.error = Some(
                match (failed, zh) {
                    (true, true) => "相机不可用，请检查相机权限或粘贴订阅链接。",
                    (true, false) => {
                        "Camera unavailable. Check camera access or paste the subscription URL."
                    }
                    (false, true) => "二维码中没有有效的 HTTP 或 HTTPS 订阅链接。",
                    (false, false) => "No valid HTTP or HTTPS subscription URL in the QR code.",
                }
                .into(),
            );
        }
    });
}

#[cfg(target_os = "ios")]
extern "C" {
    fn rclash_scan_qr(id: i64, callback: extern "C" fn(i64, *const u8, usize, bool));
}

#[cfg(target_os = "ios")]
extern "C" fn ios_result(id: i64, bytes: *const u8, length: usize, failed: bool) {
    let result = (!bytes.is_null()).then(|| {
        let data = unsafe { std::slice::from_raw_parts(bytes, length) };
        std::str::from_utf8(data).unwrap_or_default().to_owned()
    });
    scan_finished(id, result, failed);
}
