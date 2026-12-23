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
                        app.update(move |s, _| {
                            s.session.chain_delays.invalidate();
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

    fn execute_local(&mut self, request: LocalRequest) {
        let Some(host) = self.local.host.clone() else {
            return;
        };
        let app = self.app.clone();
        while self.local.tasks.try_join_next().is_some() {}
        self.local.tasks.spawn_on(
            async move {
                let response = request.execute(host.as_ref()).await;
                app.update(move |s, _| {
                    let error = response.error().map(redact_secrets);
                    let next = s.local.session.finish(response);
                    if s.finish_profile_apply(error) {
                        return;
                    }
                    if let Some(next) = next {
                        s.execute_local(next);
                    }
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
        self.try_local_command(HostCommand::Apply(id))
    }
}

impl Page<'_> {
    pub(super) fn local_status(&self) -> &'static str {
        let t = self.strings;
        let local = &self.client.local;
        if local.host.is_none() {
            return t.local_unavailable;
        }
        if local.session.busy() {
            return t.status_reconnecting;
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
                            HostCommand::Apply(id.clone())
                        } else {
                            HostCommand::Start(id.clone())
                        });
                    }
                },
            ));
        } else if !running {
            controls = controls.child(self.link(rclash_core::navigation::NavPage::Profiles));
        }
        body.child(controls)
    }
}
