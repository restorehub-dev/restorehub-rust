//! `RESTOREHUB_WEBHOOK_SECRET=whsec_... cargo run --example axum_webhook --features axum`
use axum::{routing::post, Router};
use restorehub::webhook::{VerifiedWebhook, WebhookSecret};

async fn hook(VerifiedWebhook(body): VerifiedWebhook) -> &'static str {
    let event: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
    println!("{}: {}", event["type"], event["data"]);
    "ok"
}

#[tokio::main]
async fn main() {
    let secret = WebhookSecret(std::env::var("RESTOREHUB_WEBHOOK_SECRET").unwrap_or_default());
    let app = Router::new()
        .route("/webhooks/restorehub", post(hook))
        .with_state(secret);
    let listener = tokio::net::TcpListener::bind("0.0.0.0:8080").await.unwrap();
    axum::serve(listener, app).await.unwrap();
}
