//! Fetch adapter for the same Mihomo REST client used by the native hosts.
use http::Method;
use rclash_core::{
    models::{CoreEndpoint, EndpointTransport, TlsMode},
    CoreError,
};
use wasm_bindgen::prelude::*;

#[wasm_bindgen(inline_js = r#"
export async function requestController(url, method, token, body) {
    const abort = new AbortController();
    const timeout = setTimeout(() => abort.abort(), 15000);
    try {
        const headers = {};
        if (token) headers.Authorization = 'Bearer ' + token;
        if (body) headers['Content-Type'] = 'application/json';
        const response = await fetch(url, {
            method, headers, body: body || undefined, signal: abort.signal,
            cache: 'no-store', credentials: 'omit', redirect: 'error', referrerPolicy: 'no-referrer'
        });
        if (!response.ok) throw response.status;
        return await response.text();
    } finally {
        clearTimeout(timeout);
    }
}
"#)]
extern "C" {
    #[wasm_bindgen(catch, js_name = requestController)]
    async fn fetch(url: &str, method: &str, token: &str, body: &str) -> Result<JsValue, JsValue>;
}

pub struct MihomoTransport {
    endpoint: CoreEndpoint,
    base: String,
}

impl MihomoTransport {
    pub fn new(endpoint: CoreEndpoint) -> Result<Self, CoreError> {
        let EndpointTransport::Http {
            base_url,
            tls_mode: TlsMode::SystemRoots,
        } = &endpoint.transport
        else {
            return Err(CoreError::Unsupported("Browser transport".into()));
        };
        let base = url::Url::parse(base_url).map_err(|_| CoreError::Validation("URL".into()))?;
        if !matches!(base.scheme(), "http" | "https")
            || !base.has_host()
            || !base.username().is_empty()
            || base.password().is_some()
            || base.query().is_some()
            || base.fragment().is_some()
        {
            return Err(CoreError::Validation("URL".into()));
        }
        Ok(Self {
            endpoint,
            base: base.as_str().trim_end_matches('/').to_owned(),
        })
    }

    pub fn endpoint(&self) -> &CoreEndpoint {
        &self.endpoint
    }

    pub async fn request(
        &self,
        method: Method,
        path: &str,
        body: Option<Vec<u8>>,
    ) -> Result<Vec<u8>, CoreError> {
        let body = String::from_utf8(body.unwrap_or_default())
            .map_err(|_| CoreError::Serialization("UTF-8".into()))?;
        let result = fetch(
            &format!("{}{path}", self.base),
            method.as_str(),
            self.endpoint.secret.as_deref().unwrap_or_default(),
            &body,
        )
        .await
        .map_err(|e| match e.as_f64().map(|s| s as u16) {
            Some(401) => CoreError::Unauthorized,
            Some(status) => CoreError::HttpStatus {
                status,
                body: String::new(),
            },
            None => CoreError::Transport("Fetch".into()),
        })?;
        result
            .as_string()
            .map(String::into_bytes)
            .ok_or_else(|| CoreError::Serialization("Fetch".into()))
    }
}
