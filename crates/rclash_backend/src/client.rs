#[cfg(not(target_arch = "wasm32"))]
use crate::streams::throttle_frames;
use crate::transport::MihomoTransport;
#[cfg(not(target_arch = "wasm32"))]
use bytes::Bytes;
#[cfg(not(target_arch = "wasm32"))]
use futures::stream::{self, BoxStream, StreamExt};
use http::Method;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use rclash_core::models::{
    ConnectionSnapshot, ConnectionTotals, CoreConfig, CoreConfigPatch, CoreEndpoint, CoreVersion,
    ProxiesSnapshot, ProxyProvider, RuleEntry, RuleProvider,
};
#[cfg(not(target_arch = "wasm32"))]
use rclash_core::models::{LogEntry, LogLevel, MemorySample, TrafficSample};
use rclash_core::url_encode::encode_path_segment;
use rclash_core::CoreError;
use serde::{de::DeserializeOwned, Deserialize};
use std::collections::BTreeMap;
use std::sync::Arc;
#[cfg(not(target_arch = "wasm32"))]
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Deserialize)]
struct ProxiesResponse {
    #[serde(default)]
    proxies: ProxiesSnapshot,
}

#[derive(Deserialize)]
struct ProvidersResponse<T> {
    #[serde(default)]
    providers: BTreeMap<String, T>,
}

impl<T> ProvidersResponse<T> {
    fn into_list(self, name: fn(&mut T) -> &mut String) -> Vec<T> {
        self.providers
            .into_iter()
            .map(|(key, mut provider)| {
                let field = name(&mut provider);
                if field.is_empty() {
                    *field = key;
                }
                provider
            })
            .collect()
    }
}

#[derive(Deserialize)]
struct RulesResponse {
    #[serde(default)]
    rules: Vec<RuleEntry>,
}

#[derive(Deserialize)]
struct DelayResponse {
    delay: u32,
}

#[cfg(not(target_arch = "wasm32"))]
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

    async fn get_json<T: DeserializeOwned + Send + 'static>(
        &self,
        path: &str,
    ) -> Result<T, CoreError> {
        #[cfg(not(target_arch = "wasm32"))]
        return self.transport.get_json(path).await;
        #[cfg(target_arch = "wasm32")]
        decode_json(self.transport.request(Method::GET, path, None).await)
    }

    pub async fn get_version(&self) -> Result<CoreVersion, CoreError> {
        self.get_json("/version").await
    }

    pub async fn get_configs(&self) -> Result<CoreConfig, CoreError> {
        self.get_json("/configs").await
    }

    pub async fn patch_configs(&self, patch: &CoreConfigPatch) -> Result<(), CoreError> {
        let body =
            serde_json::to_vec(patch).map_err(|e| CoreError::Serialization(e.to_string()))?;
        self.transport
            .request(Method::PATCH, "/configs", Some(body))
            .await?;
        Ok(())
    }

    pub async fn get_proxies(&self) -> Result<ProxiesSnapshot, CoreError> {
        let resp: ProxiesResponse = self.get_json("/proxies").await?;
        Ok(resp.proxies)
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
        let encoded_url = utf8_percent_encode(url, NON_ALPHANUMERIC);
        let path = format!(
            "/group/{}/delay?url={encoded_url}&timeout={timeout_ms}",
            encode_path_segment(group)
        );
        self.get_json(&path).await
    }

    pub async fn test_proxy_delay(
        &self,
        name: &str,
        url: &str,
        timeout_ms: u32,
    ) -> Result<u32, CoreError> {
        let encoded_url = utf8_percent_encode(url, NON_ALPHANUMERIC);
        let path = format!(
            "/proxies/{}/delay?url={encoded_url}&timeout={timeout_ms}",
            encode_path_segment(name)
        );
        Ok(self.get_json::<DelayResponse>(&path).await?.delay)
    }

    pub async fn get_proxy_providers(&self) -> Result<Vec<ProxyProvider>, CoreError> {
        let resp: ProvidersResponse<ProxyProvider> = self.get_json("/providers/proxies").await?;
        Ok(resp.into_list(|p| &mut p.name))
    }

    pub async fn refresh_proxy_provider(&self, name: &str) -> Result<(), CoreError> {
        let path = format!("/providers/proxies/{}", encode_path_segment(name));
        self.transport.request(Method::PUT, &path, None).await?;
        Ok(())
    }

    pub async fn get_connections(&self) -> Result<ConnectionSnapshot, CoreError> {
        self.get_json("/connections").await
    }

    pub async fn get_connection_totals(&self) -> Result<ConnectionTotals, CoreError> {
        self.get_json("/connections").await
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

    pub async fn flush_dns_cache(&self) -> Result<(), CoreError> {
        self.transport
            .request(Method::POST, "/cache/dns/flush", None)
            .await?;
        Ok(())
    }

    pub async fn get_rules(&self) -> Result<Vec<RuleEntry>, CoreError> {
        Ok(self.get_json::<RulesResponse>("/rules").await?.rules)
    }

    pub async fn get_rule_providers(&self) -> Result<Vec<RuleProvider>, CoreError> {
        let resp: ProvidersResponse<RuleProvider> = self.get_json("/providers/rules").await?;
        Ok(resp.into_list(|p| &mut p.name))
    }

    pub async fn refresh_rule_provider(&self, name: &str) -> Result<(), CoreError> {
        let path = format!("/providers/rules/{}", encode_path_segment(name));
        self.transport.request(Method::PUT, &path, None).await?;
        Ok(())
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl MihomoClient {
    pub fn subscribe_traffic(&self) -> BoxStream<'static, Result<TrafficSample, CoreError>> {
        self.ws_frames("/traffic")
            .map(|frame| {
                let mut sample: TrafficSample = decode_json(frame)?;
                sample.timestamp_secs = now_unix_secs();
                Ok(sample)
            })
            .boxed()
    }

    pub fn subscribe_memory(&self) -> BoxStream<'static, Result<MemorySample, CoreError>> {
        self.ws_frames("/memory").map(decode_json).boxed()
    }

    pub fn subscribe_connections(
        &self,
    ) -> BoxStream<'static, Result<ConnectionSnapshot, CoreError>> {
        // Discard superseded frames before allocating connection records and metadata.
        throttle_frames(self.ws_frames("/connections"))
            .map(decode_json)
            .boxed()
    }

    pub fn subscribe_logs(
        &self,
        level: LogLevel,
    ) -> BoxStream<'static, Result<LogEntry, CoreError>> {
        let path = format!("/logs?level={}", level.as_mihomo_str());
        self.ws_frames(&path)
            .map(|frame| {
                let mut entry: LogEntry = decode_json(frame)?;
                entry.timestamp_secs = now_unix_secs();
                Ok(entry)
            })
            .boxed()
    }

    fn ws_frames(&self, path: &str) -> BoxStream<'static, Result<Bytes, CoreError>> {
        let subscription = Subscription {
            transport: self.transport.clone(),
            path: path.to_owned(),
            socket: None,
            retries: 0,
        };
        stream::unfold(Some(subscription), |state| async move {
            let mut sub = state?;
            loop {
                let error = match &mut sub.socket {
                    None => match sub.transport.connect_ws(&sub.path).await {
                        Ok(ws) => {
                            sub.socket = Some((ws, Instant::now()));
                            continue;
                        }
                        Err(error) => error,
                    },
                    Some((ws, since)) => {
                        let frame = ws.next().await;
                        if since.elapsed() >= Duration::from_secs(30) {
                            sub.retries = 0;
                        }
                        match frame {
                            Some(Ok(frame)) => return Some((Ok(frame), Some(sub))),
                            Some(Err(error)) => error,
                            None => CoreError::Transport("websocket closed".into()),
                        }
                    }
                };
                sub.socket = None;
                let Some(delay) = retry_delay(&error, sub.retries) else {
                    return Some((Err(error), None));
                };
                sub.retries += 1;
                tokio::time::sleep(delay).await;
            }
        })
        .boxed()
    }
}

