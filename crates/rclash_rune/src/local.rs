use super::{shell::Page, Client};
use futures::StreamExt;
use rclash_core::buffers::redact_secrets;
use rclash_state::managed::{
    HostCommand, HostEvent, LocalRequest, LocalSession, LocalStatus, ManagedHost,
};
use std::sync::Arc;
use tokio::task::JoinSet;

#[derive(Default)]
pub(super) struct Local {
    pub host: Option<Arc<dyn ManagedHost>>,
    pub(super) session: LocalSession,
    tasks: JoinSet<()>,
    watching: bool,
    auto_rollback: Option<std::collections::BTreeMap<String, String>>,
}

impl Local {
    pub fn new(host: Option<Arc<dyn ManagedHost>>) -> Self {
        Self {
            host,
            ..Self::default()
        }
    }
    pub fn can_edit(&self) -> bool {
        self.host.is_none()
            || (!self.session.busy()
                && matches!(
                    self.session.status(),
                    LocalStatus::Stopped | LocalStatus::PermissionRequired
                ))
    }

    pub fn can_activate(&self) -> bool {
        self.can_edit()
            || (self.host.is_some()
                && !self.session.busy()
                && matches!(self.session.status(), LocalStatus::Running(_)))
    }
}

impl Client {
    pub(super) fn can_toggle_auto_best(&self) -> bool {
        self.preferences.core_engine == rclash_core::config::CoreEngine::Concord
            && self.local.can_activate()
            && !self.profiles.is_busy()
            && !self.session.selections.has_pending()
            && (!self.local.session.core_ready()
                || (self.session.capabilities.is_managed
                    && self.profiles.active_for_host().is_some()))
    }

    pub(super) fn toggle_auto_best(&mut self) {
        if !self.can_toggle_auto_best() {
            return;
        }
        let apply = if self.local.session.core_ready() {
            let Some(id) = self.profiles.active_for_host() else {
                return;
            };
            Some(HostCommand::Apply(id, None))
        } else {
            None
        };
        let mut next = self.preferences.clone();
        next.auto_best_node = !next.auto_best_node;
        if !next.auto_best_node {
            next.selected_proxies.retain(|group, name| {
                name.strip_prefix(rclash_core::models::AUTO_NODE_PREFIX) != Some(group.as_str())
            });
        }
        if let Some(snapshot) = self
            .snapshot
            .as_ref()
            .filter(|_| self.session.capabilities.is_managed)
        {
            for group in snapshot
                .groups
                .iter()
                .filter(|g| g.is_selector() && !g.now.is_empty())
            {
                let node = if !next.auto_best_node && group.is_auto_node(&group.now) {
                    let resolved = snapshot.resolve_proxy(&group.now);
                    if !group.all.iter().any(|n| n.as_str() == resolved.leaf())
                        || resolved.leaf() == group.now
                    {
                        continue;
                    }
                    resolved.leaf().to_owned()
                } else {
                    group.now.clone()
                };
                next.selected_proxies.insert(group.name.clone(), node);
            }
        }
        // The managed host reads the saved preferences when it prepares the reload.
        if let Err(err) = self.prefs_writer.save_now(&next) {
            self.settings_error = Some(err.to_string());
            return;
        }
        self.settings_error = None;
        let previous = std::mem::replace(&mut self.preferences, next);
        if let Some(command) = apply {
            self.local.auto_rollback = Some(previous.selected_proxies);
            if !self.try_local_command(command) {
                self.finish_auto_best(true);
            }
        }
    }

    fn finish_auto_best(&mut self, failed: bool) {
        let Some(previous) = self.local.auto_rollback.take() else {
            return;
        };
        if failed {
            self.preferences.auto_best_node = !self.preferences.auto_best_node;
            self.preferences.selected_proxies = previous;
            if let Err(err) = self.prefs_writer.save_now(&self.preferences) {
                self.settings_error = Some(err.to_string());
                self.save_preferences();
            }
        }
    }

