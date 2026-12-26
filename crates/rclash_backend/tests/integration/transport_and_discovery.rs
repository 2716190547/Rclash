use bytes::Bytes;
use futures::StreamExt;
use http_body_util::{BodyExt, Full};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use rclash_backend::{discover_local_endpoints, probe_endpoint, ExternalCoreBackend, MihomoClient};
use rclash_core::models::{
    CoreConfigPatch, CoreEndpoint, EndpointDiscoveryState, EndpointTransport, RoutingMode, TlsMode,
};
use rclash_core::traits::CoreBackend;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// Minimal HTTP/1.1 + WebSocket-upgrade handler for in-process Mock Mihomo server.
async fn spawn_mock_http_server(
    expected_secret: Option<String>,
) -> (std::net::SocketAddr, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let recorded_paths = Arc::new(Mutex::new(Vec::new()));
    let paths_clone = recorded_paths.clone();

    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                break;
            };
            let secret = expected_secret.clone();
            let paths = paths_clone.clone();
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let n = stream.peek(&mut buf).await.unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]);
                if head.contains("Upgrade: websocket") || head.contains("upgrade: websocket") {
                    handle_raw_ws(stream, secret).await;
                    return;
                }

                let io = TokioIo::new(stream);
                let _ = http1::Builder::new()
                    .serve_connection(
                        io,
                        service_fn(move |req: Request<hyper::body::Incoming>| {
                            let secret = secret.clone();
                            let paths = paths.clone();
                            async move { handle_http_req(req, secret, paths).await }
                        }),
                    )
                    .await;
            });
        }
    });

    (addr, recorded_paths)
}

