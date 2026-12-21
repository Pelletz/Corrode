//! Starts the Codex app-server and speaks JSON-RPC with it over stdio.
//!
//! Two parts:
//! - [`Client`] speaks JSON-RPC over *any* pair of async reader/writer.
//!   That makes it testable without a real app-server (see the tests).
//! - [`AppServer`] starts `codex app-server` as a child process and hands its
//!   stdout/stdin to a [`Client`].

mod client;
mod server;

pub use client::{Client, METHOD_NOT_FOUND, ServerMessage};
pub use server::AppServer;

/// Everything that can go wrong when talking to the app-server.
///
/// `thiserror` writes the `Display` and `Error` impls for us from the
/// `#[error(...)]` attributes.
#[derive(Debug, thiserror::Error)]
pub enum RpcError {
    #[error("could not start `{program} app-server`: {source}")]
    Spawn {
        program: String,
        #[source]
        source: std::io::Error,
    },
    #[error("app-server error {code}: {message}")]
    Server { code: i64, message: String },
    #[error("the connection to the app-server is closed")]
    Closed,
    #[error("unexpected JSON from the app-server: {0}")]
    Json(#[from] serde_json::Error),
}
