//! Verify `X-RestoreHub-Signature` on widget webhook deliveries.
//!
//! Header: `t=<unix seconds>,v1=<hex HMAC-SHA256(secret, "<t>." + raw_body)>`.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use hmac::{Hmac, Mac};
use sha2::Sha256;

/// Signature header name.
pub const SIGNATURE_HEADER: &str = "X-RestoreHub-Signature";
/// Event type header name.
pub const EVENT_HEADER: &str = "X-RestoreHub-Event";
/// Delivery id header name.
pub const DELIVERY_HEADER: &str = "X-RestoreHub-Delivery";
/// Default maximum signature age.
pub const DEFAULT_TOLERANCE: Duration = Duration::from_secs(300);

/// Why a signature was rejected.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WebhookError {
    /// Header missing or unparsable.
    #[error("malformed signature header")]
    Malformed,
    /// Timestamp too old or in the future.
    #[error("signature timestamp outside tolerance")]
    Expired,
    /// No `v1` value matched.
    #[error("signature mismatch")]
    Mismatch,
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn mac(secret: &str, ts: &str, payload: &[u8]) -> Hmac<Sha256> {
    let mut m =
        Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("HMAC accepts any key length");
    m.update(ts.as_bytes());
    m.update(b".");
    m.update(payload);
    m
}

/// Build a header value for `payload` (handy in tests).
pub fn sign(payload: &[u8], secret: &str, timestamp: i64) -> String {
    let ts = timestamp.to_string();
    format!(
        "t={ts},v1={}",
        hex::encode(mac(secret, &ts, payload).finalize().into_bytes())
    )
}

/// Verify `header` against the **raw** request body. A zero tolerance disables the age check.
pub fn verify(
    payload: &[u8],
    header: &str,
    secret: &str,
    tolerance: Duration,
) -> Result<(), WebhookError> {
    verify_at(payload, header, secret, tolerance, now())
}

/// [`verify`] with an explicit current time (unix seconds).
pub fn verify_at(
    payload: &[u8],
    header: &str,
    secret: &str,
    tolerance: Duration,
    now: i64,
) -> Result<(), WebhookError> {
    let mut ts = None;
    let mut sigs = Vec::new();
    for part in header.split(',') {
        match part.trim().split_once('=') {
            Some(("t", v)) => ts = Some(v),
            Some(("v1", v)) => sigs.push(v),
            _ => {}
        }
    }
    let ts = ts.ok_or(WebhookError::Malformed)?;
    let t: i64 = ts.parse().map_err(|_| WebhookError::Malformed)?;
    if sigs.is_empty() {
        return Err(WebhookError::Malformed);
    }
    if !tolerance.is_zero() && now.abs_diff(t) > tolerance.as_secs() {
        return Err(WebhookError::Expired);
    }
    for s in sigs {
        if let Ok(bytes) = hex::decode(s) {
            if mac(secret, ts, payload).verify_slice(&bytes).is_ok() {
                return Ok(());
            }
        }
    }
    Err(WebhookError::Mismatch)
}

#[cfg(feature = "axum")]
mod axum_ext {
    use axum::body::Bytes;
    use axum::extract::{FromRef, FromRequest, Request};
    use axum::http::StatusCode;

    use super::{verify, DEFAULT_TOLERANCE, SIGNATURE_HEADER};

    /// The webhook secret, provided through axum state (`FromRef`).
    #[derive(Debug, Clone)]
    pub struct WebhookSecret(pub String);

    /// Extractor that yields the raw body only when the signature verifies; otherwise 400.
    ///
    /// ```ignore
    /// async fn hook(VerifiedWebhook(body): VerifiedWebhook) { /* serde_json::from_slice(&body) */ }
    /// let app = Router::new().route("/hook", post(hook)).with_state(WebhookSecret("whsec_...".into()));
    /// ```
    #[derive(Debug, Clone)]
    pub struct VerifiedWebhook(pub Bytes);

    impl<S> FromRequest<S> for VerifiedWebhook
    where
        S: Send + Sync,
        WebhookSecret: FromRef<S>,
    {
        type Rejection = (StatusCode, &'static str);

        async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
            let secret = WebhookSecret::from_ref(state);
            let header = req
                .headers()
                .get(SIGNATURE_HEADER)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_string();
            let body = Bytes::from_request(req, state)
                .await
                .map_err(|_| (StatusCode::BAD_REQUEST, "unreadable body"))?;
            verify(&body, &header, &secret.0, DEFAULT_TOLERANCE)
                .map_err(|_| (StatusCode::BAD_REQUEST, "invalid signature"))?;
            Ok(VerifiedWebhook(body))
        }
    }
}

#[cfg(feature = "axum")]
pub use axum_ext::{VerifiedWebhook, WebhookSecret};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_failures() {
        let body = br#"{"type":"member.verified"}"#;
        let h = sign(body, "whsec_x", 1_700_000_000);
        assert_eq!(
            verify_at(body, &h, "whsec_x", DEFAULT_TOLERANCE, 1_700_000_010),
            Ok(())
        );
        assert_eq!(
            verify_at(b"x", &h, "whsec_x", DEFAULT_TOLERANCE, 1_700_000_000),
            Err(WebhookError::Mismatch)
        );
        assert_eq!(
            verify_at(body, &h, "other", DEFAULT_TOLERANCE, 1_700_000_000),
            Err(WebhookError::Mismatch)
        );
        assert_eq!(
            verify_at(body, &h, "whsec_x", DEFAULT_TOLERANCE, 1_700_009_000),
            Err(WebhookError::Expired)
        );
        assert_eq!(
            verify_at(body, "", "whsec_x", DEFAULT_TOLERANCE, 0),
            Err(WebhookError::Malformed)
        );
        assert_eq!(
            verify_at(body, "t=abc,v1=00", "whsec_x", DEFAULT_TOLERANCE, 0),
            Err(WebhookError::Malformed)
        );
    }

    #[test]
    fn known_vector() {
        // HMAC-SHA256("secret", "1700000000.{}"), computed with Python's hmac module.
        let expected =
            "t=1700000000,v1=b8569b78799ff9e3cbff0fc2d63a33a2b57f3282abd07c37ae5e8e7d79a5f163";
        let h = sign(b"{}", "secret", 1_700_000_000);
        assert_eq!(h, expected);
        assert!(verify_at(b"{}", &h, "secret", Duration::ZERO, 0).is_ok());
    }
}