async fn handle_http_req(
    req: Request<hyper::body::Incoming>,
    expected_secret: Option<String>,
    recorded_paths: Arc<Mutex<Vec<String>>>,
) -> Result<Response<Full<Bytes>>, hyper::Error> {
    if let Some(sec) = expected_secret.as_deref() {
        let auth_ok = req
            .headers()
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v == format!("Bearer {sec}"));
        if !auth_ok {
            return Ok(Response::builder()
                .status(StatusCode::UNAUTHORIZED)
                .body(Full::new(Bytes::from("{\"message\":\"Unauthorized\"}")))
                .unwrap());
        }
    }

    let path_q = req
        .uri()
        .path_and_query()
        .map(|pq| pq.as_str().to_string())
        .unwrap_or_else(|| req.uri().path().to_string());
    recorded_paths.lock().unwrap().push(path_q.clone());

    let method = req.method().clone();
    let _body = req.into_body().collect().await?.to_bytes();

    let (status, json) = match (method, path_q.as_str()) {
        (Method::GET, "/version") => (StatusCode::OK, r#"{"meta":true,"version":"v1.19.34"}"#),
        (Method::GET, "/configs") => (
            StatusCode::OK,
            r#"{"mixed-port":7897,"allow-lan":false,"ipv6":true,"mode":"rule","log-level":"info","tun":{"enable":false,"device":"utun5","stack":"gVisor"}}"#,
        ),
        (Method::PATCH, "/configs") => (StatusCode::NO_CONTENT, ""),
        (Method::GET, "/proxies") => (
            StatusCode::OK,
            r#"{"proxies":{"GLOBAL":{"name":"GLOBAL","type":"Selector","now":"Proxy","all":["Proxy","DIRECT"],"history":[]},"Proxy":{"name":"Proxy","type":"Selector","now":"🇺🇸 US/West 01","all":["🇺🇸 US/West 01","2x专线-新加坡-1"],"history":[]},"🇺🇸 US/West 01":{"name":"🇺🇸 US/West 01","type":"VLESS","alive":true,"udp":true,"history":[{"time":"2026-01-01T00:00:00Z","delay":42}]},"2x专线-新加坡-1":{"name":"2x专线-新加坡-1","type":"Trojan","alive":true,"udp":true,"history":[{"time":"2026-01-01T00:00:00Z","delay":88}]}}}"#,
        ),
        (Method::PUT, p) if p.starts_with("/proxies/") => (StatusCode::NO_CONTENT, ""),
        (Method::GET, p) if p.starts_with("/group/") && p.contains("/delay") => (
            StatusCode::OK,
            r#"{"🇺🇸 US/West 01":42,"2x专线-新加坡-1":88}"#,
        ),
        (Method::GET, "/connections") => (
            StatusCode::OK,
            r#"{"downloadTotal":1024,"uploadTotal":512,"connections":null}"#,
        ),
        _ => (StatusCode::NOT_FOUND, r#"{"message":"not found"}"#),
    };

    Ok(Response::builder()
        .status(status)
        .header("content-type", "application/json")
        .body(Full::new(Bytes::from(json.to_string())))
        .unwrap())
}

async fn handle_raw_ws(mut stream: tokio::net::TcpStream, expected_secret: Option<String>) {
    use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
    let mut buf = vec![0u8; 4096];
    let n = stream.read(&mut buf).await.unwrap_or(0);
    let req_str = String::from_utf8_lossy(&buf[..n]);
    let first_line = req_str.lines().next().unwrap_or("");
    let path = first_line.split_whitespace().nth(1).unwrap_or("/");

    if let Some(sec) = expected_secret {
        let bearer_ok = req_str
            .lines()
            .any(|l| l.to_ascii_lowercase().starts_with("authorization:") && l.contains(&sec));
        let query_ok = path.contains(&format!("token={sec}"));
        if !bearer_ok && !query_ok {
            let _ = stream
                .write_all(b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\n\r\n")
                .await;
            return;
        }
    }

    let key = req_str
        .lines()
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            if k.eq_ignore_ascii_case("sec-websocket-key") {
                Some(v.trim().to_string())
            } else {
                None
            }
        })
        .unwrap_or_default();
    let accept = derive_accept_key(key.as_bytes());
    let resp = format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
    );
    let _ = stream.write_all(resp.as_bytes()).await;

    let ws = tokio_tungstenite::WebSocketStream::from_raw_socket(
        stream,
        tokio_tungstenite::tungstenite::protocol::Role::Server,
        None,
    )
    .await;
    let (mut sink, _) = ws.split();
    use futures::SinkExt;
    let payload = if path.starts_with("/memory") {
        // Put the counter beyond the first read to exercise buffer growth.
        format!(
            r#"{{"extra":"{}","inuse":12345678,"oslimit":0}}"#,
            "x".repeat(8192)
        )
    } else {
        r#"{"up":1200,"down":48000}"#.to_owned()
    };
    let _ = sink
        .send(tokio_tungstenite::tungstenite::Message::Text(
            payload.into(),
        ))
        .await;
    tokio::time::sleep(Duration::from_millis(50)).await;
}

