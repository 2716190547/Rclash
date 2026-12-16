use crate::transport::MihomoTransport;
use futures::stream::{self, BoxStream, StreamExt};
use hyper::Method;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use rclash_core::models::{
    ConnectionSnapshot, CoreConfig, CoreConfigPatch, CoreEndpoint, CoreVersion, LogEntry,
    LogLevel, MemorySample, ProxiesSnapshot, ProxyItem, ProxyProvider, RuleEntry, RuleProvider,
    TrafficSample,
};
use rclash_core::url_encode::encode_path_segment;
use rclash_core::CoreError;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Deserialize)]
struct ProxiesResponse {
    #[serde(default)]
    proxies: BTreeMap<String, ProxyItem>,
}

#[derive(Deserialize)]
struct ProxyProvidersResponse {
    #[serde(default)]
    providers: BTreeMap<String, ProxyProvider>,
}

#[derive(Deserialize)]
struct RulesResponse {
    #[serde(default)]
    rules: Vec<RuleEntry>,
}

#[derive(Deserialize)]
struct RuleProvidersResponse {
    #[serde(default)]
    providers: BTreeMap<String, RuleProvider>,
}

#[derive(Deserialize)]
struct DelayResponse {
    delay: u32,
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// High-level Mihomo REST + WebSocket client built on `MihomoTransport`.
pub struct MihomoClient {
    transport: Arc<MihomoTransport>,
}

impl MihomoClient {
    pub fn new(endpoint: CoreEndpoint) -> Result<Self, CoreError> {
        Ok(Self {
            transport: Arc::new(MihomoTransport::new(endpoint)?),
        })
    }

    pub fn endpoint(&self) -> &CoreEndpoint {
        self.transport.endpoint()
    }

    pub fn transport(&self) -> &MihomoTransport {
        &self.transport
    }

    pub async fn get_version(&self) -> Result<CoreVersion, CoreError> {
        let bytes = self.transport.request(Method::GET, "/version", None).await?;
        serde_json::from_slice(&bytes).map_err(|e| CoreError::Serialization(e.to_string()))
    }

    pub async fn get_configs(&self) -> Result<CoreConfig, CoreError> {
        let bytes = self.transport.request(Method::GET, "/configs", None).await?;
        serde_json::from_slice(&bytes).map_err(|e| CoreError::Serialization(e.to_string()))
    }

    pub async fn patch_configs(&self, patch: &CoreConfigPatch) -> Result<(), CoreError> {
        let body = serde_json::to_vec(patch)
            .map_err(|e| CoreError::Serialization(e.to_string()))?;
        self.transport
            .request(Method::PATCH, "/configs", Some(body))
            .await?;
        Ok(())
    }

    pub async fn get_proxies(&self) -> Result<ProxiesSnapshot, CoreError> {
        let bytes = self.transport.request(Method::GET, "/proxies", None).await?;
        let resp: ProxiesResponse = serde_json::from_slice(&bytes)
            .map_err(|e| CoreError::Serialization(e.to_string()))?;
        Ok(ProxiesSnapshot::from_mihomo_map(resp.proxies))
    }

    pub async fn select_proxy(&self, group: &str, node: &str) -> Result<(), CoreError> {
        let path = format!("/proxies/{}", encode_path_segment(group));
        let body = serde_json::to_vec(&serde_json::json!({ "name": node }))
            .map_err(|e| CoreError::Serialization(e.to_string()))?;
        self.transport
            .request(Method::PUT, &path, Some(body))
            .await?;
        Ok(())
    }

    pub async fn test_group_delay(
        &self,
        group: &str,
        url: &str,
        timeout_ms: u32,
    ) -> Result<BTreeMap<String, u32>, CoreError> {
        let encoded_url = utf8_percent_encode(url, NON_ALPHANUMERIC).to_string();
        let path = format!(
            "/group/{}/delay?url={encoded_url}&timeout={timeout_ms}",
            encode_path_segment(group)
        );
        let bytes = self.transport.request(Method::GET, &path, None).await?;
        serde_json::from_slice(&bytes).map_err(|e| CoreError::Serialization(e.to_string()))
    }

    pub async fn test_proxy_delay(
        &self,
        name: &str,
        url: &str,
        timeout_ms: u32,
    ) -> Result<u32, CoreError> {
        let encoded_url = utf8_percent_encode(url, NON_ALPHANUMERIC).to_string();
        let path = format!(
            "/proxies/{}/delay?url={encoded_url}&timeout={timeout_ms}",
            encode_path_segment(name)
        );
        let bytes = self.transport.request(Method::GET, &path, None).await?;
        let resp: DelayResponse = serde_json::from_slice(&bytes)
            .map_err(|e| CoreError::Serialization(e.to_string()))?;
        Ok(resp.delay)
    }

    pub async fn get_proxy_providers(&self) -> Result<Vec<ProxyProvider>, CoreError> {
        let bytes = self
            .transport
            .request(Method::GET, "/providers/proxies", None)
            .await?;
        let resp: ProxyProvidersResponse = serde_json::from_slice(&bytes)
            .map_err(|e| CoreError::Serialization(e.to_string()))?;
        Ok(resp
            .providers
            .into_iter()
            .map(|(k, mut v)| {
                if v.name.is_empty() {
                    v.name = k;
                }
                v
            })
            .collect())
    }

