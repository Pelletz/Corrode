//! Message types of the Codex app-server protocol.
//!
//! The types here are written by hand and follow the official schema in
//! `schemas/` (generated with `codex app-server generate-json-schema`).
//! Milestone 1 only needs a handful of them. Field names in the schema are
//! camelCase, so the structs use `#[serde(rename_all = "camelCase")]`.
//!
//! Fields we don't model are ignored when deserializing (serde's default),
//! so new fields in newer Codex versions don't break Corrode.

pub mod jsonrpc;
pub mod methods;

pub use jsonrpc::{ErrorObject, Incoming, ParseError, RequestId};
pub use methods::*;

/// A request the client sends to the app-server.
///
/// A trait with an associated constant and two associated types. Each request
/// is an empty enum (it never exists as a value, only as a type) that ties a
/// method name to its params and response type. So
/// `client.request::<ModelList>(params)` knows at compile time what it sends
/// and what comes back.
pub trait Request {
    const METHOD: &'static str;
    type Params: serde::Serialize;
    type Response: serde::de::DeserializeOwned;
}

/// A notification the client sends to the app-server (no answer expected).
pub trait Notification {
    const METHOD: &'static str;
}