#[tokio::test]
async fn mock_http_rest_ws_percent_encoding_and_401_discovery() {
    let (addr, recorded) = spawn_mock_http_server(Some("s3cr3t".to_string())).await;
    let base_url = format!("http://{addr}");

    let ep_no_secret = CoreEndpoint {
        id: "test".into(),
        name: "Mock".into(),
        transport: EndpointTransport::Http {
            base_url: base_url.clone(),
            tls_mode: TlsMode::SystemRoots,
        },
        secret: None,
        is_auto_discovered: false,
        is_verge_managed: false,
        allow_runtime_config_patch: Some(true),
    };

    // 401 should be classified as RequiresSecret, not Unreachable
    let state = probe_endpoint(&ep_no_secret, Duration::from_secs(2)).await;
    assert_eq!(state, EndpointDiscoveryState::RequiresSecret);

    let mut ep_with_secret = ep_no_secret.clone();
    ep_with_secret.secret = Some("s3cr3t".into());
    let ready_state = probe_endpoint(&ep_with_secret, Duration::from_secs(2)).await;
    assert!(matches!(ready_state, EndpointDiscoveryState::Ready { .. }));

    let backend = ExternalCoreBackend::new(ep_with_secret).unwrap();
    let ver = backend.get_version().await.unwrap();
    assert_eq!(ver.version, "v1.19.34");

    backend
        .patch_configs(CoreConfigPatch {
            mode: Some(RoutingMode::Global),
            ..Default::default()
        })
        .await
        .unwrap();

    let proxies = backend.get_proxies().await.unwrap();
    assert_eq!(proxies.groups[0].name, "Proxy");
    assert_eq!(proxies.nodes["🇺🇸 US/West 01"].delay, Some(42));

    // Verify percent-encoding of CJK, Emoji, spaces, and '/'
    backend
        .select_proxy("2x专线/组".into(), "🇺🇸 US/West 01".into())
        .await
        .unwrap();
    let delays = backend
        .test_group_delay(
            "2x专线/组".into(),
            "https://www.gstatic.com/generate_204".into(),
            3000,
        )
        .await
        .unwrap();
    assert_eq!(delays.get("🇺🇸 US/West 01"), Some(&42));

    // Connections with `connections: null` should parse as empty Vec
    let conns = backend.get_connections().await.unwrap();
    assert_eq!(conns.download_total, 1024);
    assert!(conns.connections.is_empty());

    // WebSocket /traffic stream
    let mut traffic = backend.subscribe_traffic();
    let sample = traffic.next().await.unwrap().unwrap();
    assert_eq!(sample.up, 1200);
    assert_eq!(sample.down, 48000);
    // The mock closes each socket after one frame. A second sample needs a new socket.
    let next = tokio::time::timeout(Duration::from_secs(3), traffic.next())
        .await
        .unwrap();
    assert_eq!(next.unwrap().unwrap().up, 1200);

    let mut memory = backend.subscribe_memory();
    let sample = tokio::time::timeout(Duration::from_secs(3), memory.next())
        .await
        .expect("memory WS timed out")
        .expect("memory stream ended")
        .expect("memory decode failed");
    assert_eq!(sample.inuse, 12345678);

    let paths = recorded.lock().unwrap().clone();
    assert!(paths
        .iter()
        .any(|p| p == "/proxies/2x%E4%B8%93%E7%BA%BF%2F%E7%BB%84"));
    assert!(paths
        .iter()
        .any(|p| p.starts_with("/group/2x%E4%B8%93%E7%BA%BF%2F%E7%BB%84/delay?")));
}

#[cfg(unix)]
#[tokio::test]
async fn mock_unix_socket_rest_and_ws() {
    use tokio_tungstenite::tungstenite::handshake::derive_accept_key;

    let dir = tempfile::tempdir().unwrap();
    let sock_path = dir.path().join("mihomo.sock");
    let listener = tokio::net::UnixListener::bind(&sock_path).unwrap();

    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                let req_str = String::from_utf8_lossy(&buf[..n]);
                if req_str.to_ascii_lowercase().contains("upgrade: websocket") {
                    let key = req_str
                        .lines()
                        .find_map(|l| {
                            let (k, v) = l.split_once(':')?;
                            k.eq_ignore_ascii_case("sec-websocket-key")
                                .then(|| v.trim().to_string())
                        })
                        .unwrap_or_default();
                    let accept = derive_accept_key(key.as_bytes());
                    let resp = format!(
                        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                    let ws = tokio_tungstenite::WebSocketStream::from_raw_socket(
                        stream,
                        tokio_tungstenite::tungstenite::protocol::Role::Server,
                        None,
                    )
                    .await;
                    let (mut sink, _) = ws.split();
                    use futures::SinkExt;
                    let _ = sink
                        .send(tokio_tungstenite::tungstenite::Message::Text(
                            r#"{"up":333,"down":777}"#.into(),
                        ))
                        .await;
                    tokio::time::sleep(Duration::from_millis(50)).await;
                } else {
                    let body = r#"{"meta":true,"version":"v1.19.34-uds"}"#;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                }
            });
        }
    });

    let ep = CoreEndpoint {
        id: "uds".into(),
        name: "UDS".into(),
        transport: EndpointTransport::UnixSocket { path: sock_path },
        secret: None,
        is_auto_discovered: true,
        is_verge_managed: true,
        allow_runtime_config_patch: None,
    };
    let client = MihomoClient::new(ep).unwrap();
    let ver = client.get_version().await.unwrap();
    assert_eq!(ver.version, "v1.19.34-uds");

    let mut traffic = client.subscribe_traffic();
    let sample = traffic.next().await.unwrap().unwrap();
    assert_eq!(sample.up, 333);
    assert_eq!(sample.down, 777);
}