    pub async fn refresh_proxy_provider(&self, name: &str) -> Result<(), CoreError> {
        let path = format!("/providers/proxies/{}", encode_path_segment(name));
        self.transport.request(Method::PUT, &path, None).await?;
        Ok(())
    }

    pub async fn get_connections(&self) -> Result<ConnectionSnapshot, CoreError> {
        let bytes = self
            .transport
            .request(Method::GET, "/connections", None)
            .await?;
        serde_json::from_slice(&bytes).map_err(|e| CoreError::Serialization(e.to_string()))
    }

    pub async fn close_connection(&self, id: &str) -> Result<(), CoreError> {
        let path = format!("/connections/{}", encode_path_segment(id));
        self.transport.request(Method::DELETE, &path, None).await?;
        Ok(())
    }

    pub async fn close_all_connections(&self) -> Result<(), CoreError> {
        self.transport
            .request(Method::DELETE, "/connections", None)
            .await?;
        Ok(())
    }

    pub async fn get_rules(&self) -> Result<Vec<RuleEntry>, CoreError> {
        let bytes = self.transport.request(Method::GET, "/rules", None).await?;
        let resp: RulesResponse = serde_json::from_slice(&bytes)
            .map_err(|e| CoreError::Serialization(e.to_string()))?;
        Ok(resp.rules)
    }

    pub async fn get_rule_providers(&self) -> Result<Vec<RuleProvider>, CoreError> {
        let bytes = self
            .transport
            .request(Method::GET, "/providers/rules", None)
            .await?;
        let resp: RuleProvidersResponse = serde_json::from_slice(&bytes)
            .map_err(|e| CoreError::Serialization(e.to_string()))?;
        Ok(resp
            .providers
            .into_iter()
            .map(|(k, mut v)| {
                if v.name.is_empty() {
                    v.name = k;
                }
                v
            })
            .collect())
    }

    pub async fn refresh_rule_provider(&self, name: &str) -> Result<(), CoreError> {
        let path = format!("/providers/rules/{}", encode_path_segment(name));
        self.transport.request(Method::PUT, &path, None).await?;
        Ok(())
    }

    pub fn subscribe_traffic(&self) -> BoxStream<'static, Result<TrafficSample, CoreError>> {
        self.ws_json_stream("/traffic", |text| {
            let mut sample: TrafficSample = serde_json::from_str(&text)
                .map_err(|e| CoreError::Serialization(e.to_string()))?;
            sample.timestamp_secs = now_unix_secs();
            Ok(sample)
        })
    }

    pub fn subscribe_memory(&self) -> BoxStream<'static, Result<MemorySample, CoreError>> {
        self.ws_json_stream("/memory", |text| {
            serde_json::from_str(&text).map_err(|e| CoreError::Serialization(e.to_string()))
        })
    }

    pub fn subscribe_connections(
        &self,
    ) -> BoxStream<'static, Result<ConnectionSnapshot, CoreError>> {
        self.ws_json_stream("/connections", |text| {
            serde_json::from_str(&text).map_err(|e| CoreError::Serialization(e.to_string()))
        })
    }

    pub fn subscribe_logs(&self, level: LogLevel) -> BoxStream<'static, Result<LogEntry, CoreError>> {
        let path = format!("/logs?level={}", level.as_mihomo_str());
        self.ws_json_stream(&path, |text| {
            let mut entry: LogEntry = serde_json::from_str(&text)
                .map_err(|e| CoreError::Serialization(e.to_string()))?;
            entry.timestamp_secs = now_unix_secs();
            Ok(entry)
        })
    }

    fn ws_json_stream<T, F>(
        &self,
        path_and_query: &str,
        mapper: F,
    ) -> BoxStream<'static, Result<T, CoreError>>
    where
        T: Send + 'static,
        F: Fn(String) -> Result<T, CoreError> + Send + Sync + 'static,
    {
        let transport = self.transport.clone();
        let path = path_and_query.to_string();
        let fut = async move {
            match transport.connect_ws(&path).await {
                Ok(ws) => ws.map(move |res| res.and_then(&mapper)).boxed(),
                Err(e) => stream::once(async move { Err(e) }).boxed(),
            }
        };
        stream::once(fut).flatten().boxed()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_delay_including_timeout_wins() {
        let response: ProxiesResponse = serde_json::from_str(r#"{
            "proxies": {
                "a": {"history": [{"delay": 5}, {"delay": 9}]},
                "b": {"history": [{"delay": 5}, {"delay": 0}]},
                "c": {"history": []}, "d": {"history": null}, "e": {}
            }
        }"#).unwrap();
        assert_eq!(response.proxies["a"].delay, Some(9));
        for key in ["b", "c", "d", "e"] {
            assert_eq!(response.proxies[key].delay, None);
        }
    }

    #[test]
    fn provider_counts_nodes_without_decoding_their_history() {
        let response: ProxyProvidersResponse = serde_json::from_str(r#"{
            "providers": {
                "a": {"proxies": [{"history": [{"delay": 5}]}, {"name": "B"}]},
                "b": {"proxies": null},
                "c": {}
            }
        }"#).unwrap();
        assert_eq!(response.providers["a"].proxy_count, 2);
        assert_eq!(response.providers["b"].proxy_count, 0);
        assert_eq!(response.providers["c"].proxy_count, 0);
    }
}
