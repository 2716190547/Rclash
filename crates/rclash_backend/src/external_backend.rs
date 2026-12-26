use crate::client::MihomoClient;
use rclash_core::models::CoreEndpoint;
use rclash_core::{BackendCapabilities, CoreError};
use std::sync::Arc;

/// Phase 1 `CoreBackend` implementation backed by an external Mihomo controller.
pub struct ExternalCoreBackend {
    client: Arc<MihomoClient>,
    capabilities: BackendCapabilities,
}

impl ExternalCoreBackend {
    pub fn new(endpoint: CoreEndpoint) -> Result<Self, CoreError> {
        let capabilities = BackendCapabilities::for_external_endpoint(&endpoint);
        let client = Arc::new(MihomoClient::new(endpoint)?);
        Ok(Self {
            client,
            capabilities,
        })
    }

    /// The Android service owns the authenticated loopback controller.
    #[cfg(target_os = "android")]
    pub fn embedded_android(endpoint: CoreEndpoint) -> Result<Self, CoreError> {
        let mut backend = Self::new(endpoint)?;
        backend.capabilities = BackendCapabilities::embedded_android();
        Ok(backend)
    }

    /// The Packet Tunnel extension owns its own process and the system routes.
    #[cfg(target_os = "ios")]
    pub fn ios_tunnel(endpoint: CoreEndpoint) -> Result<Self, CoreError> {
        let mut backend = Self::new(endpoint)?;
        backend.capabilities = BackendCapabilities {
            can_control_sysproxy: false,
            can_control_tun: false,
            ..BackendCapabilities::managed()
        };
        Ok(backend)
    }

    pub fn client(&self) -> &Arc<MihomoClient> {
        &self.client
    }
}

