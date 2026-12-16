use crate::storage::ProfileStore;
use bytes::Bytes;
use http_body_util::{BodyExt, Empty};
use hyper::client::conn::http1;
use hyper::{Method, Request, StatusCode};
use hyper_util::rt::TokioIo;
use rclash_core::buffers::redact_secrets;
use rclash_core::config::{ProfileIndex, SubscriptionProxyMode};
use rclash_core::models::{Profile, ProfileKind, SubscriptionUserinfo};
use rclash_core::CoreError;
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, RootCertStore};
use serde_yaml_ng::Value;
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

const MAX_REDIRECTS: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FetchRoute {
    Direct,
    ViaProxy,
}

#[derive(Debug, Clone)]
pub struct HttpFetchResponse {
    pub status: u16,
    pub headers: BTreeMap<String, String>,
    pub body: Vec<u8>,
    pub route: FetchRoute,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionFetchResult {
    pub yaml: String,
    pub userinfo: Option<SubscriptionUserinfo>,
    pub update_interval_mins: Option<u64>,
    pub suggested_name: Option<String>,
    pub route: FetchRoute,
}

#[derive(Debug, Clone)]
struct ParsedUrl {
    is_https: bool,
    host: String,
    port: u16,
    path_and_query: String,
}

impl ParsedUrl {
    fn parse(raw: &str) -> Result<Self, CoreError> {
        let trimmed = raw.trim();
        let (is_https, rest) = if let Some(r) = trimmed.strip_prefix("https://") {
            (true, r)
        } else if let Some(r) = trimmed.strip_prefix("http://") {
            (false, r)
        } else {
            return Err(CoreError::Validation(format!(
                "unsupported URL scheme (expected http:// or https://): {}",
                redact_secrets(trimmed)
            )));
        };

        let (authority, path_and_query) = match rest.split_once('/') {
            Some((auth, path)) => (auth, format!("/{path}")),
            None => (rest, "/".to_string()),
        };

        let default_port = if is_https { 443 } else { 80 };
        let (host, port) = if let Some(bracket_rest) = authority.strip_prefix('[') {
            let (h, after) = bracket_rest
                .split_once(']')
                .ok_or_else(|| CoreError::Validation("invalid IPv6 host in URL".into()))?;
            let p = if let Some(p_str) = after.strip_prefix(':') {
                p_str
                    .parse::<u16>()
                    .map_err(|_| CoreError::Validation("invalid port in URL".into()))?
            } else {
                default_port
            };
            (h.to_string(), p)
        } else if let Some((h, p_str)) = authority.rsplit_once(':') {
            let p = p_str
                .parse::<u16>()
                .map_err(|_| CoreError::Validation("invalid port in URL".into()))?;
            (h.to_string(), p)
        } else {
            (authority.to_string(), default_port)
        };

        if host.is_empty() {
            return Err(CoreError::Validation("missing host in URL".into()));
        }

        Ok(Self {
            is_https,
            host,
            port,
            path_and_query,
        })
    }

    fn host_header(&self) -> String {
        if self.host.contains(':') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }

