# Restore Hub Rust SDK

[![CI](https://github.com/restorehub-dev/restorehub-rust/actions/workflows/ci.yml/badge.svg)](https://github.com/restorehub-dev/restorehub-rust/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/restorehub.svg)](https://crates.io/crates/restorehub)
[![docs.rs](https://docs.rs/restorehub/badge.svg)](https://docs.rs/restorehub)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

Official async Rust client for the [Restore Hub](https://restorehub.net) API: Discord
verification, server backups and member restore. All 182 operations of the public
OpenAPI spec on `reqwest`, serde models, a typed error enum, `Retry-After`-aware retries,
pagination streams and webhook verification (with an optional axum extractor).

## Install

```toml
[dependencies]
restorehub = "1"
# restorehub = { version = "1", features = ["axum"] }  # webhook extractor
```

Features: `rustls-tls` (default), `native-tls`, `axum`.

## Quickstart

```rust
use futures_util::TryStreamExt;
use restorehub::{api::ListServersParams, Client};

#[tokio::main]
async fn main() -> restorehub::Result<()> {
    let client = Client::new(std::env::var("RESTOREHUB_API_KEY").unwrap())?;

    // Every page, fetched lazily.
    let servers: Vec<serde_json::Value> = client
        .servers()
        .iter_servers(ListServersParams::default())
        .try_collect()
        .await?;

    let backup = client.backups().create_backups("SERVER_ID", &serde_json::json!({ "name": "nightly" })).await?;
    Ok(())
}
```

Endpoint groups follow the spec's tags (`client.servers()`, `members()`, `backups()`,
`templates()`, `widget()`, `server_config()`, `bots()`, `blacklist()`, `billing()`,
`marketplace()`, `ads()`, `api_keys()`, `audit_log()`, ...). Path parameters are `&str`,
query parameters are a `XxxParams` struct (`Default` + `Option` fields), bodies are any
`Serialize` value. Endpoints with a response schema return structs from
`restorehub::models`; the rest return `serde_json::Value`.

## Errors

```rust
use restorehub::Error;

match client.members().create_pull(server_id, &body).await {
    Err(Error::Plan(e)) => println!("{:?} needs {:?}: {:?}", e.code, e.required_plan, e.upgrade_url),
    Err(Error::RateLimited(e)) => println!("retry in {:?}", e.retry_after),
    Err(Error::NotFound(_)) => {}
    Err(e) => return Err(e),
    Ok(v) => println!("{v}"),
}
```

Variants: `BadRequest`, `Unauthorized`, `PermissionDenied` (missing scope),
`Plan`, `NotFound`, `Conflict`, `RateLimited`, `Server`, `Api`, `Http`, `Json`, `Webhook`.
API variants carry a boxed `ApiError` with the whole envelope (`plan`, `plan_source`,
`required_plan`, `limit`, `upgrade_url`, `retry_after`, `required_scope`, ...).

## Retries

`Client::builder().max_retries(n)` (default 2). 429 is retried on every method after
`Retry-After`; 5xx and network errors are retried for GET only, because most writes are
not idempotent.

## Webhooks

```rust
restorehub::webhook::verify(&raw_body, signature_header, secret, restorehub::webhook::DEFAULT_TOLERANCE)?;
```

With the `axum` feature, `VerifiedWebhook` rejects unsigned requests with 400; see
`examples/axum_webhook.rs`.

## Development

```bash
python3 scripts/generate.py   # regenerate src/api.rs, src/models.rs, tests/all_operations.rs
cargo test --all-features
cargo clippy --all-features --all-targets -- -D warnings
```

There is no `build.rs`: generated code is committed. Change the generator, not the output.

## License

MIT