/// Both backends forward every call to their `MihomoClient`; only capabilities differ.
macro_rules! forward_core_backend {
    ($backend:ty) => {
        const _: () = {
            use futures::future::BoxFuture;
            use futures::stream::BoxStream;
            use rclash_core::models::{
                ConnectionSnapshot, ConnectionTotals, CoreConfig, CoreConfigPatch, CoreEndpoint,
                CoreVersion, LogEntry, LogLevel, MemorySample, ProxiesSnapshot, ProxyProvider,
                RuleEntry, RuleProvider, TrafficSample,
            };
            use rclash_core::traits::CoreBackend;
            use rclash_core::{BackendCapabilities, CoreError};
            use std::collections::BTreeMap;

            impl CoreBackend for $backend {
                fn capabilities(&self) -> BackendCapabilities {
                    self.capabilities
                }

                fn endpoint(&self) -> Option<&CoreEndpoint> {
                    Some(self.client.endpoint())
                }

                fn get_version(&self) -> BoxFuture<'_, Result<CoreVersion, CoreError>> {
                    Box::pin(self.client.get_version())
                }

                fn get_configs(&self) -> BoxFuture<'_, Result<CoreConfig, CoreError>> {
                    Box::pin(self.client.get_configs())
                }

                fn patch_configs(
                    &self,
                    patch: CoreConfigPatch,
                ) -> BoxFuture<'_, Result<(), CoreError>> {
                    Box::pin(async move { self.client.patch_configs(&patch).await })
                }

                fn get_proxies(&self) -> BoxFuture<'_, Result<ProxiesSnapshot, CoreError>> {
                    Box::pin(self.client.get_proxies())
                }

                fn select_proxy(
                    &self,
                    group: String,
                    node: String,
                ) -> BoxFuture<'_, Result<(), CoreError>> {
                    Box::pin(async move { self.client.select_proxy(&group, &node).await })
                }

                fn test_group_delay(
                    &self,
                    group: String,
                    url: String,
                    timeout_ms: u32,
                ) -> BoxFuture<'_, Result<BTreeMap<String, u32>, CoreError>> {
                    Box::pin(
                        async move { self.client.test_group_delay(&group, &url, timeout_ms).await },
                    )
                }

                fn test_proxy_delay(
                    &self,
                    name: String,
                    url: String,
                    timeout_ms: u32,
                ) -> BoxFuture<'_, Result<u32, CoreError>> {
                    Box::pin(
                        async move { self.client.test_proxy_delay(&name, &url, timeout_ms).await },
                    )
                }

                fn get_proxy_providers(
                    &self,
                ) -> BoxFuture<'_, Result<Vec<ProxyProvider>, CoreError>> {
                    Box::pin(self.client.get_proxy_providers())
                }

                fn refresh_proxy_provider(
                    &self,
                    name: String,
                ) -> BoxFuture<'_, Result<(), CoreError>> {
                    Box::pin(async move { self.client.refresh_proxy_provider(&name).await })
                }

                fn get_connections(&self) -> BoxFuture<'_, Result<ConnectionSnapshot, CoreError>> {
                    Box::pin(self.client.get_connections())
                }

                fn get_connection_totals(
                    &self,
                ) -> BoxFuture<'_, Result<ConnectionTotals, CoreError>> {
                    Box::pin(self.client.get_connection_totals())
                }

                fn close_connection(&self, id: String) -> BoxFuture<'_, Result<(), CoreError>> {
                    Box::pin(async move { self.client.close_connection(&id).await })
                }

                fn close_all_connections(&self) -> BoxFuture<'_, Result<(), CoreError>> {
                    Box::pin(self.client.close_all_connections())
                }

                fn get_rules(&self) -> BoxFuture<'_, Result<Vec<RuleEntry>, CoreError>> {
                    Box::pin(self.client.get_rules())
                }

                fn get_rule_providers(
                    &self,
                ) -> BoxFuture<'_, Result<Vec<RuleProvider>, CoreError>> {
                    Box::pin(self.client.get_rule_providers())
                }

                fn refresh_rule_provider(
                    &self,
                    name: String,
                ) -> BoxFuture<'_, Result<(), CoreError>> {
                    Box::pin(async move { self.client.refresh_rule_provider(&name).await })
                }

                fn subscribe_traffic(
                    &self,
                ) -> BoxStream<'static, Result<TrafficSample, CoreError>> {
                    self.client.subscribe_traffic()
                }

                fn subscribe_memory(&self) -> BoxStream<'static, Result<MemorySample, CoreError>> {
                    self.client.subscribe_memory()
                }

                fn subscribe_connections(
                    &self,
                ) -> BoxStream<'static, Result<ConnectionSnapshot, CoreError>> {
                    self.client.subscribe_connections()
                }

                fn subscribe_logs(
                    &self,
                    level: LogLevel,
                ) -> BoxStream<'static, Result<LogEntry, CoreError>> {
                    self.client.subscribe_logs(level)
                }

                fn clear_idle_connections(&self) {
                    self.client.transport().clear_idle_pool();
                }
            }
        };
    };
}
pub(crate) use forward_core_backend;

forward_core_backend!(ExternalCoreBackend);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StreamPlan {
    pub home: bool,
    pub connections_ws: bool,
    pub logs_ws: bool,
    pub tray_traffic: bool,
}

impl StreamPlan {
    pub fn for_page(page: Option<rclash_core::navigation::NavPage>, menubar: bool) -> Self {
        use rclash_core::navigation::NavPage;
        let home = page == Some(NavPage::Home);
        Self {
            home,
            connections_ws: page == Some(NavPage::Connections),
            logs_ws: page == Some(NavPage::Logs),
            tray_traffic: menubar && !home,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::StreamPlan;
    use rclash_core::navigation::NavPage;

    #[test]
    fn only_home_shares_page_traffic_with_the_tray() {
        for page in NavPage::ALL {
            let plan = StreamPlan::for_page(Some(page), true);
            assert_eq!(plan.home, page == NavPage::Home);
            assert_eq!(plan.tray_traffic, !plan.home);
            assert_eq!(plan.connections_ws, page == NavPage::Connections);
            assert_eq!(plan.logs_ws, page == NavPage::Logs);
            assert!(!StreamPlan::for_page(Some(page), false).tray_traffic);
        }
    }
}