    fn host_header_for_probe(&self) -> String {
        let is_default_port =
            (self.is_https && self.port == 443) || (!self.is_https && self.port == 80);
        if is_default_port {
            if self.host.contains(':') {
                format!("[{}]", self.host)
            } else {
                self.host.clone()
            }
        } else {
            self.host_header()
        }
    }
}

static SYSTEM_TLS_CONFIG: OnceLock<Arc<ClientConfig>> = OnceLock::new();

fn build_system_tls_config() -> Result<Arc<ClientConfig>, CoreError> {
    if let Some(cfg) = SYSTEM_TLS_CONFIG.get() {
        return Ok(cfg.clone());
    }
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut roots = RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let cfg = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| CoreError::Transport(format!("tls protocol error: {e}")))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    let arc = Arc::new(cfg);
    let _ = SYSTEM_TLS_CONFIG.set(arc.clone());
    Ok(arc)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProxyProbeOutcome {
    Ok(u32),
    Failed,
    ProxyUnreachable,
}

/// Probes a target URL through the local HTTP/mixed proxy port so real routing rules apply.
pub async fn probe_url_via_proxy(
    url: &str,
    proxy_addr: &str,
    timeout_ms: u32,
) -> ProxyProbeOutcome {
    let Ok(parsed) = ParsedUrl::parse(url) else {
        return ProxyProbeOutcome::Failed;
    };
    let proxy_clean = proxy_addr
        .trim()
        .trim_start_matches("http://")
        .trim_start_matches("https://")
        .trim_end_matches('/');
    if proxy_clean.is_empty() {
        return ProxyProbeOutcome::ProxyUnreachable;
    }

    let tls_cfg = if parsed.is_https {
        match build_system_tls_config() {
            Ok(cfg) => Some(cfg),
            Err(_) => return ProxyProbeOutcome::Failed,
        }
    } else {
        None
    };

    let timeout = Duration::from_millis(timeout_ms.clamp(500, 15000) as u64);
    let started = Instant::now();

    let fut = async {
        let mut stream = match TcpStream::connect(proxy_clean).await {
            Ok(s) => s,
            Err(_) => return ProxyProbeOutcome::ProxyUnreachable,
        };

        let (request_target, mut sender) = if parsed.is_https {
            let connect_req = format!(
                "CONNECT {}:{} HTTP/1.1\r\nHost: {}:{}\r\n\r\n",
                parsed.host, parsed.port, parsed.host, parsed.port
            );
            if stream.write_all(connect_req.as_bytes()).await.is_err() {
                return ProxyProbeOutcome::Failed;
            }

            let mut reader = BufReader::new(&mut stream);
            let mut status_line = String::new();
            if reader.read_line(&mut status_line).await.is_err() {
                return ProxyProbeOutcome::Failed;
            }
            if !status_line.contains(" 200 ")
                && !status_line.starts_with("HTTP/1.1 200")
                && !status_line.starts_with("HTTP/1.0 200")
            {
                return ProxyProbeOutcome::Failed;
            }
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).await.is_err() {
                    return ProxyProbeOutcome::Failed;
                }
                if line == "\r\n" || line == "\n" || line.is_empty() {
                    break;
                }
            }
            drop(reader);

            let Ok(server_name) = ServerName::try_from(parsed.host.clone()) else {
                return ProxyProbeOutcome::Failed;
            };
            let Ok(tls_stream) = TlsConnector::from(tls_cfg.expect("tls_cfg for https"))
                .connect(server_name, stream)
                .await
            else {
                return ProxyProbeOutcome::Failed;
            };
            let Ok((tx, conn)) = http1::handshake(TokioIo::new(tls_stream)).await else {
                return ProxyProbeOutcome::Failed;
            };
            tokio::spawn(async move {
                let _ = conn.await;
            });
            (parsed.path_and_query.clone(), tx)
        } else {
            let Ok((tx, conn)) = http1::handshake(TokioIo::new(stream)).await else {
                return ProxyProbeOutcome::Failed;
            };
            tokio::spawn(async move {
                let _ = conn.await;
            });
            (url.to_string(), tx)
        };

        let method = if parsed.path_and_query.contains("generate_204") {
            Method::GET
        } else {
            Method::HEAD
        };
        let Ok(req) = Request::builder()
            .method(method)
            .uri(&request_target)
            .header("Host", parsed.host_header_for_probe())
            .header("User-Agent", "Rclash/1.0")
            .header("Accept", "*/*")
            .header("Connection", "close")
            .body(Empty::<Bytes>::new())
        else {
            return ProxyProbeOutcome::Failed;
        };

        match sender.send_request(req).await {
            Ok(resp) if resp.status().as_u16() < 500 => {
                let ms = started.elapsed().as_millis().clamp(1, u32::MAX as u128) as u32;
                ProxyProbeOutcome::Ok(ms)
            }
            _ => ProxyProbeOutcome::Failed,
        }
    };

    tokio::time::timeout(timeout, fut)
        .await
        .unwrap_or(ProxyProbeOutcome::Failed)
}

