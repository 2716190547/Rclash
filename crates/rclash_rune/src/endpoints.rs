use super::{
    shell::{color, tk, Page},
    Client,
};
use crate::ui::{badge, card, label, mono_label};
use rclash_backend::{
    profile_sync::{
        remove_secret_reference, resolve_secret_reference, store_secret_reference,
        SubscriptionSecrets,
    },
    ExternalCoreBackend,
};
use rclash_core::{
    buffers::redact_secrets,
    models::{CoreEndpoint, EndpointHealth, EndpointTransport, TlsMode},
    traits::CoreBackend,
    CoreError,
};
use rune::{col, el, row, El};
use std::sync::Arc;

pub fn restore_saved_endpoints(
    endpoints: &mut Vec<Arc<dyn CoreBackend>>,
    saved: &[CoreEndpoint],
    secrets: &dyn SubscriptionSecrets,
) -> Option<String> {
    let mut errors = Vec::new();
    for saved_endpoint in saved {
        if endpoints.iter().any(|backend| {
            backend
                .endpoint()
                .is_some_and(|endpoint| endpoint.id == saved_endpoint.id)
        }) {
            continue;
        }
        let runtime = match saved_endpoint.secret.as_deref() {
            Some(secret) => match resolve_secret_reference(secrets, secret) {
                Ok(secret) => CoreEndpoint {
                    secret: Some(secret),
                    ..saved_endpoint.clone()
                },
                Err(err) => {
                    errors.push(format!(
                        "{}: {}",
                        redact_secrets(&saved_endpoint.short_label()),
                        redact_secrets(&err.to_string())
                    ));
                    continue;
                }
            },
            None => saved_endpoint.clone(),
        };
        match ExternalCoreBackend::new(runtime) {
            Ok(backend) => endpoints.push(Arc::new(backend)),
            Err(err) => errors.push(format!(
                "{}: {}",
                redact_secrets(&saved_endpoint.short_label()),
                redact_secrets(&err.to_string())
            )),
        }
    }
    (!errors.is_empty()).then(|| errors.join("\n"))
}

fn endpoint_id(url: &str) -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in url.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("custom-{hash:016x}")
}

impl Client {
    pub(super) fn add_custom_endpoint(&mut self) {
        if let Err(err) = self.try_add_custom_endpoint() {
            self.error = Some(redact_secrets(&err.to_string()));
        }
    }

    fn try_add_custom_endpoint(&mut self) -> Result<(), CoreError> {
        let url = self.endpoint_url.text.trim().to_owned();
        if url.is_empty() {
            return Err(CoreError::Validation("Endpoint URL is required".into()));
        }
        let name = self.endpoint_name.text.trim();
        let secret = self.endpoint_secret.text.trim().to_owned();
        let id = endpoint_id(&url);
        let runtime = CoreEndpoint {
            id: id.clone(),
            name: if name.is_empty() {
                url.clone()
            } else {
                name.to_owned()
            },
            transport: EndpointTransport::Http {
                base_url: url,
                tls_mode: TlsMode::SystemRoots,
            },
            secret: (!secret.is_empty()).then(|| secret.clone()),
            is_auto_discovered: false,
            is_verge_managed: false,
            allow_runtime_config_patch: Some(true),
        };
        let backend: Arc<dyn CoreBackend> = Arc::new(ExternalCoreBackend::new(runtime.clone())?);
        let new_reference = (!secret.is_empty())
            .then(|| store_secret_reference(self.secrets.as_ref(), &secret))
            .transpose()?;
        let mut persisted = runtime.clone();
        persisted.secret = new_reference.clone();

        let old_reference = self
            .preferences
            .endpoints
            .iter()
            .find(|endpoint| endpoint.id == id)
            .and_then(|endpoint| endpoint.secret.clone());
        let mut next = self.preferences.clone();
        if let Some(existing) = next.endpoints.iter_mut().find(|endpoint| endpoint.id == id) {
            *existing = persisted;
        } else {
            next.endpoints.push(persisted);
        }
        next.active_endpoint_id = Some(id.clone());
        if let Err(save) = self.prefs_writer.save_now(&next) {
            if let Some(reference) = &new_reference {
                if let Err(cleanup) = remove_secret_reference(self.secrets.as_ref(), reference) {
                    return Err(CoreError::Validation(format!(
                        "{save}; could not remove endpoint secret: {cleanup}"
                    )));
                }
            }
            return Err(save);
        }
        self.preferences = next;
        let index = match self
            .endpoints
            .iter()
            .position(|backend| backend.endpoint().is_some_and(|endpoint| endpoint.id == id))
        {
            Some(index) => {
                self.endpoints[index] = backend;
                index
            }
            None => {
                self.endpoints.push(backend);
                self.endpoints.len() - 1
            }
        };
        self.connect(index);
        self.endpoint_name = Default::default();
        self.endpoint_url = Default::default();
        self.endpoint_secret = rune::TextEdit::default().secure();

        if let Some(reference) = old_reference.filter(|old| {
            new_reference.as_deref() != Some(old.as_str())
                && !self
                    .preferences
                    .endpoints
                    .iter()
                    .any(|endpoint| endpoint.secret.as_deref() == Some(old.as_str()))
        }) {
            if let Err(err) = remove_secret_reference(self.secrets.as_ref(), &reference) {
                self.error = Some(redact_secrets(&err.to_string()));
            }
        }
        Ok(())
    }

