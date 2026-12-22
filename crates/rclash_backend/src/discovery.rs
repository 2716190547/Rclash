use crate::client::MihomoClient;
use futures::future::join_all;
use rclash_core::models::{
    CoreEndpoint, DiscoveredEndpoint, EndpointDiscoveryState, EndpointTransport, TlsMode,
};
use rclash_core::CoreError;
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

/// Builds the ordered list of local Mihomo control endpoints to probe on startup.
pub fn default_discovery_candidates() -> Vec<CoreEndpoint> {
    let mut candidates = Vec::new();
    let mut seen_paths: HashSet<PathBuf> = HashSet::new();

    #[cfg(unix)]
    {
        let uid = unsafe { libc::geteuid() };
        let socket_specs = [
            (
                format!("verge-user-{uid}"),
                "Clash Verge Service",
                PathBuf::from(format!(
                    "/var/run/clash-verge-service/users/{uid}/verge-mihomo.sock"
                )),
                true,
            ),
            (
                format!("verge-run-user-{uid}"),
                "Clash Verge Service",
                PathBuf::from(format!(
                    "/run/clash-verge-service/users/{uid}/verge-mihomo.sock"
                )),
                true,
            ),
            (
                "verge-global-var-run".to_string(),
                "Clash Verge Socket",
                PathBuf::from("/var/run/clash-verge-service/verge-mihomo.sock"),
                true,
            ),
            (
                "verge-tmp".to_string(),
                "Clash Verge Socket (/tmp)",
                PathBuf::from("/tmp/verge/verge-mihomo.sock"),
                true,
            ),
        ];

        for (id, name, path, is_verge) in socket_specs {
            if seen_paths.insert(path.clone()) {
                candidates.push(CoreEndpoint {
                    id,
                    name: name.to_string(),
                    transport: EndpointTransport::UnixSocket { path },
                    secret: None,
                    is_auto_discovered: true,
                    is_verge_managed: is_verge,
                    allow_runtime_config_patch: None,
                });
            }
        }

        if let Ok(tmpdir) = std::env::var("TMPDIR") {
            let p = PathBuf::from(tmpdir).join("verge/verge-mihomo.sock");
            if seen_paths.insert(p.clone()) {
                candidates.push(CoreEndpoint {
                    id: "verge-tmpdir".to_string(),
                    name: "Clash Verge Socket".to_string(),
                    transport: EndpointTransport::UnixSocket { path: p },
                    secret: None,
                    is_auto_discovered: true,
                    is_verge_managed: true,
                    allow_runtime_config_patch: None,
                });
            }
        }
    }

    #[cfg(windows)]
    {
        let _ = &mut seen_paths;
        for (id, name, path) in [
            ("verge-pipe", "Clash Verge Pipe", r"\\.\pipe\verge-mihomo"),
            (
                "verge-service-pipe",
                "Clash Verge Service Pipe",
                r"\\.\pipe\clash-verge-service\verge-mihomo",
            ),
        ] {
            candidates.push(CoreEndpoint {
                id: id.to_string(),
                name: name.to_string(),
                transport: EndpointTransport::NamedPipe {
                    path: path.to_string(),
                },
                secret: None,
                is_auto_discovered: true,
                is_verge_managed: true,
                allow_runtime_config_patch: None,
            });
        }
    }

    for (id, name, url) in [
        (
            "local-http-9097",
            "Local Mihomo (9097)",
            "http://127.0.0.1:9097",
        ),
        (
            "local-http-9090",
            "Local Mihomo (9090)",
            "http://127.0.0.1:9090",
        ),
        (
            "local-http-9091",
            "Local Mihomo (9091)",
            "http://127.0.0.1:9091",
        ),
    ] {
        candidates.push(CoreEndpoint {
            id: id.to_string(),
            name: name.to_string(),
            transport: EndpointTransport::Http {
                base_url: url.to_string(),
                tls_mode: TlsMode::SystemRoots,
            },
            secret: None,
            is_auto_discovered: true,
            is_verge_managed: false,
            allow_runtime_config_patch: None,
        });
    }

    candidates
}

pub async fn probe_endpoint(endpoint: &CoreEndpoint, timeout: Duration) -> EndpointDiscoveryState {
    let client = match MihomoClient::new(endpoint.clone()) {
        Ok(c) => c,
        Err(e) => {
            return EndpointDiscoveryState::Unreachable {
                reason: e.to_string(),
            }
        }
    };

    match tokio::time::timeout(timeout, client.get_version()).await {
        Ok(Ok(version)) => EndpointDiscoveryState::Ready { version },
        Ok(Err(CoreError::Unauthorized)) => EndpointDiscoveryState::RequiresSecret,
        Ok(Err(err)) => EndpointDiscoveryState::Unreachable {
            reason: err.to_string(),
        },
        Err(_) => EndpointDiscoveryState::Unreachable {
            reason: "probe timed out".to_string(),
        },
    }
}

/// Probes all candidate endpoints concurrently and returns reachable (`Ready` or `RequiresSecret`) entries.
pub async fn discover_local_endpoints(
    extra_candidates: &[CoreEndpoint],
) -> Vec<DiscoveredEndpoint> {
    let mut all = default_discovery_candidates();
    for extra in extra_candidates {
        if !all.iter().any(|c| c.transport == extra.transport) {
            all.push(extra.clone());
        }
    }

    let timeout = Duration::from_millis(1200);
    let results = join_all(all.into_iter().map(|ep| async move {
        let state = probe_endpoint(&ep, timeout).await;
        DiscoveredEndpoint {
            endpoint: ep,
            state,
        }
    }))
    .await;

    results
        .into_iter()
        .filter(|d| !matches!(d.state, EndpointDiscoveryState::Unreachable { .. }))
        .collect()
}
