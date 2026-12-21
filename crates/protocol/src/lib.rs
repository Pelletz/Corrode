//! Message types of the Codex app-server protocol.
//!
//! The types here are written by hand and follow the official schema in
//! `schemas/` (generated with `codex app-server generate-json-schema`).
//! A test (`types_match_schema`) checks them against that schema.
//!
//! Why by hand and not generated (e.g. with typify)? Generated enums are
//! closed: one new value in a newer Codex (a new plan, a new reasoning level)
//! would make a whole answer fail to parse. By hand we only model what we
//! show, keep strings where the list grows often, and add `#[serde(other)]`
//! fallbacks. It's also easier to read while learning Rust. Field names in the schema are
//! camelCase, so the structs use `#[serde(rename_all = "camelCase")]`.
//!
//! Fields we don't model are ignored when deserializing (serde's default),
//! so new fields in newer Codex versions don't break Corrode.

pub mod events;
pub mod jsonrpc;
pub mod methods;

pub use events::*;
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

/// Helpers for tests that check our types against `schemas/`.
///
/// `schemas/` is generated locally with `codex app-server generate-json-schema`
/// and isn't part of the repository. Without it these tests skip themselves.
#[cfg(test)]
pub(crate) mod test_schema {
    use std::path::PathBuf;

    fn dir() -> PathBuf {
        // `CARGO_MANIFEST_DIR` is this crate's folder, set by cargo at compile time.
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schemas")
    }

    pub fn available() -> bool {
        let found = dir().join("ClientRequest.json").exists();
        if !found {
            eprintln!("schemas/ not found, skipping schema check");
        }
        found
    }

    pub fn text(file: &str) -> String {
        std::fs::read_to_string(dir().join(file)).expect("schema file missing")
    }
}
