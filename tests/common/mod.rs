use std::sync::{Arc, Mutex};

use axum::http::{Method, Uri};
use restorehub::Client;

pub type Seen = Arc<Mutex<Vec<(String, String)>>>;

/// Server that records (method, path) and always answers `{}`.
pub async fn echo_server() -> (Client, Seen) {
    let seen: Seen = Arc::default();
    let s2 = seen.clone();
    let app = axum::Router::new().fallback(move |method: Method, uri: Uri| {
        let seen = s2.clone();
        async move {
            seen.lock()
                .unwrap()
                .push((method.to_string(), uri.path().to_string()));
            ([("content-type", "application/json")], "{}")
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (
        Client::builder()
            .api_key("rh")
            .base_url(format!("http://{addr}"))
            .build()
            .unwrap(),
        seen,
    )
}
