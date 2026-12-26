use rclash_core::config::AppPaths;
use std::sync::{Arc, OnceLock};

pub fn run_mobile(
    make_host: impl FnOnce(
        &AppPaths,
        &tokio::runtime::Handle,
    ) -> Option<Arc<dyn rclash_state::managed::ManagedHost>>,
) {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    let runtime = RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("mobile runtime")
    });
    #[cfg(target_os = "android")]
    let root = rune::android::files_dir().expect("Android application files");
    #[cfg(target_os = "ios")]
    let root = std::path::PathBuf::from(std::env::var_os("HOME").expect("iOS sandbox"))
        .join("Library/Application Support/Rclash");
    let paths = AppPaths {
        config_dir: root.join("config"),
        data_dir: root.join("data"),
    };
    let secrets = Arc::new(crate::secrets::FileSecrets::load(&paths).expect("app secrets"));
    let host = make_host(&paths, runtime.handle());
    crate::run(vec![], runtime.handle().clone(), paths, secrets, host, None);
}

use crate::Client;
use rclash_backend::{
    app_update::{self, MobileUpdate, Release},
    profile_sync::schedule,
};

#[cfg(target_os = "android")]
use rclash_backend::app_update::Package;

#[cfg(target_os = "android")]
pub enum InstallResult {
    Installed,
    Cancelled,
    Failed,
}

#[cfg(target_os = "android")]
type Installer = fn(String, Package) -> futures::future::BoxFuture<'static, InstallResult>;
#[cfg(target_os = "android")]
pub static INSTALL_APK: OnceLock<Installer> = OnceLock::new();

#[derive(Default)]
pub(super) enum Candidate {
    #[default]
    None,
    Available(Release, u64),
    #[cfg(target_os = "android")]
    Ready(String, Package),
}

#[derive(Default)]
pub(super) struct Updates {
    pub candidate: Candidate,
    pub busy: bool,
    // The existing 30 s housekeeping tick ends the launch grace period.
    pub started: bool,
    pub message: Option<&'static str>,
}

impl Updates {
    pub fn candidate(&self) -> Option<(&str, u64)> {
        match &self.candidate {
            Candidate::None => None,
            Candidate::Available(release, size) => Some((&release.version, *size)),
            #[cfg(target_os = "android")]
            Candidate::Ready(version, package) => Some((version, package.android_metadata().1)),
        }
    }
}

fn due(last: Option<u64>, now: u64) -> bool {
    last.is_none_or(|then| now < then || now - then >= 6 * 3600)
}

#[test]
fn mobile_check_throttle_survives_restart_and_clock_changes() {
    assert!(due(None, 100));
    assert!(!due(Some(100), 100 + 21599));
    assert!(due(Some(100), 100 + 21600));
    assert!(due(Some(100), 99));
}

impl Client {
    pub(super) fn mobile_beta(&self) -> bool {
        self.preferences
            .mobile_beta_updates
            .unwrap_or_else(|| app_update::is_prerelease(env!("CARGO_PKG_VERSION")))
    }

    fn update_strings(&self) -> &'static rclash_core::i18n::I18nStrings {
        rclash_core::i18n::I18nStrings::for_locale(self.preferences.effective_locale())
    }

    pub(super) fn resume_updates(&mut self) {
        if self.visible && self.foreground {
            self.refresh_due_subscription();
            self.auto_check_mobile();
        }
    }

    pub(super) fn auto_check_mobile(&mut self) -> bool {
        if !self.updates.started
            || !self.visible
            || !self.foreground
            || !self.preferences.auto_update
            || !due(self.preferences.mobile_last_check, schedule::now())
        {
            return false;
        }
        self.check_mobile()
    }

    pub(super) fn check_mobile(&mut self) -> bool {
        if self.updates.busy || !app_update::configured() {
            return false;
        }
        #[cfg(target_os = "android")]
        if matches!(self.updates.candidate, Candidate::Ready(..)) {
            return false;
        }
        let proxy = self
            .session
            .local_proxy_addr(&self.config, self.preferences.managed_mixed_port);
        let beta = self.mobile_beta();
        self.updates.busy = true;
        self.updates.message = None;
        self.preferences.mobile_last_check = Some(schedule::now());
        self.save_preferences();
        let app = self.app.clone();
        while self.app_tasks.try_join_next().is_some() {}
        self.app_tasks.spawn_on(
            async move {
                let result = app_update::check_mobile(proxy.as_deref(), beta).await;
                app.update(move |s, _| {
                    let t = s.update_strings();
                    s.updates.busy = false;
                    s.updates.message = match result {
                        Ok(MobileUpdate::Available(release, size)) => {
                            s.updates.candidate = Candidate::Available(release, size);
                            None
                        }
                        Ok(other) => {
                            s.updates.candidate = Candidate::None;
                            Some(if matches!(other, MobileUpdate::Current) {
                                t.update_current
                            } else {
                                t.update_no_package
                            })
                        }
                        Err(_) => Some(t.home_probe_failed),
                    };
                });
            },
            &self.runtime,
        );
        true
    }

    pub(super) fn change_mobile_channel(&mut self) {
        if self.updates.busy {
            return;
        }
        self.preferences.mobile_beta_updates = Some(!self.mobile_beta());
        self.preferences.mobile_last_check = None;
        self.save_preferences();
        self.updates.candidate = Candidate::None;
        self.updates.message = None;
        #[cfg(target_os = "android")]
        self.restore_apk();
    }
}

