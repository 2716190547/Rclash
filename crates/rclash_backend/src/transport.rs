use bytes::Bytes;
use futures::stream::{BoxStream, StreamExt};
use http_body_util::{BodyExt, Full};
use hyper::body::Body;
use hyper::client::conn::http1::{self, SendRequest};
use hyper::{Method, Request, StatusCode};
use hyper_util::rt::TokioIo;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use rclash_core::models::{CoreEndpoint, EndpointTransport, TlsMode};
use rclash_core::CoreError;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, RootCertStore, SignatureScheme};
use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::sync::Mutex;
use tokio_rustls::TlsConnector;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::header::{AUTHORIZATION, HOST};
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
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

/// An `http://` or `https://` URL split into the parts a raw HTTP/1.1 client needs.
#[derive(Debug, Clone)]
pub(crate) struct HttpUrl {
    pub(crate) is_https: bool,
    pub(crate) host: String,
    pub(crate) port: u16,
    /// Origin-form request target. Always starts with `/` and never has a fragment.
    pub(crate) path_and_query: String,
}

impl HttpUrl {
    /// Returns a plain message so each caller can pick its own `CoreError` variant.
    pub(crate) fn parse(raw: &str) -> Result<Self, &'static str> {
        let parsed = url::Url::parse(raw.trim()).map_err(|_| "invalid URL")?;
        let is_https = match parsed.scheme() {
            "https" => true,
            "http" => false,
            _ => return Err("unsupported URL scheme (expected http:// or https://)"),
        };
        let host = parsed
            .host_str()
            .filter(|h| !h.is_empty())
            .ok_or("missing host in URL")?
            .trim_matches(['[', ']'])
            .to_owned();
        let port = parsed
            .port_or_known_default()
            .ok_or("invalid port in URL")?;
        let mut path_and_query = parsed.path().to_owned();
        if !path_and_query.starts_with('/') {
            path_and_query.insert(0, '/');
        }
        if let Some(q) = parsed.query() {
            path_and_query.push('?');
            path_and_query.push_str(q);
        }
        Ok(Self {
            is_https,
            host,
            port,
            path_and_query,
        })
    }

    /// `host:port` with IPv6 brackets, as required by `CONNECT`.
    pub(crate) fn authority(&self) -> String {
        if self.host.contains(':') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }

    /// `Host` header value. The default port is omitted, as browsers do.
    pub(crate) fn host_header(&self) -> String {
        match (self.is_https, self.port) {
            (true, 443) | (false, 80) if self.host.contains(':') => format!("[{}]", self.host),
            (true, 443) | (false, 80) => self.host.clone(),
            _ => self.authority(),
        }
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

fn tls_builder() -> Result<rustls::ConfigBuilder<ClientConfig, rustls::WantsVerifier>, CoreError> {
    ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(|e| CoreError::Transport(format!("tls protocol error: {e}")))
}

fn webpki_roots() -> RootCertStore {
    RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    }
}

/// Shared WebPKI client config. Building the root store once avoids rework on every HTTPS connection.
pub(crate) fn system_tls_config() -> Result<Arc<ClientConfig>, CoreError> {
    static CONFIG: OnceLock<Arc<ClientConfig>> = OnceLock::new();
    if let Some(cfg) = CONFIG.get() {
        return Ok(cfg.clone());
    }
    let mut cfg = tls_builder()?
        .with_root_certificates(webpki_roots())
        .with_no_client_auth();
    // Both MihomoTransport and subscription downloads speak HTTP/1.1 (or WS over HTTP/1.1).
    cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
    let cfg = Arc::new(cfg);
    Ok(CONFIG.get_or_init(|| cfg).clone())
}

fn build_tls_config(mode: &TlsMode) -> Result<Arc<ClientConfig>, CoreError> {
    let config = match mode {
        TlsMode::SystemRoots => return system_tls_config(),
        TlsMode::CustomCaPem { pem_path } => {
            let mut roots = webpki_roots();
            load_pem_certs(pem_path, &mut roots)?;
            tls_builder()?
                .with_root_certificates(roots)
                .with_no_client_auth()
        }
        TlsMode::InsecureLan => tls_builder()?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(InsecureServerVerifier))
            .with_no_client_auth(),
    };
    Ok(Arc::new(config))
}

