//! A controller session owns no system proxy, tunnel, or process handles.
use crate::Selections;
use rclash_core::{
    buffers::redact_secrets,
    models::{
        CoreConfig, CoreEndpoint, CoreVersion, EndpointHealth, ProxiesSnapshot, ProxyProvider,
    },
    traits::CoreBackend,
    BackendCapabilities, CoreError,
};
use std::sync::Arc;

#[derive(Clone, Copy, Default)]
pub struct HostCapabilities {
    pub profiles: bool,
    pub system_proxy: bool,
    pub tunnel: bool,
}

impl HostCapabilities {
    pub const DESKTOP: Self = Self {
        profiles: true,
        system_proxy: true,
        tunnel: true,
    };

    pub fn effective(self, mut caps: BackendCapabilities) -> BackendCapabilities {
        caps.can_manage_profiles &= caps.is_managed && self.profiles;
        caps.can_control_sysproxy &= caps.is_managed && self.system_proxy;
        caps.can_control_tun &= caps.is_managed && self.tunnel;
        caps
    }
}

#[derive(Default)]
pub struct EndpointSession {
    pub backend: Option<Arc<dyn CoreBackend>>,
    pub active_endpoint: Option<CoreEndpoint>,
    pub capabilities: BackendCapabilities,
    pub health: EndpointHealth,
    pub version: Option<CoreVersion>,
    pub selections: Selections,
    pub epoch: u64,
    pub delays: crate::delay::DelayTests,
    pub chain_delays: crate::delay::ChainDelays,
    pub(crate) modes: crate::routing::ModeChanges,
}

pub struct Snapshot {
    epoch: u64,
    selection_revision: u64,
    mode_revision: u64,
    delay_revision: u64,
    version: Result<CoreVersion, CoreError>,
    config: Result<CoreConfig, CoreError>,
    proxies: Result<ProxiesSnapshot, CoreError>,
    providers: Result<Vec<ProxyProvider>, CoreError>,
}

pub struct RestoredSnapshot {
    pub config: Option<CoreConfig>,
    pub proxies: Option<ProxiesSnapshot>,
    pub providers: Option<Vec<ProxyProvider>>,
    pub error: Option<String>,
    pub retry: bool,
}

impl EndpointSession {
    pub fn local_proxy_addr(&self, config: &CoreConfig, managed_port: u16) -> Option<String> {
        let managed = self.capabilities.is_managed;
        match self.active_endpoint.as_ref() {
            Some(endpoint) if endpoint.transport.is_remote() => return None,
            None if !managed => return None,
            _ => {}
        }
        [
            config.mixed_port,
            config.port,
            if managed { managed_port } else { 0 },
        ]
        .into_iter()
        .find(|port| *port != 0)
        .map(|port| format!("127.0.0.1:{port}"))
    }

    pub fn connect(&mut self, backend: Arc<dyn CoreBackend>, host: HostCapabilities) {
        self.disconnect();
        self.capabilities = host.effective(backend.capabilities());
        self.active_endpoint = backend.endpoint().cloned();
        self.backend = Some(backend);
        self.health = EndpointHealth::Reconnecting;
    }

    pub fn disconnect(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.selections.reset();
        self.modes = Default::default();
        self.delays = Default::default();
        self.chain_delays.invalidate();
        self.backend = None;
        self.active_endpoint = None;
        self.health = EndpointHealth::Disconnected;
        self.capabilities = BackendCapabilities::default();
        self.version = None;
    }

    pub fn snapshot(&self) -> Option<impl std::future::Future<Output = Snapshot> + Send + 'static> {
        let backend = self.backend.clone()?;
        let epoch = self.epoch;
        let delay_revision = self.delays.revision();
        let mode_revision = self.modes.revision;
        let selection_revision = self.selections.revision();
        Some(async move {
            let (version, config, proxies, providers) = futures::join!(
                backend.get_version(),
                backend.get_configs(),
                backend.get_proxies(),
                backend.get_proxy_providers(),
            );
            Snapshot {
                epoch,
                selection_revision,
                mode_revision,
                delay_revision,
                version,
                config,
                proxies,
                providers,
            }
        })
    }

    pub fn restore(&mut self, snapshot: Snapshot) -> Option<RestoredSnapshot> {
        if snapshot.epoch != self.epoch {
            return None;
        }
        let mut error = None;
        self.health = match snapshot.version {
            Ok(version) => {
                self.version = Some(version);
                EndpointHealth::Connected
            }
            Err(CoreError::Unauthorized) => {
                error = Some("401 Unauthorized".into());
                EndpointHealth::RequiresSecret
            }
            Err(err) => {
                let reason = redact_secrets(&err.to_string());
                error = Some(reason.clone());
                EndpointHealth::Error(reason)
            }
        };
        let stale = self.selections.revision() != snapshot.selection_revision
            || self.delays.revision() != snapshot.delay_revision;
        let stale_mode = self.modes.revision != snapshot.mode_revision;
        let retry = (stale && snapshot.proxies.is_ok()) || (stale_mode && snapshot.config.is_ok());
        if let Err(err) = &snapshot.proxies {
            error.get_or_insert_with(|| redact_secrets(&err.to_string()));
        }
        Some(RestoredSnapshot {
            config: snapshot
                .config
                .ok()
                .filter(|_| !stale_mode && self.pending_mode().is_none()),
            proxies: snapshot.proxies.ok().filter(|_| !stale),
            providers: snapshot.providers.ok(),
            error,
            retry,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn response(session: &EndpointSession) -> Snapshot {
        Snapshot {
            epoch: session.epoch,
            selection_revision: session.selections.revision(),
            mode_revision: session.modes.revision,
            delay_revision: session.delays.revision(),
            version: Ok(CoreVersion::default()),
            config: Ok(CoreConfig::default()),
            proxies: Ok(ProxiesSnapshot::default()),
            providers: Ok(vec![]),
        }
    }

    #[test]
    fn disconnect_rejects_late_snapshot_and_pending_writes() {
        let mut session = EndpointSession::default();
        let old = response(&session);
        session.selections.begin("group".into(), "node".into());
        session.disconnect();
        assert!(session.restore(old).is_none());
        assert!(session.selections.pending("group").is_none());
        assert_eq!(session.health, EndpointHealth::Disconnected);
        assert!(session.version.is_none());
    }

    #[test]
    fn auth_failure_can_recover_and_stale_topology_needs_a_new_read() {
        let mut session = EndpointSession::default();
        let mut failed = response(&session);
        failed.version = Err(CoreError::Unauthorized);
        session.restore(failed).unwrap();
        assert_eq!(session.health, EndpointHealth::RequiresSecret);
        let snapshot = response(&session);
        session.selections.reset();
        let update = session.restore(snapshot).unwrap();
        assert_eq!(session.health, EndpointHealth::Connected);
        assert!(update.retry && update.proxies.is_none());
        assert!(update.config.is_some());
    }

    #[test]
    fn both_endpoint_and_host_must_allow_local_control() {
        let mut external = BackendCapabilities::managed();
        external.is_managed = false;
        let local_only = HostCapabilities::DESKTOP.effective(external);
        let remote_only = HostCapabilities::default().effective(BackendCapabilities::managed());
        for caps in [local_only, remote_only] {
            assert!(
                !caps.can_control_tun && !caps.can_control_sysproxy && !caps.can_manage_profiles
            );
            assert!(caps.allow_runtime_config_patch);
        }
    }
}