pub(crate) async fn get_response(
    url: &str,
    user_agent: &str,
    proxy_addr: Option<&str>,
) -> Result<hyper::Response<hyper::body::Incoming>, CoreError> {
    let parsed = ParsedUrl::parse(url)?;
    let use_proxy = proxy_addr.map(str::trim).filter(|s| !s.is_empty());

    let (request_target, mut sender) = if let Some(proxy_host_port) = use_proxy {
        let proxy_clean = proxy_host_port
            .trim_start_matches("http://")
            .trim_start_matches("https://")
            .trim_end_matches('/');
        let mut stream = TcpStream::connect(proxy_clean).await.map_err(|e| {
            CoreError::Transport(format!("proxy connect failed ({proxy_clean}): {e}"))
        })?;

        if parsed.is_https {
            let connect_req = format!(
                "CONNECT {}:{} HTTP/1.1\r\nHost: {}:{}\r\n\r\n",
                parsed.host, parsed.port, parsed.host, parsed.port
            );
            stream
                .write_all(connect_req.as_bytes())
                .await
                .map_err(|e| CoreError::Transport(format!("proxy CONNECT write failed: {e}")))?;

            let mut reader = BufReader::new(&mut stream);
            let mut status_line = String::new();
            reader
                .read_line(&mut status_line)
                .await
                .map_err(|e| CoreError::Transport(format!("proxy CONNECT read failed: {e}")))?;
            if !status_line.contains(" 200 ") && !status_line.starts_with("HTTP/1.1 200") && !status_line.starts_with("HTTP/1.0 200") {
                return Err(CoreError::Transport(format!(
                    "proxy CONNECT rejected: {}",
                    status_line.trim()
                )));
            }
            loop {
                let mut line = String::new();
                reader
                    .read_line(&mut line)
                    .await
                    .map_err(|e| CoreError::Transport(format!("proxy header read failed: {e}")))?;
                if line == "\r\n" || line == "\n" || line.is_empty() {
                    break;
                }
            }
            drop(reader);

            let tls_cfg = build_system_tls_config()?;
            let server_name = ServerName::try_from(parsed.host.clone())
                .map_err(|_| CoreError::Transport(format!("invalid TLS host: {}", parsed.host)))?;
            let tls_stream = TlsConnector::from(tls_cfg)
                .connect(server_name, stream)
                .await
                .map_err(|e| CoreError::Transport(format!("proxied TLS handshake failed: {e}")))?;

            let (tx, conn) = http1::handshake(TokioIo::new(tls_stream))
                .await
                .map_err(|e| CoreError::Transport(format!("http1 handshake failed: {e}")))?;
            tokio::spawn(async move {
                let _ = conn.await;
            });
            (parsed.path_and_query.clone(), tx)
        } else {
            let (tx, conn) = http1::handshake(TokioIo::new(stream))
                .await
                .map_err(|e| CoreError::Transport(format!("proxy http1 handshake failed: {e}")))?;
            tokio::spawn(async move {
                let _ = conn.await;
            });
            (url.to_string(), tx)
        }
    } else {
        let stream = TcpStream::connect((parsed.host.as_str(), parsed.port))
            .await
            .map_err(|e| CoreError::Transport(format!("connect failed: {e}")))?;
        if parsed.is_https {
            let tls_cfg = build_system_tls_config()?;
            let server_name = ServerName::try_from(parsed.host.clone())
                .map_err(|_| CoreError::Transport(format!("invalid TLS host: {}", parsed.host)))?;
            let tls_stream = TlsConnector::from(tls_cfg)
                .connect(server_name, stream)
                .await
                .map_err(|e| CoreError::Transport(format!("TLS handshake failed: {e}")))?;
            let (tx, conn) = http1::handshake(TokioIo::new(tls_stream))
                .await
                .map_err(|e| CoreError::Transport(format!("http1 handshake failed: {e}")))?;
            tokio::spawn(async move {
                let _ = conn.await;
            });
            (parsed.path_and_query.clone(), tx)
        } else {
            let (tx, conn) = http1::handshake(TokioIo::new(stream))
                .await
                .map_err(|e| CoreError::Transport(format!("http1 handshake failed: {e}")))?;
            tokio::spawn(async move {
                let _ = conn.await;
            });
            (parsed.path_and_query.clone(), tx)
        }
    };

    let req = Request::builder()
        .method(Method::GET)
        .uri(&request_target)
        .header("Host", parsed.host_header())
        .header("User-Agent", user_agent)
        .header("Accept", "*/*")
        .header("Connection", "close")
        .body(Empty::<Bytes>::new())
        .map_err(|e| CoreError::Transport(e.to_string()))?;

    sender
        .send_request(req)
        .await
        .map_err(|e| CoreError::Transport(format!("HTTP request failed: {e}")))
}

async fn send_once(
    url: &str,
    user_agent: &str,
    proxy_addr: Option<&str>,
) -> Result<(StatusCode, BTreeMap<String, String>, Vec<u8>), CoreError> {
    let resp = get_response(url, user_agent, proxy_addr).await?;
    let status = resp.status();
    let mut headers = BTreeMap::new();
    for (k, v) in resp.headers() {
        if let Ok(val) = v.to_str() {
            headers.insert(k.as_str().to_ascii_lowercase(), val.to_string());
        }
    }
    let body = resp
        .into_body()
        .collect()
        .await
        .map_err(|e| CoreError::Transport(format!("body read failed: {e}")))?
        .to_bytes()
        .to_vec();

    Ok((status, headers, body))
}

