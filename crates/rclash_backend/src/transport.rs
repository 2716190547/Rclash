use bytes::Bytes;
use futures::stream::{BoxStream, StreamExt};
use http_body_util::{BodyExt, Full};
use hyper::client::conn::http1::{self, SendRequest};
use hyper::{Method, Request, StatusCode};
use hyper_util::rt::TokioIo;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use rclash_core::models::{CoreEndpoint, EndpointTransport, TlsMode};
use rclash_core::CoreError;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, RootCertStore, SignatureScheme};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::Arc;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::sync::Mutex;
use tokio_rustls::TlsConnector;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::header::{AUTHORIZATION, HOST};
use tokio_tungstenite::tungstenite::Message;

pub trait AsyncIo: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> AsyncIo for T {}

pub type MihomoStream = Box<dyn AsyncIo>;

#[derive(Debug)]
struct InsecureServerVerifier;

impl ServerCertVerifier for InsecureServerVerifier {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![
            SignatureScheme::RSA_PKCS1_SHA256,
            SignatureScheme::RSA_PKCS1_SHA384,
            SignatureScheme::RSA_PKCS1_SHA512,
            SignatureScheme::ECDSA_NISTP256_SHA256,
            SignatureScheme::ECDSA_NISTP384_SHA384,
            SignatureScheme::RSA_PSS_SHA256,
            SignatureScheme::RSA_PSS_SHA384,
            SignatureScheme::RSA_PSS_SHA512,
            SignatureScheme::ED25519,
        ]
    }
}

#[derive(Debug, Clone)]
struct ParsedHttpUrl {
    is_https: bool,
    host: String,
    port: u16,
    base_path: String,
}

impl ParsedHttpUrl {
    fn parse(raw: &str) -> Result<Self, CoreError> {
        let trimmed = raw.trim().trim_end_matches('/');
        let (is_https, rest) = if let Some(r) = trimmed.strip_prefix("https://") {
            (true, r)
        } else if let Some(r) = trimmed.strip_prefix("http://") {
            (false, r)
        } else {
            return Err(CoreError::Transport(format!(
                "invalid controller URL scheme: {raw}"
            )));
        };

        let (authority, base_path) = match rest.split_once('/') {
            Some((auth, path)) => (auth, format!("/{}", path.trim_end_matches('/'))),
            None => (rest, String::new()),
        };

        let default_port = if is_https { 443 } else { 80 };
        let (host, port) = if let Some(bracket_rest) = authority.strip_prefix('[') {
            let (h, after) = bracket_rest
                .split_once(']')
                .ok_or_else(|| CoreError::Transport(format!("invalid IPv6 host: {raw}")))?;
            let p = if let Some(port_str) = after.strip_prefix(':') {
                port_str
                    .parse::<u16>()
                    .map_err(|_| CoreError::Transport(format!("invalid port in URL: {raw}")))?
            } else {
                default_port
            };
            (h.to_string(), p)
        } else if let Some((h, port_str)) = authority.rsplit_once(':') {
            let p = port_str
                .parse::<u16>()
                .map_err(|_| CoreError::Transport(format!("invalid port in URL: {raw}")))?;
            (h.to_string(), p)
        } else {
            (authority.to_string(), default_port)
        };

        if host.is_empty() {
            return Err(CoreError::Transport(format!("missing host in URL: {raw}")));
        }

        Ok(Self {
            is_https,
            host,
            port,
            base_path,
        })
    }

    fn host_header(&self) -> String {
        if self.host.contains(':') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }

    fn ws_url(&self, path_and_query: &str, secret: Option<&str>) -> String {
        let scheme = if self.is_https { "wss" } else { "ws" };
        let mut full = format!(
            "{scheme}://{}{}{}",
            self.host_header(),
            self.base_path,
            path_and_query
        );
        append_token_query(&mut full, secret);
        full
    }
}

fn append_token_query(url: &mut String, secret: Option<&str>) {
    if let Some(sec) = secret.filter(|s| !s.is_empty()) {
        let encoded = utf8_percent_encode(sec, NON_ALPHANUMERIC).to_string();
        if url.contains('?') {
            url.push_str("&token=");
        } else {
            url.push_str("?token=");
        }
        url.push_str(&encoded);
    }
}

fn build_tls_config(mode: &TlsMode) -> Result<Arc<ClientConfig>, CoreError> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let builder = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| CoreError::Transport(format!("tls protocol error: {e}")))?;

    let config = match mode {
        TlsMode::SystemRoots => {
            let mut roots = RootCertStore::empty();
            roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
            builder.with_root_certificates(roots).with_no_client_auth()
        }
        TlsMode::CustomCaPem { pem_path } => {
            let mut roots = RootCertStore::empty();
            roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
            load_pem_certs(pem_path, &mut roots)?;
            builder.with_root_certificates(roots).with_no_client_auth()
        }
        TlsMode::InsecureLan => builder
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(InsecureServerVerifier))
            .with_no_client_auth(),
    };

    Ok(Arc::new(config))
}

