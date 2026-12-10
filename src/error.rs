use std::time::Duration;

use reqwest::header::HeaderMap;
use serde::Deserialize;

/// Result alias for this crate.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// `limit` object of a plan error.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PlanLimit {
    /// Limit name.
    pub name: String,
    /// Allowed value on the current plan.
    pub value: f64,
    /// Current usage, when reported.
    #[serde(default)]
    pub current: Option<f64>,
}

/// The error envelope of a non-2xx response.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ApiError {
    /// HTTP status.
    pub status: u16,
    /// Human-readable message (`error`).
    pub message: String,
    /// Machine-readable code (e.g. `PLAN_READ_ONLY`, `RATE_LIMITED`).
    pub code: Option<String>,
    /// Validation issues.
    pub details: Option<serde_json::Value>,
    /// Scope the key is missing (403).
    pub required_scope: Option<String>,
    /// Scopes the key has (403).
    pub your_scopes: Option<Vec<String>>,
    /// Effective plan (plan errors).
    pub plan: Option<String>,
    /// Where the plan comes from (`account`).
    pub plan_source: Option<String>,
    /// Lowest plan that allows the action.
    pub required_plan: Option<String>,
    /// Where to upgrade.
    pub upgrade_url: Option<String>,
    /// The limit that was hit.
    pub limit: Option<PlanLimit>,
    /// From `retryAfter` or the `Retry-After` header.
    pub retry_after: Option<Duration>,
    /// Raw response body.
    pub body: String,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct Envelope {
    error: Option<String>,
    message: Option<String>,
    code: Option<String>,
    details: Option<serde_json::Value>,
    required_scope: Option<String>,
    your_scopes: Option<Vec<String>>,
    plan: Option<String>,
    plan_source: Option<String>,
    required_plan: Option<String>,
    upgrade_url: Option<String>,
    limit: Option<PlanLimit>,
    retry_after: Option<f64>,
}

impl ApiError {
    pub(crate) fn from_response(status: u16, headers: &HeaderMap, body: String) -> Self {
        let env: Envelope = serde_json::from_str(&body).unwrap_or_default();
        let retry_after = env
            .retry_after
            .or_else(|| {
                headers
                    .get("retry-after")?
                    .to_str()
                    .ok()?
                    .trim()
                    .parse()
                    .ok()
            })
            .filter(|s| s.is_finite() && *s >= 0.0)
            .map(Duration::from_secs_f64);
        ApiError {
            status,
            message: env
                .error
                .or(env.message)
                .unwrap_or_else(|| format!("HTTP {status}")),
            code: env.code,
            details: env.details,
            required_scope: env.required_scope,
            your_scopes: env.your_scopes,
            plan: env.plan,
            plan_source: env.plan_source,
            required_plan: env.required_plan,
            upgrade_url: env.upgrade_url,
            limit: env.limit,
            retry_after,
            body,
        }
    }

    /// Plan gate, plan limit or plan read-only error.
    pub fn is_plan_error(&self) -> bool {
        let code = self.code.as_deref().unwrap_or("");
        self.required_plan.is_some()
            || self.upgrade_url.is_some()
            || self.plan.is_some()
            || self.limit.is_some()
            || code.starts_with("MAX_")
            || code == "PLAN_READ_ONLY"
            || code == "FEATURE_NOT_AVAILABLE"
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.code {
            Some(c) => write!(f, "{} {}: {}", self.status, c, self.message),
            None => write!(f, "{}: {}", self.status, self.message),
        }
    }
}

/// Every error this crate returns.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// 400.
    #[error("bad request: {0}")]
    BadRequest(Box<ApiError>),
    /// 401: missing or invalid API key.
    #[error("unauthorized: {0}")]
    Unauthorized(Box<ApiError>),
    /// 403: the key lacks a scope (see `required_scope`).
    #[error("permission denied: {0}")]
    PermissionDenied(Box<ApiError>),
    /// 403 plan gate or limit (see `plan`, `required_plan`, `limit`, `upgrade_url`).
    #[error("plan error: {0}")]
    Plan(Box<ApiError>),
    /// 404.
    #[error("not found: {0}")]
    NotFound(Box<ApiError>),
    /// 409.
    #[error("conflict: {0}")]
    Conflict(Box<ApiError>),
    /// 429 rate limit or cooldown (see `retry_after`).
    #[error("rate limited: {0}")]
    RateLimited(Box<ApiError>),
    /// 5xx.
    #[error("server error: {0}")]
    Server(Box<ApiError>),
    /// Any other non-2xx status.
    #[error("api error: {0}")]
    Api(Box<ApiError>),
    /// Transport failure.
    #[error(transparent)]
    Http(#[from] reqwest::Error),
    /// Response or request body (de)serialization failed.
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    /// Webhook signature verification failed.
    #[error(transparent)]
    Webhook(#[from] crate::webhook::WebhookError),
}

impl Error {
    pub(crate) fn from_api(e: ApiError) -> Self {
        match e.status {
            400 => Error::BadRequest(Box::new(e)),
            401 => Error::Unauthorized(Box::new(e)),
            403 if e.is_plan_error() => Error::Plan(Box::new(e)),
            403 => Error::PermissionDenied(Box::new(e)),
            404 => Error::NotFound(Box::new(e)),
            409 => Error::Conflict(Box::new(e)),
            429 => Error::RateLimited(Box::new(e)),
            500..=599 => Error::Server(Box::new(e)),
            _ => Error::Api(Box::new(e)),
        }
    }

    /// The error envelope, for API errors.
    pub fn api(&self) -> Option<&ApiError> {
        match self {
            Error::BadRequest(e)
            | Error::Unauthorized(e)
            | Error::PermissionDenied(e)
            | Error::Plan(e)
            | Error::NotFound(e)
            | Error::Conflict(e)
            | Error::RateLimited(e)
            | Error::Server(e)
            | Error::Api(e) => Some(e.as_ref()),
            _ => None,
        }
    }

    /// HTTP status, for API errors.
    pub fn status(&self) -> Option<u16> {
        self.api().map(|e| e.status)
    }

    /// How long to wait before retrying, when the API said so.
    pub fn retry_after(&self) -> Option<Duration> {
        self.api().and_then(|e| e.retry_after)
    }
}