async fn fetch_following_redirects(
    url: &str,
    user_agent: &str,
    proxy_addr: Option<&str>,
    route: FetchRoute,
) -> Result<HttpFetchResponse, CoreError> {
    let mut current = url.to_string();
    for _ in 0..=MAX_REDIRECTS {
        let (status, headers, body) = send_once(&current, user_agent, proxy_addr).await?;
        if matches!(
            status,
            StatusCode::MOVED_PERMANENTLY
                | StatusCode::FOUND
                | StatusCode::SEE_OTHER
                | StatusCode::TEMPORARY_REDIRECT
                | StatusCode::PERMANENT_REDIRECT
        ) {
            if let Some(location) = headers.get("location") {
                if location.starts_with("http://") || location.starts_with("https://") {
                    current = location.clone();
                    continue;
                }
            }
        }

        if !status.is_success() {
            return Err(CoreError::HttpStatus {
                status: status.as_u16(),
                body: redact_secrets(&String::from_utf8_lossy(&body)),
            });
        }

        return Ok(HttpFetchResponse {
            status: status.as_u16(),
            headers,
            body,
            route,
        });
    }
    Err(CoreError::Transport("too many HTTP redirects".into()))
}

/// Fetches a URL using `SubscriptionProxyMode` (`Direct`, `ViaProxy`, or `AutoFallback`).
pub async fn fetch_url(
    url: &str,
    user_agent: &str,
    proxy_mode: SubscriptionProxyMode,
    proxy_addr: Option<&str>,
) -> Result<HttpFetchResponse, CoreError> {
    let ua = if user_agent.trim().is_empty() {
        "clash.meta/Rclash"
    } else {
        user_agent.trim()
    };

    match proxy_mode {
        SubscriptionProxyMode::Direct => {
            fetch_following_redirects(url, ua, None, FetchRoute::Direct).await
        }
        SubscriptionProxyMode::ViaProxy => {
            let proxy = proxy_addr.filter(|p| !p.trim().is_empty()).ok_or_else(|| {
                CoreError::Transport("proxy mode selected but no local proxy port is available".into())
            })?;
            fetch_following_redirects(url, ua, Some(proxy), FetchRoute::ViaProxy).await
        }
        SubscriptionProxyMode::AutoFallback => {
            match fetch_following_redirects(url, ua, None, FetchRoute::Direct).await {
                Ok(resp) => Ok(resp),
                Err(direct_err) => {
                    if let Some(proxy) = proxy_addr.filter(|p| !p.trim().is_empty()) {
                        fetch_following_redirects(url, ua, Some(proxy), FetchRoute::ViaProxy)
                            .await
                            .map_err(|proxy_err| {
                                CoreError::Transport(redact_secrets(&format!(
                                    "direct failed ({direct_err}); proxy fallback failed ({proxy_err})"
                                )))
                            })
                    } else {
                        Err(CoreError::Transport(redact_secrets(&direct_err.to_string())))
                    }
                }
            }
        }
    }
}

/// Fetches and validates remote Mihomo subscription profiles.
#[derive(Debug, Clone, Default)]
pub struct SubscriptionFetcher;

impl SubscriptionFetcher {
    pub fn new() -> Self {
        Self
    }

    pub async fn fetch(
        &self,
        url: &str,
        user_agent: &str,
        proxy_mode: SubscriptionProxyMode,
        proxy_addr: Option<&str>,
    ) -> Result<SubscriptionFetchResult, CoreError> {
        let resp = fetch_url(url, user_agent, proxy_mode, proxy_addr).await?;
        let yaml = String::from_utf8(resp.body)
            .map_err(|e| CoreError::Validation(format!("subscription body is not UTF-8: {e}")))?;

        let parsed: Value = serde_yaml_ng::from_str(&yaml).map_err(|e| {
            CoreError::Validation(redact_secrets(&format!(
                "subscription response is not valid YAML: {e}"
            )))
        })?;
        if !parsed.is_mapping() {
            return Err(CoreError::Validation(
                "subscription YAML root must be a mapping".into(),
            ));
        }

        let userinfo = resp
            .headers
            .get("subscription-userinfo")
            .and_then(|raw| SubscriptionUserinfo::parse_header(raw));
        let update_interval_mins = resp
            .headers
            .get("profile-update-interval")
            .and_then(|raw| raw.trim().parse::<u64>().ok())
            .map(|hours| hours.saturating_mul(60));
        let suggested_name = resp
            .headers
            .get("content-disposition")
            .and_then(|cd| parse_content_disposition_filename(cd));

        Ok(SubscriptionFetchResult {
            yaml,
            userinfo,
            update_interval_mins,
            suggested_name,
            route: resp.route,
        })
    }

}

