//! Official Rust SDK for the [Restore Hub](https://restorehub.net) API: Discord
//! verification, server backups and member restore.
//!
//! ```no_run
//! use futures_util::TryStreamExt;
//! use restorehub::{Client, api::ListServersParams};
//!
//! # async fn run() -> restorehub::Result<()> {
//! let client = Client::new(std::env::var("RESTOREHUB_API_KEY").unwrap())?;
//! let servers: Vec<serde_json::Value> = client
//!     .servers()
//!     .iter_servers(ListServersParams::default())
//!     .try_collect()
//!     .await?;
//! # Ok(()) }
//! ```
#![forbid(unsafe_code)]
#![warn(missing_debug_implementations)]

pub mod api;
mod client;
mod error;
pub mod models;
mod pagination;
pub mod webhook;

pub use api::OPERATION_COUNT;
pub use client::{Client, ClientBuilder, DEFAULT_BASE_URL};
pub use error::{ApiError, Error, PlanLimit, Result};

/// SDK version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