fn load_pem_certs(path: &Path, roots: &mut RootCertStore) -> Result<(), CoreError> {
    let file = File::open(path)?;
    let mut reader = BufReader::new(file);
    let certs: Vec<CertificateDer<'static>> = rustls_pemfile::certs(&mut reader)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| CoreError::Transport(format!("failed to parse CA PEM: {e}")))?;
    if certs.is_empty() {
        return Err(CoreError::Transport(format!(
            "no certificates found in PEM file: {}",
            path.display()
        )));
    }
    for cert in certs {
        roots
            .add(cert)
            .map_err(|e| CoreError::Transport(format!("invalid CA certificate: {e}")))?;
    }
    Ok(())
}

const MAX_HTTP_POOL_SIZE: usize = 24;

/// Unified HTTP/HTTPS + WebSocket + UDS + Named Pipe Mihomo transport.
pub struct MihomoTransport {
    endpoint: CoreEndpoint,
    tls_config: Option<Arc<ClientConfig>>,
    pool: Mutex<Vec<SendRequest<Full<Bytes>>>>,
}

impl MihomoTransport {
    pub fn new(endpoint: CoreEndpoint) -> Result<Self, CoreError> {
        let tls_config = match &endpoint.transport {
            EndpointTransport::Http { base_url, tls_mode } => {
                let parsed = ParsedHttpUrl::parse(base_url)?;
                if parsed.is_https {
                    Some(build_tls_config(tls_mode)?)
                } else {
                    None
                }
            }
            _ => None,
        };
        Ok(Self {
            endpoint,
            tls_config,
            pool: Mutex::new(Vec::new()),
        })
    }

    pub fn endpoint(&self) -> &CoreEndpoint {
        &self.endpoint
    }

    fn host_header(&self) -> Result<String, CoreError> {
        match &self.endpoint.transport {
            EndpointTransport::Http { base_url, .. } => {
                Ok(ParsedHttpUrl::parse(base_url)?.host_header())
            }
            EndpointTransport::UnixSocket { .. } | EndpointTransport::NamedPipe { .. } => {
                Ok("localhost".to_string())
            }
        }
    }

    fn full_http_path(&self, path_and_query: &str) -> Result<String, CoreError> {
        match &self.endpoint.transport {
            EndpointTransport::Http { base_url, .. } => {
                let parsed = ParsedHttpUrl::parse(base_url)?;
                if parsed.base_path.is_empty() {
                    Ok(path_and_query.to_string())
                } else {
                    Ok(format!("{}{}", parsed.base_path, path_and_query))
                }
            }
            _ => Ok(path_and_query.to_string()),
        }
    }

    pub async fn connect_stream(&self) -> Result<MihomoStream, CoreError> {
        match &self.endpoint.transport {
            EndpointTransport::Http { base_url, .. } => {
                let parsed = ParsedHttpUrl::parse(base_url)?;
                let tcp = TcpStream::connect((parsed.host.as_str(), parsed.port))
                    .await
                    .map_err(|e| CoreError::Transport(format!("tcp connect failed: {e}")))?;
                if parsed.is_https {
                    let tls_cfg = self
                        .tls_config
                        .clone()
                        .ok_or_else(|| CoreError::Transport("missing TLS config".into()))?;
                    let connector = TlsConnector::from(tls_cfg);
                    let server_name = ServerName::try_from(parsed.host.clone()).map_err(|_| {
                        CoreError::Transport(format!("invalid TLS server name: {}", parsed.host))
                    })?;
                    let tls_stream = connector
                        .connect(server_name, tcp)
                        .await
                        .map_err(|e| CoreError::Transport(format!("tls handshake failed: {e}")))?;
                    Ok(Box::new(tls_stream))
                } else {
                    Ok(Box::new(tcp))
                }
            }
            EndpointTransport::UnixSocket { path } => {
                #[cfg(unix)]
                {
                    let stream = tokio::net::UnixStream::connect(path)
                        .await
                        .map_err(|e| {
                            CoreError::Transport(format!(
                                "unix socket connect failed ({}): {e}",
                                path.display()
                            ))
                        })?;
                    Ok(Box::new(stream))
                }
                #[cfg(not(unix))]
                {
                    let _ = path;
                    Err(CoreError::Unsupported(
                        "unix domain sockets are not supported on this OS".into(),
                    ))
                }
            }
            EndpointTransport::NamedPipe { path } => {
                #[cfg(windows)]
                {
                    use tokio::net::windows::named_pipe::ClientOptions;
                    let pipe_path = path.clone();
                    let client = crate::retry::retry_on_pipe_busy(|| async {
                        ClientOptions::new().open(&pipe_path)
                    })
                    .await
                    .map_err(|e| {
                        CoreError::Transport(format!("named pipe connect failed ({path}): {e}"))
                    })?;
                    Ok(Box::new(client))
                }
                #[cfg(not(windows))]
                {
                    let _ = path;
                    Err(CoreError::Unsupported(
                        "windows named pipes are only supported on Windows".into(),
                    ))
                }
            }
        }
    }

