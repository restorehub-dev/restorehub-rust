use std::sync::{Arc, Mutex};

use axum::body::Bytes;
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use futures_util::TryStreamExt;
use restorehub::api::{GetDiscordRolesParams, ListPullsParams, ListServersParams};
use restorehub::{Client, Error};
use serde_json::{json, Value};

#[derive(Debug, Clone)]
struct Seen {
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
}

type Handler = Arc<dyn Fn(&Seen, usize) -> Response + Send + Sync>;

async fn mock(handler: Handler) -> (Client, Arc<Mutex<Vec<Seen>>>) {
    let seen = Arc::new(Mutex::new(Vec::<Seen>::new()));
    let s2 = seen.clone();
    let app = axum::Router::new().fallback(
        move |method: Method, uri: Uri, headers: HeaderMap, body: Bytes| {
            let seen = s2.clone();
            let handler = handler.clone();
            async move {
                let req = Seen {
                    method,
                    uri,
                    headers,
                    body,
                };
                let n = {
                    let mut v = seen.lock().unwrap();
                    v.push(req.clone());
                    v.len()
                };
                handler(&req, n)
            }
        },
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = Client::builder()
        .api_key("rh_test")
        .base_url(format!("http://{addr}"))
        .build()
        .unwrap();
    (client, seen)
}

fn json_resp(status: u16, v: Value) -> Response {
    (
        StatusCode::from_u16(status).unwrap(),
        [("content-type", "application/json")],
        v.to_string(),
    )
        .into_response()
}

#[tokio::test]
async fn auth_path_query_body() {
    let (c, seen) = mock(Arc::new(|_, _| json_resp(200, json!({"id": "b1"})))).await;
    let out = c
        .backups()
        .create_backups("s/1", &json!({"name": "n"}))
        .await
        .unwrap();
    assert_eq!(out, json!({"id": "b1"}));
    c.discord_glue()
        .get_discord_roles(
            "s1",
            &GetDiscordRolesParams {
                refresh: Some(true),
            },
        )
        .await
        .unwrap();
    let v = seen.lock().unwrap();
    assert_eq!(v[0].method, Method::POST);
    assert_eq!(v[0].uri.path(), "/api/v1/servers/s%2F1/backups");
    assert_eq!(v[0].headers["authorization"], "Bearer rh_test");
    assert_eq!(&v[0].body[..], br#"{"name":"n"}"#);
    assert_eq!(v[1].uri.query(), Some("refresh=true"));
}

#[tokio::test]
async fn plan_error() {
    let (c, _) = mock(Arc::new(|_, _| {
        json_resp(
            403,
            json!({"error": "Upgrade", "code": "FEATURE_NOT_AVAILABLE", "plan": "free", "planSource": "account",
                   "requiredPlan": "premium", "upgradeUrl": "https://restorehub.net/pricing",
                   "limit": {"name": "pulls", "value": 0}}),
        )
    }))
    .await;
    let err = c.members().create_pull("s1", &json!({})).await.unwrap_err();
    let Error::Plan(e) = &err else {
        panic!("{err:?}")
    };
    assert_eq!(e.required_plan.as_deref(), Some("premium"));
    assert_eq!(e.plan.as_deref(), Some("free"));
    assert_eq!(e.limit.as_ref().unwrap().name, "pulls");
    assert_eq!(err.status(), Some(403));
}

#[tokio::test]
async fn scope_error_and_not_found() {
    let (c, _) = mock(Arc::new(|s, _| {
        if s.uri.path() == "/api/v1/bots" {
            json_resp(
                403,
                json!({"error": "nope", "requiredScope": "bots:read", "yourScopes": []}),
            )
        } else {
            json_resp(404, json!({"error": "nf"}))
        }
    }))
    .await;
    match c.bots().list_bots().await.unwrap_err() {
        Error::PermissionDenied(e) => assert_eq!(e.required_scope.as_deref(), Some("bots:read")),
        e => panic!("{e:?}"),
    }
    assert!(matches!(
        c.bots().get_bots("x").await.unwrap_err(),
        Error::NotFound(_)
    ));
}

#[tokio::test]
async fn retries_429_then_succeeds() {
    let (c, seen) = mock(Arc::new(|_, n| {
        if n == 1 {
            json_resp(
                429,
                json!({"error": "slow", "code": "RATE_LIMITED", "retryAfter": 0}),
            )
        } else {
            json_resp(200, json!({"ok": true}))
        }
    }))
    .await;
    assert_eq!(
        c.members().create_pull("s1", &json!({})).await.unwrap(),
        json!({"ok": true})
    );
    assert_eq!(seen.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn no_retry_for_writes_on_5xx() {
    let (c, seen) = mock(Arc::new(|_, _| {
        (StatusCode::BAD_GATEWAY, [("retry-after", "0")], "").into_response()
    }))
    .await;
    assert!(matches!(
        c.servers().create_servers(&json!({})).await.unwrap_err(),
        Error::Server(_)
    ));
    assert_eq!(seen.lock().unwrap().len(), 1);
    assert!(matches!(
        c.servers()
            .list_servers(&ListServersParams::default())
            .await
            .unwrap_err(),
        Error::Server(_)
    ));
    assert_eq!(seen.lock().unwrap().len(), 4);
}

#[tokio::test]
async fn page_pagination() {
    let (c, _) = mock(Arc::new(|s, _| {
        let page: i64 = s
            .uri
            .query()
            .and_then(|q| q.split('&').find_map(|kv| kv.strip_prefix("page=")))
            .map(|p| p.parse().unwrap())
            .unwrap_or(1);
        json_resp(200, json!({"data": [{"n": page}], "pagination": {"page": page, "limit": 1, "totalPages": 3}}))
    }))
    .await;
    let items: Vec<Value> = c
        .servers()
        .iter_servers(ListServersParams {
            limit: Some(1),
            ..Default::default()
        })
        .try_collect()
        .await
        .unwrap();
    assert_eq!(
        items,
        vec![json!({"n": 1}), json!({"n": 2}), json!({"n": 3})]
    );
}

#[tokio::test]
async fn cursor_pagination_typed() {
    let item = |id: &str| {
        json!({"id": id, "discordUserId": "1", "source": "widget", "targetGuildId": "g",
               "result": "joined", "reason": null, "createdAt": "2026-01-01T00:00:00Z"})
    };
    let (c, _) = mock(Arc::new(move |s, _| {
        if s.uri.query().unwrap_or("").contains("cursor=c2") {
            json_resp(200, json!({"items": [item("b")], "nextCursor": null}))
        } else {
            json_resp(200, json!({"items": [item("a")], "nextCursor": "c2"}))
        }
    }))
    .await;
    let ids: Vec<String> = c
        .members()
        .iter_pulls("s1", ListPullsParams::default())
        .map_ok(|p| p.id)
        .try_collect()
        .await
        .unwrap();
    assert_eq!(ids, ["a", "b"]);
    let page = c
        .members()
        .list_pulls("s1", &ListPullsParams::default())
        .await
        .unwrap();
    assert_eq!(page.next_cursor.as_deref(), Some("c2"));
}

#[tokio::test]
async fn multipart_upload() {
    let (c, seen) = mock(Arc::new(|_, _| json_resp(200, json!({"url": "u"})))).await;
    c.upload()
        .create_upload(b"PNG".to_vec(), "a.png", Some("ads"))
        .await
        .unwrap();
    let v = seen.lock().unwrap();
    let body = String::from_utf8_lossy(&v[0].body);
    assert!(body.contains(r#"name="file"; filename="a.png""#) && body.contains(r#"name="folder""#));
}

#[test]
fn operation_count() {
    let spec: Value = serde_json::from_str(include_str!("../spec/openapi.json")).unwrap();
    let n: usize = spec["paths"]
        .as_object()
        .unwrap()
        .values()
        .map(|item| {
            item.as_object()
                .unwrap()
                .keys()
                .filter(|k| ["get", "post", "put", "patch", "delete"].contains(&k.as_str()))
                .count()
        })
        .sum();
    assert_eq!(n, restorehub::OPERATION_COUNT);
    let api = include_str!("../src/api.rs");
    let methods = api.matches("pub async fn ").count();
    assert_eq!(methods, restorehub::OPERATION_COUNT);
}

#[cfg(feature = "axum")]
#[tokio::test]
async fn axum_extractor() {
    use axum::routing::post;
    use restorehub::webhook::{sign, VerifiedWebhook, WebhookSecret, SIGNATURE_HEADER};
    use std::time::{SystemTime, UNIX_EPOCH};

    async fn hook(VerifiedWebhook(body): VerifiedWebhook) -> String {
        String::from_utf8(body.to_vec()).unwrap()
    }
    let app = axum::Router::new()
        .route("/hook", post(hook))
        .with_state(WebhookSecret("whsec_x".into()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let body = r#"{"type":"member.verified"}"#;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let http = reqwest::Client::new();
    let ok = http
        .post(format!("http://{addr}/hook"))
        .header(SIGNATURE_HEADER, sign(body.as_bytes(), "whsec_x", now))
        .body(body)
        .send()
        .await
        .unwrap();
    assert_eq!(ok.status(), 200);
    assert_eq!(ok.text().await.unwrap(), body);
    let bad = http
        .post(format!("http://{addr}/hook"))
        .body(body)
        .send()
        .await
        .unwrap();
    assert_eq!(bad.status(), 400);
}