fn load_pem_certs(path: &Path, roots: &mut RootCertStore) -> Result<(), CoreError> {
    let certs: Vec<CertificateDer<'static>> = CertificateDer::pem_file_iter(path)
        .map_err(|e| CoreError::Transport(format!("failed to open CA PEM: {e}")))?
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

const MAX_HTTP_POOL_SIZE: usize = 6;
const HTTP_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_ERROR_BYTES: usize = 4096;

async fn read_controller_body<BodyType: Body<Data = Bytes> + Unpin>(
    mut body: BodyType,
    status: StatusCode,
) -> Result<(Bytes, bool), BodyType::Error> {
    let limit = if status.is_success() {
        crate::subscription::MAX_FETCH_BYTES
    } else {
        MAX_ERROR_BYTES
    };
    if status.is_success() && body.size_hint().lower() > limit as u64 {
        return Ok((Bytes::new(), true));
    }
    let mut bytes = Vec::new();
    while let Some(frame) = body.frame().await {
        let Ok(data) = frame?.into_data() else {
            continue;
        };
        let remaining = limit - bytes.len();
        if data.len() > remaining {
            if status.is_success() {
                return Ok((Bytes::new(), true));
            }
            bytes.extend_from_slice(&data[..remaining]);
            return Ok((bytes.into(), true));
        }
        if bytes.is_empty() && body.is_end_stream() {
            return Ok((data, false));
        }
        bytes.extend_from_slice(&data);
    }
    Ok((bytes.into(), false))
}

/// Unified HTTP/HTTPS + WebSocket + UDS + Named Pipe Mihomo transport.
pub struct MihomoTransport {
    endpoint: CoreEndpoint,
    /// Parsed once for HTTP endpoints. `None` for Unix sockets and named pipes.
    http: Option<HttpUrl>,
    /// Controller base path without a trailing slash, e.g. `/api`. Empty for most endpoints.
    base_path: String,
    host_header: String,
    tls_config: Option<Arc<ClientConfig>>,
    pool: Mutex<Vec<SendRequest<Full<Bytes>>>>,
}

impl MihomoTransport {
    pub fn new(endpoint: CoreEndpoint) -> Result<Self, CoreError> {
        let (http, tls_config) = match &endpoint.transport {
            EndpointTransport::Http { base_url, tls_mode } => {
                let url = HttpUrl::parse(base_url).map_err(|msg| {
                    CoreError::Transport(format!("invalid controller URL ({msg}): {base_url}"))
                })?;
                let tls = url
                    .is_https
                    .then(|| build_tls_config(tls_mode))
                    .transpose()?;
                (Some(url), tls)
            }
            _ => (None, None),
        };
        let (base_path, host_header) = match &http {
            Some(url) => (
                url.path_and_query.trim_end_matches('/').to_owned(),
                url.host_header(),
            ),
            None => (String::new(), "localhost".to_owned()),
        };
        Ok(Self {
            endpoint,
            http,
            base_path,
            host_header,
            tls_config,
            pool: Mutex::new(Vec::new()),
        })
    }

    pub fn endpoint(&self) -> &CoreEndpoint {
        &self.endpoint
    }

    /// Drops idle keep-alive HTTP connections without blocking when a request holds the lock.
    pub fn clear_idle_pool(&self) {
        if let Ok(mut pool) = self.pool.try_lock() {
            pool.clear();
            pool.shrink_to_fit();
        }
    }

    pub async fn connect_stream(&self) -> Result<MihomoStream, CoreError> {
        if let Some(url) = &self.http {
            let tcp = TcpStream::connect((url.host.as_str(), url.port))
                .await
                .map_err(|e| CoreError::Transport(format!("tcp connect failed: {e}")))?;
            let Some(tls_cfg) = self.tls_config.clone() else {
                return Ok(Box::new(tcp));
            };
            let server_name = ServerName::try_from(url.host.clone()).map_err(|_| {
                CoreError::Transport(format!("invalid TLS server name: {}", url.host))
            })?;
            let tls_stream = TlsConnector::from(tls_cfg)
                .connect(server_name, tcp)
                .await
                .map_err(|e| CoreError::Transport(format!("tls handshake failed: {e}")))?;
            return Ok(Box::new(tls_stream));
        }
        match &self.endpoint.transport {
            EndpointTransport::Http { .. } => unreachable!("HTTP endpoints are parsed in new()"),
            EndpointTransport::UnixSocket { path } => {
                #[cfg(unix)]
                {
                    let stream = tokio::net::UnixStream::connect(path).await.map_err(|e| {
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

        let stream = tokio::time::timeout(HTTP_REQUEST_TIMEOUT, self.connect_stream())
            .await
            .map_err(|_| CoreError::Transport("http connect timed out".into()))??;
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
        let uri_path = format!("{}{path_and_query}", self.base_path);
        let secret = self.endpoint.secret.as_deref().filter(|s| !s.is_empty());

        let body = body.map(Bytes::from);
        let idempotent = matches!(method, Method::GET | Method::HEAD);

        for attempt in 0..2 {
            let mut sender = tokio::time::timeout(HTTP_REQUEST_TIMEOUT, self.take_sender())
                .await
                .map_err(|_| CoreError::Transport("http connect timed out".into()))??;
            let mut builder = Request::builder()
                .method(method.clone())
                .uri(&uri_path)
                .header(HOST, &self.host_header);

            if let Some(sec) = secret {
                builder = builder.header(AUTHORIZATION, format!("Bearer {sec}"));
            }
            if body.is_some() {
                builder = builder.header("content-type", "application/json");
            }

            let req_body = Full::new(body.clone().unwrap_or_default());
            let req = builder
                .body(req_body)
                .map_err(|e| CoreError::Transport(format!("failed to build request: {e}")))?;

            let response_res = tokio::time::timeout(HTTP_REQUEST_TIMEOUT, async {
                let resp = sender.send_request(req).await?;
                let status = resp.status();
                let (bytes, truncated) = read_controller_body(resp.into_body(), status).await?;
                Ok::<_, hyper::Error>((status, bytes, truncated))
            })
            .await
            .map_err(|_| CoreError::Transport("http request timed out".into()))?;

            match response_res {
                Ok((status, bytes, truncated)) => {
                    if truncated && status.is_success() {
                        return Err(CoreError::Validation(format!(
                            "Controller response exceeds size limit ({} bytes)",
                            crate::subscription::MAX_FETCH_BYTES
                        )));
                    }
                    if !truncated {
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
                Err(err) if attempt == 0 && (idempotent || err.is_closed()) => {
                    continue;
                }
                Err(err) => {
                    return Err(CoreError::Transport(format!("http request failed: {err}")));
                }
            }
        }

        Err(CoreError::Transport(
            "http request failed after retry".into(),
        ))
    }

    pub async fn connect_ws(
        &self,
        path_and_query: &str,
    ) -> Result<BoxStream<'static, Result<Bytes, CoreError>>, CoreError> {
        let stream = tokio::time::timeout(HTTP_REQUEST_TIMEOUT, self.connect_stream())
            .await
            .map_err(|_| CoreError::Transport("ws connect timed out".into()))??;
        let scheme = if self.tls_config.is_some() {
            "wss"
        } else {
            "ws"
        };
        let mut ws_url = format!(
            "{scheme}://{}{}{path_and_query}",
            self.host_header, self.base_path
        );
        append_token_query(&mut ws_url, self.endpoint.secret.as_deref());

        let mut req = ws_url
            .into_client_request()
            .map_err(|e| CoreError::Transport(format!("invalid ws request: {e}")))?;
        if let Some(sec) = self.endpoint.secret.as_deref().filter(|s| !s.is_empty()) {
            let val = format!("Bearer {sec}")
                .parse()
                .map_err(|e| CoreError::Transport(format!("invalid auth header: {e}")))?;
            req.headers_mut().insert(AUTHORIZATION, val);
        }

        // Tungstenite reserves 128 KiB per reader by default. Dashboard counters
        // are tiny, and the buffer can still grow to handle a larger frame.
        let config = matches!(path_and_query, "/traffic" | "/memory")
            .then(|| WebSocketConfig::default().read_buffer_size(4 * 1024));
        let (ws_stream, _resp) = tokio::time::timeout(
            HTTP_REQUEST_TIMEOUT,
            tokio_tungstenite::client_async_with_config(req, stream, config),
        )
        .await
        .map_err(|_| CoreError::Transport("ws handshake timed out".into()))?
        .map_err(|e| match e {
            tokio_tungstenite::tungstenite::Error::Http(resp)
                if resp.status() == StatusCode::UNAUTHORIZED =>
            {
                CoreError::Unauthorized
            }
            tokio_tungstenite::tungstenite::Error::Http(resp)
                if resp.status().is_client_error() =>
            {
                CoreError::HttpStatus {
                    status: resp.status().as_u16(),
                    body: String::new(),
                }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn controller_response_bounds_streams_without_content_length() {
        use http_body_util::StreamBody;
        use hyper::body::Frame;
        let chunks = |extra: &'static [u8]| {
            StreamBody::new(futures::stream::iter([
                Ok::<_, std::convert::Infallible>(Frame::data(Bytes::from_static(b"a"))),
                Ok(Frame::data(Bytes::from_static(extra))),
            ]))
        };
        let normal = read_controller_body(chunks(b"bc"), StatusCode::OK)
            .await
            .unwrap();
        assert_eq!(normal, (Bytes::from_static(b"abc"), false));
        let exact =
            read_controller_body(chunks(&[0; MAX_ERROR_BYTES - 1]), StatusCode::BAD_REQUEST)
                .await
                .unwrap();
        assert!(!exact.1);
        let (prefix, truncated) =
            read_controller_body(chunks(&[0; MAX_ERROR_BYTES]), StatusCode::BAD_REQUEST)
                .await
                .unwrap();
        assert!(truncated);
        assert_eq!(prefix.len(), MAX_ERROR_BYTES);
        assert_eq!(prefix[0], b'a');
    }

    #[test]
    fn url_authority_ends_at_path_query_or_fragment() {
        let parts = |raw| {
            let u = HttpUrl::parse(raw).unwrap();
            (u.host_header(), u.authority(), u.path_and_query)
        };
        let query = parts("https://sub.example.com?token=abc#x");
        assert_eq!(
            query,
            (
                "sub.example.com".into(),
                "sub.example.com:443".into(),
                "/?token=abc".into()
            )
        );
        assert_eq!(parts("http://h:8080#frag").2, "/");
        assert_eq!(parts("http://[::1]:9090/api/").0, "[::1]:9090");
        assert_eq!(parts(" https://[::1]/s?a=1 ").1, "[::1]:443");
        assert!(HttpUrl::parse("ftp://h").is_err());
        assert!(HttpUrl::parse("http://:80/").is_err());
        assert!(HttpUrl::parse("http://h:x/").is_err());
    }
}