    pub(super) fn remove_custom_endpoint(&mut self, id: &str) {
        let active_id = self
            .endpoints
            .get(self.active)
            .and_then(|backend| backend.endpoint())
            .map(|endpoint| endpoint.id.as_str());
        if active_id == Some(id) || self.preferences.active_endpoint_id.as_deref() == Some(id) {
            self.error = Some("Switch to another endpoint before removing this one.".into());
            return;
        }
        let Some(saved_index) = self
            .preferences
            .endpoints
            .iter()
            .position(|endpoint| endpoint.id == id)
        else {
            return;
        };
        let mut next = self.preferences.clone();
        let removed = next.endpoints.remove(saved_index);
        if let Err(err) = self.prefs_writer.save_now(&next) {
            self.error = Some(redact_secrets(&err.to_string()));
            return;
        }
        self.preferences = next;
        if let Some(runtime_index) = self
            .endpoints
            .iter()
            .position(|backend| backend.endpoint().is_some_and(|endpoint| endpoint.id == id))
        {
            self.endpoints.remove(runtime_index);
            if runtime_index < self.active {
                self.active -= 1;
            }
        }
        if let Some(reference) = removed.secret.as_deref().filter(|reference| {
            !self
                .preferences
                .endpoints
                .iter()
                .any(|endpoint| endpoint.secret.as_deref() == Some(*reference))
        }) {
            if let Err(err) = remove_secret_reference(self.secrets.as_ref(), reference) {
                self.error = Some(redact_secrets(&err.to_string()));
            }
        }
    }
}