    pub(super) fn sync_local(&mut self) {
        let Some(host) = self.local.host.clone() else {
            return;
        };
        if !self.local.watching {
            self.local.watching = true;
            let mut events = host.events();
            let app = self.app.clone();
            self.local.tasks.spawn_on(
                async move {
                    while let Some(event) = events.next().await {
                        app.update(move |s, tx| {
                            if event == HostEvent::CoreReady {
                                s.local.session.event(event);
                                tx.animated();
                                tx.request_urgent_frame();
                                return;
                            }
                            s.session.chain_delays.invalidate();
                            if matches!(event, HostEvent::Exited | HostEvent::PermissionRevoked) {
                                tx.animated();
                                s.reconcile_backend(false, false);
                            }
                            if let Some(query) = s.local.session.event(event) {
                                s.execute_local(query);
                            }
                        });
                    }
                    app.update(|s, _| {
                        s.local.watching = false;
                        s.session.chain_delays.invalidate();
                        s.local.session.event(HostEvent::Unreachable);
                    });
                },
                &self.runtime,
            );
        }
        self.local_command(HostCommand::Query);
    }

    pub(super) fn local_command(&mut self, command: HostCommand) {
        self.try_local_command(command);
    }

    pub(super) fn try_local_command(&mut self, command: HostCommand) -> bool {
        if command != HostCommand::Query && self.profiles.is_busy() {
            return false;
        }
        if let Some(request) = self.local.session.begin(command) {
            self.session.chain_delays.invalidate();
            self.execute_local(request);
            true
        } else {
            false
        }
    }

    fn reconcile_backend(&mut self, select: bool, explicit_stop: bool) -> bool {
        let current = self.local.host.as_ref().and_then(|host| host.backend());
        let old = self
            .endpoints
            .iter()
            .position(|b| b.capabilities().is_managed);
        match (old, current) {
            (Some(i), Some(backend)) if select || !Arc::ptr_eq(&backend, &self.endpoints[i]) => {
                self.endpoints[i] = backend;
                if self.active == i || select {
                    self.connect(i);
                    return true;
                }
            }
            (None, Some(backend)) => {
                self.endpoints.push(backend);
                let restore_local = !cfg!(rclash_desktop)
                    && self.session.backend.is_none()
                    && self
                        .endpoints
                        .last()
                        .and_then(|b| b.endpoint())
                        .is_some_and(|e| {
                            self.preferences.active_endpoint_id.as_ref() == Some(&e.id)
                        });
                if select || self.endpoints.len() == 1 || restore_local {
                    self.connect(self.endpoints.len() - 1);
                    return true;
                }
            }
            (Some(i), None) => {
                self.endpoints.remove(i);
                if self.active == i {
                    if self.session.backend.is_some() {
                        self.disconnect();
                    }
                    self.active = 0;
                    // An explicit stop must not immediately start another
                    // connection animation for a discovered controller.
                    if !explicit_stop && !self.endpoints.is_empty() {
                        self.connect(0);
                    }
                    return true;
                } else if self.active > i {
                    self.active -= 1;
                }
            }
            _ => {}
        }
        false
    }

    pub(super) fn toggle_takeover(&mut self, tunnel: bool) {
        let caps = self.session.capabilities;
        let LocalStatus::Running(t) = self.local.session.status() else {
            return;
        };
        if tunnel && caps.can_control_tun && !self.service_busy {
            self.local_command(HostCommand::Tunnel(!t.tun));
        }
        if !tunnel && caps.can_control_sysproxy {
            self.local_command(HostCommand::SystemProxy(!t.system_proxy));
        }
    }

