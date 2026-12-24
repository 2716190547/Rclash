use super::{
    shell::{color, tk, Page},
    Client,
};
use futures::StreamExt;
use rclash_core::buffers::redact_secrets;
use rclash_state::managed::{
    HostCommand, HostEvent, LocalRequest, LocalSession, LocalStatus, ManagedHost,
};
use rune::{col, row, text, El};
use std::sync::Arc;
use tokio::task::JoinSet;

#[derive(Default)]
pub(super) struct Local {
    pub host: Option<Arc<dyn ManagedHost>>,
    pub(super) session: LocalSession,
    tasks: JoinSet<()>,
    watching: bool,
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
        if tunnel && caps.can_control_tun {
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
                    // Returning from Android's VPN dialog can queue a focus query.
                    // Preserve a denied grant across that automatic refresh.
                    if cfg!(target_os = "android") && matches!(command, HostCommand::Start(_)) {
                        s.error = error.clone();
                    }
                    let next = s.local.session.finish(response);
                    if matches!(&command, HostCommand::Start(_) | HostCommand::Stop) {
                        tx.animated();
                    }
                    // A failed stop may leave the very same backend alive.
                    // Reattach it only if the user hasn't switched endpoints.
                    let select = (detached || matches!(command, HostCommand::Start(_)))
                        && epoch == s.session.epoch;
                    let reconnected = s.reconcile_backend(select, command == HostCommand::Stop);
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

    pub(super) fn local_controls(&self) -> El {
        let t = self.strings;
        let local = &self.client.local;
        let mut body = col()
            .w_full()
            .gap(tk::GAP_INLINE)
            .child(self.line(t.home_local_core, self.local_status()));
        if let Some(err) = local.session.error() {
            body = body.child(
                text(err.to_owned())
                    .w_full()
                    .color(color(self.colors.health_error)),
            );
        }
        if local.host.is_none() || local.session.busy() {
            return body;
        }
        let mut controls = row().gap(tk::GAP_COMPACT);
        let running = matches!(local.session.status(), LocalStatus::Running(_));
        if running {
            controls = controls.child(self.action(
                "local-stop".into(),
                t.home_action_stop,
                false,
                |s| s.local_command(HostCommand::Stop),
            ));
        }
        if local.session.status() == LocalStatus::Unknown {
            controls = controls.child(self.action(
                "local-query".into(),
                t.proxies_refresh,
                false,
                |s| s.sync_local(),
            ));
        } else if let Some(id) = self.client.profiles.active_for_host() {
            controls = controls.child(self.action(
                "local-profile".into(),
                if running {
                    t.local_apply
                } else {
                    t.home_action_start
                },
                true,
                move |s| {
                    if s.profiles.active_for_host().as_ref() == Some(&id) {
                        s.local_command(if running {
                            HostCommand::Apply(id.clone(), None)
                        } else {
                            HostCommand::Start(id.clone())
                        });
                    }
                },
            ));
        } else if !running {
            controls = controls.child(self.link(rclash_core::navigation::NavPage::Profiles));
        }
        body = body.child(controls);
        if let LocalStatus::Running(takeover) = local.session.status() {
            let caps = self.client.session.capabilities;
            let mut toggles = row().gap(tk::GAP_COMPACT);
            if caps.can_control_sysproxy {
                toggles = toggles.child(self.action(
                    "local-sysproxy".into(),
                    t.home_system_proxy,
                    takeover.system_proxy,
                    |s| s.toggle_takeover(false),
                ));
            }
            if caps.can_control_tun {
                toggles = toggles.child(self.action(
                    "local-tun".into(),
                    t.home_tun,
                    takeover.tun,
                    |s| s.toggle_takeover(true),
                ));
            }
            body = body.child(toggles);
        }
        body
    }
}