#[tokio::test]
async fn mock_https_custom_ca_pem_rest() {
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
    use tokio_rustls::TlsAcceptor;

    let cert = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
    let pem = cert.cert.pem();
    let dir = tempfile::tempdir().unwrap();
    let pem_path = dir.path().join("ca.pem");
    std::fs::write(&pem_path, pem).unwrap();

    let cert_der: CertificateDer<'static> = cert.cert.der().clone();
    let key_der = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(cert.key_pair.serialize_der()));
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let server_cfg = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert_der], key_der)
        .unwrap();
    let acceptor = TlsAcceptor::from(Arc::new(server_cfg));

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        if let Ok((tcp, _)) = listener.accept().await {
            if let Ok(mut tls) = acceptor.accept(tcp).await {
                let mut buf = [0u8; 1024];
                let _ = tls.read(&mut buf).await;
                let body = r#"{"meta":true,"version":"v1.19.34-tls"}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = tls.write_all(resp.as_bytes()).await;
                let _ = tls.shutdown().await;
            }
        }
    });

    let ep = CoreEndpoint {
        id: "tls".into(),
        name: "HTTPS".into(),
        transport: EndpointTransport::Http {
            base_url: format!("https://localhost:{port}"),
            tls_mode: TlsMode::CustomCaPem { pem_path },
        },
        secret: None,
        is_auto_discovered: false,
        is_verge_managed: false,
        allow_runtime_config_patch: Some(true),
    };
    let client = MihomoClient::new(ep).unwrap();
    let ver = client.get_version().await.unwrap();
    assert_eq!(ver.version, "v1.19.34-tls");
}

#[tokio::test]
#[ignore = "requires a running local Clash Verge / Mihomo instance"]
async fn live_local_verge_mihomo_smoke() {
    let discovered = discover_local_endpoints(&[]).await;
    assert!(
        !discovered.is_empty(),
        "expected at least one local Mihomo endpoint"
    );
    let ready = discovered
        .into_iter()
        .find(|d| matches!(d.state, EndpointDiscoveryState::Ready { .. }))
        .expect("expected a Ready local endpoint");

    let backend = ExternalCoreBackend::new(ready.endpoint.clone()).unwrap();
    let version = backend.get_version().await.unwrap();
    let configs = backend.get_configs().await.unwrap();
    let proxies = backend.get_proxies().await.unwrap();
    let mut traffic = backend.subscribe_traffic();
    let sample = tokio::time::timeout(Duration::from_secs(3), traffic.next())
        .await
        .expect("traffic WS timed out")
        .expect("traffic stream ended")
        .expect("traffic decode failed");

    println!(
        "LIVE SMOKE OK: endpoint={} version={} mode={:?} groups={} up={} down={}",
        ready.endpoint.name,
        version.version,
        configs.mode,
        proxies.groups.len(),
        sample.up,
        sample.down
    );
    assert!(!version.version.is_empty());
    assert!(!proxies.groups.is_empty());
}
