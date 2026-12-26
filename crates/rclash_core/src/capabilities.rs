use crate::models::CoreEndpoint;

/// Explicit capability matrix distinguishing Phase 1 external endpoints from Phase 2 managed cores.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BackendCapabilities {
    pub is_managed: bool,
    pub is_remote: bool,
    pub shares_app_process: bool,
    pub can_manage_profiles: bool,
    pub can_control_sysproxy: bool,
    pub can_control_tun: bool,
    pub allow_runtime_config_patch: bool,
}

impl BackendCapabilities {
    pub fn for_external_endpoint(endpoint: &CoreEndpoint) -> Self {
        Self {
            is_managed: false,
            is_remote: endpoint.transport.is_remote(),
            shares_app_process: false,
            can_manage_profiles: false,
            can_control_sysproxy: false,
            can_control_tun: false,
            allow_runtime_config_patch: endpoint
                .allow_runtime_config_patch
                .unwrap_or(!endpoint.is_verge_managed),
        }
    }

    pub fn managed() -> Self {
        Self {
            is_managed: true,
            is_remote: false,
            shares_app_process: false,
            can_manage_profiles: true,
            can_control_sysproxy: true,
            can_control_tun: true,
            allow_runtime_config_patch: true,
        }
    }

    pub fn embedded_android() -> Self {
        Self {
            shares_app_process: true,
            can_control_sysproxy: false,
            can_control_tun: false,
            ..Self::managed()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{EndpointTransport, TlsMode};
    use std::path::PathBuf;

    #[test]
    fn controller_capabilities() {
        let local_verge = CoreEndpoint {
            id: "verge".into(),
            name: "Clash Verge".into(),
            transport: EndpointTransport::UnixSocket {
                path: PathBuf::from("/tmp/verge-mihomo.sock"),
            },
            secret: None,
            is_auto_discovered: true,
            is_verge_managed: true,
            allow_runtime_config_patch: None,
        };
        let caps = BackendCapabilities::for_external_endpoint(&local_verge);
        assert!(!caps.is_managed);
        assert!(!caps.shares_app_process);
        assert!(!caps.is_remote);
        assert!(!caps.can_manage_profiles);
        assert!(!caps.can_control_sysproxy);
        assert!(!caps.can_control_tun);
        assert!(!caps.allow_runtime_config_patch);

        let remote_nas = CoreEndpoint {
            id: "nas".into(),
            name: "Home NAS".into(),
            transport: EndpointTransport::Http {
                base_url: "http://192.168.1.2:9090".into(),
                tls_mode: TlsMode::SystemRoots,
            },
            secret: Some("sec".into()),
            is_auto_discovered: false,
            is_verge_managed: false,
            allow_runtime_config_patch: None,
        };
        let remote_caps = BackendCapabilities::for_external_endpoint(&remote_nas);
        assert!(!remote_caps.is_managed);
        assert!(remote_caps.is_remote);
        assert!(!remote_caps.shares_app_process);
        assert!(!remote_caps.can_control_sysproxy);
        assert!(!remote_caps.can_control_tun);
        assert!(remote_caps.allow_runtime_config_patch);

        let managed = BackendCapabilities::managed();
        assert!(managed.is_managed);
        assert!(!managed.shares_app_process);
        assert!(!managed.is_remote);
        assert!(managed.can_manage_profiles);
        assert!(managed.can_control_sysproxy);
        assert!(managed.can_control_tun);
        assert!(managed.allow_runtime_config_patch);

        let embedded = BackendCapabilities::embedded_android();
        assert!(embedded.is_managed);
        assert!(embedded.shares_app_process);
        assert!(!embedded.can_control_sysproxy);
        assert!(!embedded.can_control_tun);
    }
}
