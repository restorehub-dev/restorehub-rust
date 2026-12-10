use std::time::Duration;

use reqwest::{header, Method};
use serde::{de::DeserializeOwned, Serialize};

use crate::error::{ApiError, Error, Result};

/// Production API origin.
pub const DEFAULT_BASE_URL: &str = "https://api.restorehub.net";

/// Restore Hub API client. Cheap to clone; share one per process.
#[derive(Debug, Clone)]
pub struct Client {
    http: reqwest::Client,
    base_url: String,
    api_key: Option<String>,
    max_retries: u32,
}

/// Builder for [`Client`].
#[derive(Debug)]
pub struct ClientBuilder {
    api_key: Option<String>,
    base_url: String,
    timeout: Duration,
    max_retries: u32,
    http: Option<reqwest::Client>,
}

impl ClientBuilder {
    /// Set the `rh_...` API key. Public endpoints work without one.
    pub fn api_key(mut self, key: impl Into<String>) -> Self {
        self.api_key = Some(key.into());
        self
    }
    /// Override the API origin.
    pub fn base_url(mut self, url: impl Into<String>) -> Self {
        self.base_url = url.into().trim_end_matches('/').to_string();
        self
    }
    /// Request timeout (default 30s). Ignored when [`Self::http_client`] is set.
    pub fn timeout(mut self, t: Duration) -> Self {
        self.timeout = t;
        self
    }
    /// Retries (default 2). 429 is retried on every method; 5xx and network errors on GET only.
    pub fn max_retries(mut self, n: u32) -> Self {
        self.max_retries = n;
        self
    }
    /// Use a preconfigured reqwest client.
    pub fn http_client(mut self, c: reqwest::Client) -> Self {
        self.http = Some(c);
        self
    }
    /// Build the client.
    pub fn build(self) -> Result<Client> {
        let http = match self.http {
            Some(h) => h,
            None => reqwest::Client::builder()
                .timeout(self.timeout)
                .user_agent(concat!("restorehub-rust/", env!("CARGO_PKG_VERSION")))
                .build()?,
        };
        Ok(Client {
            http,
            base_url: self.base_url,
            api_key: self.api_key,
            max_retries: self.max_retries,
        })
    }
}

pub(crate) enum Body {
    None,
    Json(Vec<u8>),
    Multipart {
        field: &'static str,
        bytes: Vec<u8>,
        filename: String,
        fields: Vec<(&'static str, String)>,
    },
}

impl Body {
    pub(crate) fn json<B: Serialize + ?Sized>(b: &B) -> Result<Self> {
        Ok(Body::Json(serde_json::to_vec(b)?))
    }
}

/// Percent-encode one path segment.
pub(crate) fn enc(s: &str) -> String {
    urlencoding::encode(s).into_owned()
}

impl Client {
    /// Client with an API key and default settings.
    pub fn new(api_key: impl Into<String>) -> Result<Self> {
        Self::builder().api_key(api_key).build()
    }

    /// Start a [`ClientBuilder`].
    pub fn builder() -> ClientBuilder {
        ClientBuilder {
            api_key: None,
            base_url: DEFAULT_BASE_URL.to_string(),
            timeout: Duration::from_secs(30),
            max_retries: 2,
            http: None,
        }
    }

    pub(crate) async fn send<T: DeserializeOwned, Q: Serialize + ?Sized>(
        &self,
        method: Method,
        path: &str,
        query: Option<&Q>,
        body: Body,
    ) -> Result<T> {
        let url = format!("{}{}", self.base_url, path);
        let mut attempt = 0;
        loop {
            let mut req = self
                .http
                .request(method.clone(), &url)
                .header(header::ACCEPT, "application/json");
            if let Some(k) = &self.api_key {
                req = req.bearer_auth(k);
            }
            if let Some(q) = query {
                req = req.query(q);
            }
            req = match &body {
                Body::None => req,
                Body::Json(b) => req
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(b.clone()),
                Body::Multipart {
                    field,
                    bytes,
                    filename,
                    fields,
                } => {
                    let mut form = reqwest::multipart::Form::new().part(
                        *field,
                        reqwest::multipart::Part::bytes(bytes.clone()).file_name(filename.clone()),
                    );
                    for (k, v) in fields {
                        form = form.text(*k, v.clone());
                    }
                    req.multipart(form)
                }
            };
            let err = match req.send().await {
                Ok(resp) => {
                    let status = resp.status();
                    let headers = resp.headers().clone();
                    let text = resp.text().await?;
                    if status.as_u16() < 400 {
                        let text = if text.trim().is_empty() {
                            "null"
                        } else {
                            &text
                        };
                        return Ok(serde_json::from_str(text)?);
                    }
                    Error::from_api(ApiError::from_response(status.as_u16(), &headers, text))
                }
                Err(e) => Error::Http(e),
            };
            if attempt >= self.max_retries || !should_retry(&method, &err) {
                return Err(err);
            }
            tokio::time::sleep(backoff(attempt, &err)).await;
            attempt += 1;
        }
    }
}

pub(crate) fn should_retry(method: &Method, err: &Error) -> bool {
    match err.status() {
        Some(429) => true,
        // Writes are not idempotent: only GETs are retried on 5xx / network errors.
        Some(s) => *method == Method::GET && matches!(s, 500 | 502 | 503 | 504),
        None => *method == Method::GET && matches!(err, Error::Http(_)),
    }
}

pub(crate) fn backoff(attempt: u32, err: &Error) -> Duration {
    if let Some(d) = err.retry_after() {
        return d.min(Duration::from_secs(60));
    }
    let base = Duration::from_millis(500)
        .saturating_mul(1 << attempt.min(5))
        .min(Duration::from_secs(8));
    base.mul_f64(0.75 + rand::random::<f64>() / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn api(status: u16, body: &str, retry_after: Option<&str>) -> Error {
        let mut h = header::HeaderMap::new();
        if let Some(r) = retry_after {
            h.insert(header::RETRY_AFTER, r.parse().unwrap());
        }
        Error::from_api(ApiError::from_response(status, &h, body.to_string()))
    }

    #[test]
    fn retry_policy() {
        assert!(should_retry(&Method::POST, &api(429, "{}", None)));
        assert!(!should_retry(&Method::POST, &api(502, "{}", None)));
        assert!(should_retry(&Method::GET, &api(502, "{}", None)));
        assert!(!should_retry(&Method::GET, &api(404, "{}", None)));
    }

    #[test]
    fn backoff_honors_retry_after() {
        assert_eq!(
            backoff(0, &api(429, r#"{"retryAfter":7}"#, Some("3"))),
            Duration::from_secs(7)
        );
        assert_eq!(
            backoff(0, &api(429, "{}", Some("3"))),
            Duration::from_secs(3)
        );
        assert!(backoff(0, &api(503, "{}", None)) <= Duration::from_millis(625));
    }
}