#[cfg(target_os = "android")]
impl Client {
    pub(super) fn trim_android_memory(&self, release_pools: bool) {
        let host = self.local.host.clone().filter(|_| release_pools);
        self.runtime.spawn(async move {
            if let Some(host) = host {
                if host.try_release_memory().await {
                    return;
                }
            }
            tokio::task::spawn_blocking(rclash_core::trim_process_working_set);
        });
    }

    pub(super) fn restore_apk(&mut self) {
        let paths = self.profiles.paths();
        let beta = self.mobile_beta();
        let app = self.app.clone();
        self.updates.busy = true;
        self.app_tasks.spawn_on(
            async move {
                let cached =
                    tokio::task::spawn_blocking(move || app_update::restore(&paths, beta)).await;
                app.update(move |s, _| {
                    s.updates.busy = false;
                    match cached {
                        Ok(Ok(Some((version, package)))) => {
                            s.updates.candidate = Candidate::Ready(version, package)
                        }
                        Ok(Ok(None)) => (),
                        _ => s.updates.message = Some(s.update_strings().update_failed),
                    }
                });
            },
            &self.runtime,
        );
    }

    pub(super) fn download_apk(&mut self) {
        if self.updates.busy || !matches!(self.updates.candidate, Candidate::Available(..)) {
            return;
        }
        let Candidate::Available(release, size) = std::mem::take(&mut self.updates.candidate)
        else {
            return;
        };
        let paths = self.profiles.paths();
        let proxy = self
            .session
            .local_proxy_addr(&self.config, self.preferences.managed_mixed_port);
        let app = self.app.clone();
        self.updates.busy = true;
        self.updates.message = Some(self.update_strings().settings_core_downloading);
        self.app_tasks.spawn_on(
            async move {
                let result = release.download(&paths, proxy.as_deref()).await;
                app.update(move |s, _| {
                    s.updates.busy = false;
                    s.updates.message = None;
                    s.updates.candidate = match result {
                        Ok(package) => Candidate::Ready(release.version, package),
                        Err(_) => {
                            s.updates.message = Some(s.update_strings().update_failed);
                            Candidate::Available(release, size)
                        }
                    };
                });
            },
            &self.runtime,
        );
    }

    pub(super) fn discard_apk(&mut self) {
        if self.updates.busy {
            return;
        }
        app_update::discard(&self.profiles.paths());
        self.updates.candidate = Candidate::None;
        self.updates.message = None;
    }

    pub(super) fn install_apk(&mut self) {
        if self.updates.busy {
            return;
        }
        let Candidate::Ready(version, package) = &self.updates.candidate else {
            return;
        };
        let t = self.update_strings();
        if self.profiles.is_busy() || self.local.session.busy() {
            self.updates.message = Some(t.update_busy);
            return;
        }
        let Some(install) = INSTALL_APK.get() else {
            self.updates.message = Some(t.update_failed);
            return;
        };
        let (version, package) = (version.clone(), package.clone());
        self.preferences.android_vpn_reminder =
            matches!(self.local.session.status(), crate::LocalStatus::Running(_))
                .then(|| version.clone());
        if let Err(error) = self.prefs_writer.save_now(&self.preferences) {
            self.preferences.android_vpn_reminder = None;
            self.settings_error = Some(error.to_string());
            self.updates.message = Some(t.update_failed);
            return;
        }
        let app = self.app.clone();
        self.updates.busy = true;
        self.updates.message = Some(t.update_installing);
        // System activities can recreate the Rune client. Keep the callback
        // waiter and its timeout alive on the process runtime through that gap.
        self.runtime.spawn(async move {
            let outcome = install(version, package).await;
            app.update(move |s, _| {
                s.updates.busy = false;
                let t = s.update_strings();
                if !matches!(outcome, InstallResult::Installed) {
                    s.preferences.android_vpn_reminder = None;
                    s.save_preferences();
                }
                s.updates.message = match outcome {
                    InstallResult::Installed => {
                        s.discard_apk();
                        None
                    }
                    InstallResult::Cancelled => Some(t.update_cancelled),
                    InstallResult::Failed => Some(t.update_failed),
                };
            });
        });
    }
}
