//! `RESTOREHUB_API_KEY=rh_... cargo run --example quickstart`
use futures_util::TryStreamExt;
use restorehub::{api::ListServersParams, Client, Error};

#[tokio::main]
async fn main() -> restorehub::Result<()> {
    let client = Client::new(std::env::var("RESTOREHUB_API_KEY").unwrap_or_default())?;
    let mut servers = std::pin::pin!(client.servers().iter_servers(ListServersParams::default()));
    while let Some(server) = servers.try_next().await? {
        println!("{server}");
    }
    match client
        .backups()
        .create_backups("SERVER_ID", &serde_json::json!({}))
        .await
    {
        Err(Error::Plan(e)) => println!("upgrade to {:?}: {:?}", e.required_plan, e.upgrade_url),
        other => println!("{other:?}"),
    }
    Ok(())
}