// The stream owns the socket and the retry wait. Dropping it cancels both.
#[cfg(not(target_arch = "wasm32"))]
struct Subscription {
    transport: Arc<MihomoTransport>,
    path: String,
    socket: Option<(BoxStream<'static, Result<Bytes, CoreError>>, Instant)>,
    retries: u32,
}

#[cfg(not(target_arch = "wasm32"))]
fn retry_delay(error: &CoreError, retries: u32) -> Option<Duration> {
    match error {
        CoreError::Transport(_) | CoreError::Io(_) if retries < 5 => {
            Some(Duration::from_millis(250 << retries))
        }
        _ => None,
    }
}

fn decode_json<T: DeserializeOwned>(
    response: Result<impl AsRef<[u8]>, CoreError>,
) -> Result<T, CoreError> {
    serde_json::from_slice(response?.as_ref()).map_err(|e| CoreError::Serialization(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_provider_quota_with_both_counter_spellings() {
        let data: ProvidersResponse<ProxyProvider> = serde_json::from_str(
            r#"{"providers":{
            "a":{"subscriptionInfo":{"Upload":12,"Download":34,"Total":100,"Expire":1800000000}},
            "b":{"subscriptionInfo":{"upload":12,"download":34,"total":100,"expire":1800000000}}
        }}"#,
        )
        .unwrap();
        let a = data.providers["a"].subscription_info.as_ref().unwrap();
        assert_eq!(a.used_bytes(), 46);
        assert_eq!(a.expire, Some(1800000000));
        assert_eq!(Some(a), data.providers["b"].subscription_info.as_ref());
    }

    #[test]
    fn transient_retries_are_bounded_and_skip_auth_failures() {
        let lost = CoreError::Transport("closed".into());
        assert_eq!(retry_delay(&lost, 0), Some(Duration::from_millis(250)));
        assert_eq!(retry_delay(&lost, 4), Some(Duration::from_secs(4)));
        assert_eq!(retry_delay(&lost, 5), None);
        assert_eq!(retry_delay(&CoreError::Unauthorized, 0), None);
    }

    #[test]
    fn proxy_map_shares_long_candidates_in_either_wire_order() {
        let response: ProxiesResponse = serde_json::from_str(
            r#"{"proxies":{
                "香港专线一号 · Shadowsocks": {"type":"Shadowsocks"},
                "a":{"type":"Selector","all":["香港专线一号 · Shadowsocks","新加坡专线二号 · Hysteria2"]},
                "b":{"type":"Selector","all":["新加坡专线二号 · Hysteria2","short"]},
                "新加坡专线二号 · Hysteria2": {"type":"Hysteria2"},
                "short":{"type":"SS","all":null}
            }}"#,
        ).unwrap();
        let snapshot = response.proxies;
        let [a, b] = snapshot.groups.as_slice() else {
            panic!("expected two groups")
        };
        for name in &*a.all {
            let (key, node) = snapshot.nodes.get_key_value(name.as_str()).unwrap();
            assert!(key.is_heap_allocated());
            assert_eq!(key.as_ptr(), name.as_ptr());
            assert!(!node.node_type.is_heap_allocated());
        }
        assert_eq!(a.all[1].as_ptr(), b.all[0].as_ptr());
        assert!(!b.all[1].is_heap_allocated());
    }

    #[test]
    fn last_proxy_map_entry_wins_even_when_changing_kind() {
        let response: ProxiesResponse = serde_json::from_str(
            r#"{"proxies":{"a":{"type":"Selector","now":"b"},"a":{"type":"SS"}}}"#,
        )
        .unwrap();
        assert!(response.proxies.groups.is_empty());
        assert_eq!(response.proxies.nodes["a"].node_type, "SS");
    }

    #[test]
    fn last_delay_including_timeout_wins() {
        let response: ProxiesResponse = serde_json::from_str(
            r#"{
            "proxies": {
                "a": {"history": [{"delay": 5}, {"delay": 9}]},
                "b": {"history": [{"delay": 5}, {"delay": 0}]},
                "c": {"history": []}, "d": {"history": null}, "e": {}
            }
        }"#,
        )
        .unwrap();
        assert_eq!(response.proxies.nodes["a"].delay, Some(9));
        for key in ["b", "c", "d", "e"] {
            assert_eq!(response.proxies.nodes[key].delay, None);
        }
    }

    #[test]
    fn connection_fields_preserve_wire_names_and_nullable_chains() {
        let snapshot: ConnectionSnapshot = serde_json::from_str(
            r#"{"connections":[
            {"metadata":{"network":"tcp","type":"HTTPS","destinationIP":"::1","sourcePort":"443"},
             "chains":["节点", "Proxy"],"rulePayload":"example.com"},
            {"metadata":{"host":"a-very-long-host-name.example.org"},"chains":null}
        ]}"#,
        )
        .unwrap();
        let first = &snapshot.connections[0];
        assert_eq!(first.metadata.conn_type(), "HTTPS");
        assert_eq!(first.metadata.destination_ip(), "::1");
        assert_eq!(first.metadata.source_port(), "443");
        assert!(!first.metadata.network.is_heap_allocated());
        assert!(!first.rule_payload.is_heap_allocated());
        assert_eq!(first.chains.join(" → "), "节点 → Proxy");
        assert!(snapshot.connections[1].chains.is_empty());
        assert_eq!(
            snapshot.connections[1].metadata.host,
            "a-very-long-host-name.example.org"
        );
        let json = serde_json::to_vec(&snapshot).unwrap();
        assert_eq!(
            serde_json::from_slice::<ConnectionSnapshot>(&json).unwrap(),
            snapshot
        );
    }

    #[test]
    fn rule_fields_inline_short_labels_and_preserve_long_utf8_text() {
        let response: RulesResponse = serde_json::from_str(
            r#"{"rules":[
            {"type":"DOMAIN-SUFFIX","payload":"example.com","proxy":"DIRECT","size":1},
            {"type":"MATCH","proxy":"香港节点组 · 自动选择很长的名字"}, {}
        ]}"#,
        )
        .unwrap();
        let rule = &response.rules[0];
        assert!(!rule.rule_type.is_heap_allocated());
        assert!(!rule.proxy.is_heap_allocated());
        assert!(!rule.payload.is_heap_allocated());
        assert_eq!(rule.size, Some(1));
        assert_eq!(response.rules[1].proxy, "香港节点组 · 自动选择很长的名字");
        assert_eq!(response.rules[2], RuleEntry::default());
        let json = serde_json::to_vec(&response.rules).unwrap();
        assert_eq!(
            serde_json::from_slice::<Vec<RuleEntry>>(&json).unwrap(),
            response.rules
        );
    }

    #[test]
    fn provider_counts_nodes_without_decoding_their_history() {
        let response: ProvidersResponse<ProxyProvider> = serde_json::from_str(
            r#"{
            "providers": {
                "a": {"proxies": [{"history": [{"delay": 5}]}, {"name": "B"}]},
                "b": {"proxies": null},
                "c": {}
            }
        }"#,
        )
        .unwrap();
        assert_eq!(response.providers["a"].proxy_count, 2);
        assert_eq!(response.providers["b"].proxy_count, 0);
        assert_eq!(response.providers["c"].proxy_count, 0);
    }
}