    async fn take_sender(&self) -> Result<SendRequest<Full<Bytes>>, CoreError> {
        loop {
            let candidate = {
                let mut pool = self.pool.lock().await;
                pool.pop()
            };
            let Some(mut sender) = candidate else {
                break;
            };
            if sender.ready().await.is_ok() {
                return Ok(sender);
            }
        }

        let stream = self.connect_stream().await?;
        let io = TokioIo::new(stream);
        let (mut sender, conn) = http1::handshake(io)
            .await
            .map_err(|e| CoreError::Transport(format!("http1 handshake failed: {e}")))?;

        tokio::spawn(async move {
            let _ = conn.await;
        });

        sender
            .ready()
            .await
            .map_err(|e| CoreError::Transport(format!("http1 sender not ready: {e}")))?;
        Ok(sender)
    }

    pub async fn request(
        &self,
        method: Method,
        path_and_query: &str,
        body: Option<Vec<u8>>,
    ) -> Result<Bytes, CoreError> {
        let host = self.host_header()?;
        let uri_path = self.full_http_path(path_and_query)?;
        let secret = self.endpoint.secret.clone();

        for attempt in 0..2 {
            let mut sender = self.take_sender().await?;
            let mut builder = Request::builder()
                .method(method.clone())
                .uri(&uri_path)
                .header(HOST, &host);

            if let Some(sec) = secret.as_deref().filter(|s| !s.is_empty()) {
                builder = builder.header(AUTHORIZATION, format!("Bearer {sec}"));
            }
            if body.is_some() {
                builder = builder.header("content-type", "application/json");
            }

            let req_body = Full::new(Bytes::from(body.clone().unwrap_or_default()));
            let req = builder
                .body(req_body)
                .map_err(|e| CoreError::Transport(format!("failed to build request: {e}")))?;

            match sender.send_request(req).await {
                Ok(resp) => {
                    let status = resp.status();
                    let bytes = resp
                        .into_body()
                        .collect()
                        .await
                        .map_err(|e| CoreError::Transport(format!("failed reading body: {e}")))?
                        .to_bytes();

                    {
                        let mut pool = self.pool.lock().await;
                        if pool.len() < MAX_HTTP_POOL_SIZE {
                            pool.push(sender);
                        }
                    }

                    if status == StatusCode::UNAUTHORIZED {
                        return Err(CoreError::Unauthorized);
                    }
                    if !status.is_success() {
                        return Err(CoreError::HttpStatus {
                            status: status.as_u16(),
                            body: String::from_utf8_lossy(&bytes).into_owned(),
                        });
                    }
                    return Ok(bytes);
                }
                Err(err) if attempt == 0 => {
                    let _ = err;
                    continue;
                }
                Err(err) => {
                    return Err(CoreError::Transport(format!("http request failed: {err}")));
                }
            }
        }

        Err(CoreError::Transport("http request failed after retry".into()))
    }

    pub async fn connect_ws(
        &self,
        path_and_query: &str,
    ) -> Result<BoxStream<'static, Result<Bytes, CoreError>>, CoreError> {
        let stream = self.connect_stream().await?;
        let ws_url = match &self.endpoint.transport {
            EndpointTransport::Http { base_url, .. } => {
                let parsed = ParsedHttpUrl::parse(base_url)?;
                parsed.ws_url(path_and_query, self.endpoint.secret.as_deref())
            }
            EndpointTransport::UnixSocket { .. } | EndpointTransport::NamedPipe { .. } => {
                let mut u = format!("ws://localhost{path_and_query}");
                append_token_query(&mut u, self.endpoint.secret.as_deref());
                u
            }
        };

        let mut req = ws_url
            .into_client_request()
            .map_err(|e| CoreError::Transport(format!("invalid ws request: {e}")))?;
        if let Some(sec) = self.endpoint.secret.as_deref().filter(|s| !s.is_empty()) {
            let val = format!("Bearer {sec}")
                .parse()
                .map_err(|e| CoreError::Transport(format!("invalid auth header: {e}")))?;
            req.headers_mut().insert(AUTHORIZATION, val);
        }

        let (ws_stream, _resp) = tokio_tungstenite::client_async(req, stream)
            .await
            .map_err(|e| match e {
                tokio_tungstenite::tungstenite::Error::Http(resp)
                    if resp.status() == StatusCode::UNAUTHORIZED =>
                {
                    CoreError::Unauthorized
                }
                tokio_tungstenite::tungstenite::Error::Http(resp) if resp.status().is_client_error() => {
                    CoreError::HttpStatus { status: resp.status().as_u16(), body: String::new() }
                }
                other => CoreError::Transport(format!("ws handshake failed: {other}")),
            })?;

        let stream = ws_stream.filter_map(|msg| async move {
            match msg {
                Ok(Message::Text(text)) => Some(Ok(text.into())),
                Ok(Message::Binary(bin)) => Some(Ok(bin)),
                Ok(Message::Ping(_)) | Ok(Message::Pong(_)) | Ok(Message::Frame(_)) => None,
                Ok(Message::Close(_)) => None,
                Err(e) => Some(Err(CoreError::Transport(format!("ws stream error: {e}")))),
            }
        });
        Ok(Box::pin(stream))
    }
}
