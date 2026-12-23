use super::{
    shell::{color, tk, Page},
    Client,
};
use crate::ui::{badge, card, section_header};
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
use rune::{col, row, text, El, TextStyle};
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
        if let Err(save) = next.save_atomic(&self.preferences_path) {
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
        if let Err(err) = next.save_atomic(&self.preferences_path) {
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
    pub(super) fn endpoints(&self) -> El {
        let t = self.strings;
        let s = self.client;
        let p = self.palette;
        let mut list = col().w_full().gap(8.0);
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
            let mut actions = row().gap(tk::GAP_INLINE);
            if !current {
                actions = actions.child(self.action(
                    format!("connect-endpoint-{}", endpoint.id),
                    t.profiles_connect,
                    false,
                    move |s| s.connect(index),
                ));
            } else {
                let (status, ink) = match &s.session.health {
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
                };
                actions = actions.child(badge(status, p.control_bg(), color(ink)));
            }
            if saved && s.active != index {
                let id = endpoint.id.clone();
                actions = actions.child(self.action(
                    format!("remove-endpoint-{}", endpoint.id),
                    t.profiles_remove,
                    false,
                    move |s| s.remove_custom_endpoint(&id),
                ));
            }
            list = list.child(
                row()
                    .w_full()
                    .items_center()
                    .gap(10.0)
                    .padding(10.0)
                    .radius(8.0)
                    .fill(color(if current {
                        p.selection_bg()
                    } else {
                        p.surface_alt()
                    }))
                    .child(
                        col()
                            .grow(1.)
                            .shrink()
                            .gap(tk::GAP_INLINE)
                            .child(
                                text(endpoint.short_label())
                                    .shrink()
                                    .truncate_fade()
                                    .font(TextStyle::new(tk::TEXT_LABEL, 500.))
                                    .color(color(p.text_primary)),
                            )
                            .child(
                                text(format!(
                                    "{}  {address}",
                                    endpoint.transport.transport_badge()
                                ))
                                .shrink()
                                .truncate_fade()
                                .font(TextStyle::new(tk::TEXT_SMALL, 400.))
                                .color(color(p.text_muted)),
                            ),
                    )
                    .child(actions),
            );
        }
        card(p)
            .padding(16.0)
            .gap(10.0)
            .child(section_header(
                t.profiles_endpoints_title,
                None::<String>,
                None,
                p,
            ))
            .child(list)
            .child(section_header(
                t.profiles_add_endpoint,
                None::<String>,
                None,
                p,
            ))
            .child(
                row().w_full().gap(tk::GAP_COMPACT).child(
                    self.input(&s.endpoint_name, "endpoint-name", t.profiles_endpoint_name)
                        .on_edit(|s: &mut Client| &mut s.endpoint_name),
                ),
            )
            .child(
                row().w_full().gap(tk::GAP_COMPACT).child(
                    self.input(&s.endpoint_url, "endpoint-url", t.profiles_endpoint_url)
                        .on_edit(|s: &mut Client| &mut s.endpoint_url),
                ),
            )
            .child(
                row()
                    .w_full()
                    .gap(tk::GAP_COMPACT)
                    .child(
                        self.input(
                            &s.endpoint_secret,
                            "endpoint-secret",
                            t.profiles_endpoint_secret,
                        )
                        .on_edit(|s: &mut Client| &mut s.endpoint_secret),
                    )
                    .child(self.action(
                        "add-custom-endpoint".into(),
                        t.profiles_add_endpoint,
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
            )
    }
}