impl Page<'_> {
    pub(super) fn endpoints(&self, width: f32) -> El {
        let t = self.strings;
        let s = self.client;
        let p = self.palette;
        let ep_count = s.endpoints.len();
        let mut list = card(p).px(tk::CARD_PX).py(tk::ROW_PY).gap(6.0);
        for (index, backend) in s.endpoints.iter().enumerate() {
            let Some(endpoint) = backend.endpoint() else {
                continue;
            };
            let current = s.active == index && s.session.backend.is_some();
            let saved = s
                .preferences
                .endpoints
                .iter()
                .any(|saved| saved.id == endpoint.id);
            let address = match &endpoint.transport {
                EndpointTransport::Http { base_url, .. } => base_url.clone(),
                EndpointTransport::UnixSocket { path } => path.display().to_string(),
                EndpointTransport::NamedPipe { path } => path.clone(),
            };
            let (status, status_ink) = if current {
                match &s.session.health {
                    EndpointHealth::Connected => (t.status_connected, self.colors.health_connected),
                    EndpointHealth::Reconnecting => {
                        (t.status_reconnecting, self.colors.health_reconnecting)
                    }
                    EndpointHealth::RequiresSecret => {
                        (t.status_requires_secret, self.colors.health_reconnecting)
                    }
                    EndpointHealth::Error(_) => (t.status_error, self.colors.health_error),
                    EndpointHealth::Disconnected => {
                        (t.status_disconnected, self.colors.health_error)
                    }
                }
            } else {
                (t.status_disconnected, p.text_muted)
            };
            let mut actions = row().items_center().gap(6.0);
            if saved && s.active != index {
                let id = endpoint.id.clone();
                actions = actions.child(self.action(
                    format!("remove-endpoint-{}", endpoint.id),
                    t.profiles_remove,
                    false,
                    move |s| s.remove_custom_endpoint(&id),
                ));
            }
            actions = actions.child(self.action(
                format!("connect-endpoint-{}", endpoint.id),
                t.profiles_connect,
                current,
                move |s| s.connect(index),
            ));
            let mut item = row()
                .w_full()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(8.0)
                .py(8.0);
            if index + 1 < ep_count {
                item = item.border_sides([0.0, 0.0, 1.0, 0.0], p.hairline());
            }
            let info = col()
                .flex_basis(0.0)
                .grow(1.0)
                .min_w(180.0)
                .gap(2.0)
                .child(
                    row()
                        .flex_wrap()
                        .items_center()
                        .gap(8.0)
                        .child(label(
                            endpoint.short_label(),
                            p.sizes.text_label,
                            500.0,
                            color(p.text_primary),
                        ))
                        .child(badge(
                            p,
                            endpoint.transport.transport_badge(),
                            p.control_bg(),
                            color(p.text_muted),
                        ))
                        .child(badge(
                            p,
                            status,
                            if current {
                                color(p.selection_bg())
                            } else {
                                p.control_bg()
                            },
                            color(status_ink),
                        )),
                )
                .child(
                    mono_label(address, p.sizes.text_small, 400.0, color(p.text_muted))
                        .truncate_fade(),
                );
            list = list.child(item.child(info).child(actions));
        }

        let add_card = card(p).px(tk::CARD_PX).py(tk::ROW_PY).child(
            row()
                .w_full()
                .flex_wrap()
                .items_center()
                .gap(8.0)
                .child(
                    self.input(&s.endpoint_name, "endpoint-name", t.profiles_endpoint_name)
                        .min_w(140.0)
                        .max_w(200.0)
                        .on_edit(|s: &mut Client| &mut s.endpoint_name),
                )
                .child(
                    self.input(&s.endpoint_url, "endpoint-url", t.profiles_endpoint_url)
                        .min_w(200.0)
                        .on_edit(|s: &mut Client| &mut s.endpoint_url),
                )
                .child(
                    self.input(
                        &s.endpoint_secret,
                        "endpoint-secret",
                        t.profiles_endpoint_secret,
                    )
                    .min_w(140.0)
                    .max_w(200.0)
                    .on_edit(|s: &mut Client| &mut s.endpoint_secret),
                )
                .child(self.action(
                    "add-custom-endpoint".into(),
                    t.profiles_connect,
                    true,
                    |s| s.add_custom_endpoint(),
                ))
                .child(
                    self.action("clear-custom-endpoint".into(), t.cancel, false, |s| {
                        s.endpoint_name = Default::default();
                        s.endpoint_url = Default::default();
                        s.endpoint_secret = rune::TextEdit::default().secure();
                        s.error = None;
                    }),
                ),
        );

        let stat = |title: &'static str, value: String| {
            col()
                .min_w(0.0)
                .gap(2.0)
                .child(label(title, p.sizes.text_small, 400.0, color(p.text_muted)))
                .child(
                    mono_label(value, p.sizes.text_label, 500.0, color(p.text_primary))
                        .truncate_fade(),
                )
        };
        let runtime_card = card(p).px(tk::CARD_PX).py(tk::ROW_PY).child(
            el().w_full()
                .equal_columns(if width >= 640.0 { 4 } else { 2 })
                .gap(10.0)
                .child(stat(t.profiles_mixed_port, s.config.mixed_port.to_string()))
                .child(stat(t.profiles_allow_lan, s.config.allow_lan.to_string()))
                .child(stat(t.profiles_ipv6, s.config.ipv6.to_string()))
                .child(stat(
                    t.profiles_log_level,
                    s.config.log_level.as_mihomo_str().to_owned(),
                )),
        );

        let section = |title: &'static str, content: El| {
            col()
                .w_full()
                .gap(tk::TITLE_GAP)
                .child(label(title, p.sizes.text_body, 500.0, color(p.text_muted)))
                .child(content)
        };

        col()
            .w_full()
            .gap(tk::SECTION_GAP)
            .child(section(t.profiles_endpoints_title, list))
            .child(section(t.profiles_add_endpoint, add_card))
            .child(section(t.profiles_runtime_config, runtime_card))
    }
}