    fn execute_local(&mut self, request: LocalRequest) {
        let Some(host) = self.local.host.clone() else {
            return;
        };
        let command = request.command().clone();
        if command != HostCommand::Query {
            self.runtime_report = None;
        }
        // Retire the endpoint epoch and all dashboard data on the click.
        // The host owns the core independently until stop() completes.
        let detached = command == HostCommand::Stop && self.session.capabilities.is_managed;
        if detached {
            self.disconnect();
        }
        let epoch = self.session.epoch;
        let app = self.app.clone();
        while self.local.tasks.try_join_next().is_some() {}
        self.local.tasks.spawn_on(
            async move {
                let response = request.execute(host.as_ref()).await;
                app.update_if(move |s, tx| {
                    if command == HostCommand::Query && !s.local.session.is_current(&response) {
                        return false;
                    }
                    let error = response.error().map(redact_secrets);
                    // Returning from the system VPN dialog can queue a focus query.
                    // Preserve a denied grant across that automatic refresh.
                    if cfg!(any(target_os = "android", rclash_ios_device))
                        && matches!(command, HostCommand::Start(_))
                    {
                        s.error = error.clone();
                    }
                    let next = s.local.session.finish(response);
                    #[cfg(windows)]
                    if command == HostCommand::Tunnel(true) {
                        s.refresh_service_status_async();
                    }
                    if matches!(&command, HostCommand::Start(_) | HostCommand::Stop) {
                        tx.animated();
                    }
                    // A failed stop may leave the very same backend alive.
                    // Reattach it only if the user hasn't switched endpoints.
                    let select = (detached || matches!(command, HostCommand::Start(_)))
                        && epoch == s.session.epoch;
                    let reconnected = s.reconcile_backend(select, command == HostCommand::Stop);
                    #[cfg(rclash_desktop)]
                    if let HostCommand::InstallConcord(release) = &command {
                        s.concord.error = error.clone();
                        s.concord.ready = false;
                        if error.is_none() {
                            s.concord.current = Some(release.tag.clone());
                            s.core_download_status = Some(release.tag.clone());
                        }
                        s.refresh_core_source_async();
                    }
                    if matches!(command, HostCommand::Apply(_, None))
                        && s.local.auto_rollback.is_some()
                    {
                        s.settings_error = error.clone();
                        s.finish_auto_best(error.is_some());
                    }
                    if let HostCommand::Apply(_, Some(dns)) = &command {
                        // Persist only a policy acknowledged by the host. On failure
                        // leave the draft editable and the saved preference intact.
                        s.dns_report = error.clone();
                        if error.is_none() {
                            s.preferences.dns = dns.clone();
                        }
                    }
                    if error.is_none() && command != HostCommand::Query {
                        match s.local.session.status() {
                            LocalStatus::Running(t) => {
                                s.preferences.managed_mode_enabled = true;
                                s.preferences.sysproxy_enabled = t.system_proxy;
                                s.preferences.tun_enabled = t.tun;
                                if !reconnected && s.session.capabilities.is_managed {
                                    s.refresh_snapshot();
                                }
                            }
                            LocalStatus::Stopped if command == HostCommand::Stop => {
                                s.preferences.managed_mode_enabled = false
                            }
                            _ => {}
                        }
                        s.save_preferences();
                    }
                    #[cfg(rclash_desktop)]
                    if matches!(command, HostCommand::Start(_)) && error.is_none() && next.is_none()
                    {
                        s.activate_concord(true);
                    }
                    s.sync_desktop_chrome();
                    if !s.finish_profile_apply(error) {
                        if let Some(next) = next {
                            s.execute_local(next);
                        }
                    }
                    true
                });
            },
            &self.runtime,
        );
    }

    fn finish_profile_apply(&mut self, error: Option<String>) -> bool {
        let Some(previous) = self.profile_rollback.take() else {
            return false;
        };
        let Some(error) = error else {
            return false;
        };
        if let Err(restore) = self.profiles.restore_index(previous) {
            let message = format!(
                "{error}; could not restore the previous profile selection: {}",
                redact_secrets(&restore.to_string())
            );
            self.profiles.error = Some(message.clone());
            self.error = Some(message);
            return false;
        }
        self.profiles.error = Some(error.clone());
        self.error = Some(error);
        let Some(id) = self.profiles.active_for_host() else {
            return false;
        };
        self.try_local_command(HostCommand::Apply(id, None))
    }
}

impl Page<'_> {
    pub(super) fn local_status(&self) -> &'static str {
        let t = self.strings;
        let local = &self.client.local;
        if local.host.is_none() {
            return t.local_unavailable;
        }
        match local.session.pending_command() {
            Some(HostCommand::Stop) => return t.home_action_stop,
            Some(HostCommand::Start(_)) => return t.home_action_starting,
            Some(HostCommand::Query) | None => {}
            Some(_) => return t.status_reconnecting,
        }
        match local.session.status() {
            LocalStatus::Running(_) if local.session.status().connected() => t.status_connected,
            LocalStatus::Running(_) => t.local_core_only,
            LocalStatus::PermissionRequired => t.local_permission,
            LocalStatus::Stopped => t.home_stopped,
            LocalStatus::Unknown => t.local_unknown,
        }
    }
}
