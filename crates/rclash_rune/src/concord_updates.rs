//! Keep release discovery and downloading independent of the app update channel.
//! Only the serialized local host command may replace a live process.
use crate::Client;
use rclash_backend::{concord, resolve_core_binary_for_engine};
use rclash_core::{
    buffers::redact_secrets,
    config::{ConcordRelease, CoreChannel, CoreEngine},
};
use rclash_state::managed::{HostCommand, LocalStatus};
use std::time::Duration;

#[derive(Default)]
pub(crate) struct Updates {
    pub current: Option<String>,
    pub latest: Option<ConcordRelease>,
    pub notes: String,
    pub ready: bool,
    auto_install: bool,
    pub checking: bool,
    pub error: Option<String>,
}

impl Updates {
    pub fn available(&self) -> bool {
        self.latest.as_ref().is_some_and(|release| {
            self.current
                .as_ref()
                .is_none_or(|tag| concord::newer(&release.tag, tag))
        })
    }
}

impl Client {
    pub(crate) fn concord_enabled(&self) -> bool {
        self.local.host.is_some()
            && self.preferences.core_engine == CoreEngine::Concord
            && self.preferences.core_channel == CoreChannel::Stable
            && std::env::var_os(CoreEngine::Concord.env_override_var()).is_none()
    }

    pub(crate) fn start_concord_updates(&mut self) {
        if self.local.host.is_none() {
            return;
        }
        let app = self.app.clone();
        self.app_tasks.spawn_on(
            async move {
                tokio::time::sleep(Duration::from_secs(60)).await;
                loop {
                    app.update_if(|s, _| s.check_concord(true));
                    tokio::time::sleep(Duration::from_secs(6 * 3600)).await;
                }
            },
            &self.runtime,
        );
    }

    pub(crate) fn check_concord(&mut self, automatic: bool) -> bool {
        if !self.concord_enabled()
            || self.concord.checking
            || self.core_download_busy
            || matches!(
                self.local.session.pending_command(),
                Some(HostCommand::InstallConcord(_))
            )
        {
            return false;
        }
        self.concord.checking = true;
        self.concord.error = None;
        let paths = self.profiles.paths();
        let app = self.app.clone();
        let proxy = self
            .session
            .local_proxy_addr(&self.config, self.preferences.managed_mixed_port);
        let local = self.local.host.as_ref().and_then(|h| h.backend());
        while self.app_tasks.try_join_next().is_some() {}
        self.app_tasks.spawn_on(
            async move {
                let current = resolve_core_binary_for_engine(
                    &paths,
                    CoreEngine::Concord,
                    CoreChannel::Stable,
                    None,
                )
                .and_then(|b| concord::installed_tag(&paths, &b.path));
                // Only an official bundle or a previously activated release has
                // an exact build tag. Leave unmarked builds to a manual install.
                let tagged = current.is_some();
                let current = match (current, local) {
                    (None, Some(core)) => core.get_version().await.ok().map(|v| v.version),
                    (tag, _) => tag,
                };
                let result = concord::latest(proxy.as_deref()).await;
                app.update_if(move |s, _| {
                    s.concord.checking = false;
                    if !s.concord_enabled() {
                        return true;
                    }
                    s.concord.current = current;
                    match result {
                        Ok((latest, notes)) => {
                            s.concord.notes = notes
                                .lines()
                                .map(str::trim)
                                .find(|line| !line.is_empty() && !line.starts_with('#'))
                                .unwrap_or_default()
                                .trim_start_matches("- ")
                                .chars()
                                .take(160)
                                .collect();
                            if s.concord.latest.as_ref() != Some(&latest) {
                                s.concord.ready = false;
                            }
                            s.concord.latest = Some(latest);
                            if automatic && tagged && s.concord.available() {
                                s.download_concord(true);
                            }
                        }
                        Err(e) => s.concord.error = Some(redact_secrets(&e.to_string())),
                    }
                    true
                });
            },
            &self.runtime,
        );
        true
    }

    pub(crate) fn download_concord(&mut self, automatic: bool) {
        if !self.concord_enabled()
            || self.core_download_busy
            || self.concord.checking
            || !self.concord.available()
        {
            return;
        }
        if self.concord.ready {
            self.activate_concord(automatic);
            return;
        }
        let Some(release) = self.concord.latest.clone() else {
            return;
        };
        let app = self.app.clone();
        let paths = self.profiles.paths();
        let proxy = self
            .session
            .local_proxy_addr(&self.config, self.preferences.managed_mixed_port);
        self.core_download_busy = true;
        self.concord.error = None;
        self.app_tasks.spawn_on(
            async move {
                let result = concord::download(&paths, &release, proxy.as_deref()).await;
                app.update_if(move |s, _| {
                    s.core_download_busy = false;
                    if !s.concord_enabled() || s.concord.latest.as_ref() != Some(&release) {
                        return true;
                    }
                    match result {
                        Ok(()) => {
                            s.concord.ready = true;
                            s.concord.auto_install = automatic;
                            if automatic {
                                s.activate_concord(true);
                            }
                        }
                        Err(e) => s.concord.error = Some(redact_secrets(&e.to_string())),
                    }
                    true
                });
            },
            &self.runtime,
        );
    }

    pub(crate) fn activate_concord(&mut self, automatic: bool) {
        let LocalStatus::Running(takeover) = self.local.session.status() else {
            return;
        };
        if !self.concord_enabled()
            || !self.concord.ready
            || !self.concord.available()
            || self.service_busy
            || self.app_update_busy
            || self.core_download_busy
            || self.concord.checking
            || self.local.session.busy()
            || self.profiles.is_busy()
            || (automatic
                && (!self.concord.auto_install
                    || takeover.tun
                    || !self.session.capabilities.is_managed
                    || self
                        .local
                        .host
                        .as_ref()
                        .is_some_and(|host| host.service_elevated())))
        {
            return;
        }
        if let Some(release) = self.concord.latest.clone() {
            self.concord.error = None;
            self.try_local_command(HostCommand::InstallConcord(release));
        }
    }
}