impl SubscriptionFetchResult {
    pub fn create_profile(
        self,
        store: &ProfileStore,
        index: &mut ProfileIndex,
        name: &str,
        url: &str,
        user_agent: String,
    ) -> Result<Profile, CoreError> {
        let name = match name.trim() {
            "" => self.suggested_name.as_deref().unwrap_or("Subscription"),
            name => name,
        };
        store.create_subscription_profile(
            index,
            name,
            url,
            &self.yaml,
            self.userinfo,
            self.update_interval_mins,
            Some(user_agent),
        )
    }

    pub fn refresh_profile(
        self,
        store: &ProfileStore,
        index: &mut ProfileIndex,
        profile_id: &str,
        source_url: &str,
    ) -> Result<(), CoreError> {
        let profile = index
            .profiles
            .iter_mut()
            .find(|profile| profile.id == profile_id)
            .ok_or_else(|| CoreError::NotFound(format!("profile {profile_id}")))?;
        match &mut profile.kind {
            ProfileKind::Subscription { url, userinfo, update_interval_mins, .. }
                if url == source_url => {
                if self.userinfo.is_some() {
                    *userinfo = self.userinfo;
                }
                if self.update_interval_mins.is_some() {
                    *update_interval_mins = self.update_interval_mins;
                }
            }
            _ => return Err(CoreError::Validation("Subscription source changed".into())),
        }
        store.write_profile_yaml(profile, &self.yaml)?;
        profile.updated_at = Some(crate::storage::unix_timestamp_str());
        store.save_index(index)
    }
}

fn parse_content_disposition_filename(header: &str) -> Option<String> {
    for part in header.split(';') {
        let trimmed = part.trim();
        if let Some(val) = trimmed.strip_prefix("filename=") {
            let clean = val.trim_matches('"').trim_matches('\'').trim();
            if !clean.is_empty() {
                return Some(clean.to_string());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::ProfileStore;
    use rclash_core::config::{AppPaths, ProfileIndex};
    use tokio::net::TcpListener;

    #[test]
    fn refresh_applies_to_latest_profile_index() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths {
            config_dir: dir.path().join("config"),
            data_dir: dir.path().join("data"),
        };
        let store = ProfileStore::new(paths);
        let mut index = ProfileIndex::default();
        let subscription = store
            .create_subscription_profile(
                &mut index,
                "Subscription",
                "https://example.invalid/sub",
                "mixed-port: 7890\n",
                None,
                None,
                None,
            )
            .unwrap();
        let local = store
            .create_local_profile(
                &mut index,
                "Added during download",
                "mixed-port: 7891\n",
            )
            .unwrap();
        index.active_profile_id = Some(local.id.clone());
        store.save_index(&index).unwrap();

        SubscriptionFetchResult {
            yaml: "mixed-port: 7892\n".into(),
            userinfo: None,
            update_interval_mins: None,
            suggested_name: None,
            route: FetchRoute::Direct,
        }
        .refresh_profile(
            &store,
            &mut index,
            &subscription.id,
            "https://example.invalid/sub",
        )
        .unwrap();

        let saved = store.load_index();
        assert_eq!(saved.profiles.len(), 2);
        assert_eq!(saved.active_profile_id.as_deref(), Some(local.id.as_str()));
        assert_eq!(
            std::fs::read_to_string(store.profile_file_path(&subscription)).unwrap(),
            "mixed-port: 7892\n"
        );
    }

    #[tokio::test]
    async fn probe_returns_proxy_unreachable_when_port_closed() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener);

        let out = probe_url_via_proxy(
            "http://example.com/",
            &addr.to_string(),
            // Windows retries loopback connections before reporting refusal.
            5000,
        )
        .await;
        assert_eq!(out, ProxyProbeOutcome::ProxyUnreachable);
    }

    #[tokio::test]
    async fn probe_succeeds_against_local_http_proxy_server() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut reader = BufReader::new(&mut sock);
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).await.unwrap_or(0) == 0 {
                        break;
                    }
                    if line == "\r\n" || line == "\n" {
                        break;
                    }
                }
                let _ = sock
                    .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
                    .await;
            }
        });

        let out = probe_url_via_proxy(
            "http://www.gstatic.com/generate_204",
            &addr.to_string(),
            2000,
        )
        .await;
        let _ = server.await;
        assert!(matches!(out, ProxyProbeOutcome::Ok(ms) if ms >= 1));
    }
}
