//! The JSON-RPC envelope: requests, responses, notifications and errors.
//!
//! The app-server's schema has no `"jsonrpc": "2.0"` field in its messages,
//! so we neither send nor expect it.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// ID of a request. The schema allows a string or a 64-bit integer.
///
/// `#[serde(untagged)]` means: no wrapper in JSON, serde tries each variant
/// in order until one fits.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RequestId {
    Integer(i64),
    String(String),
}

/// The `error` object inside an error response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ErrorObject {
    pub code: i64,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

/// Every message the app-server can send us, sorted into the four JSON-RPC kinds.
#[derive(Debug, Clone, PartialEq)]
pub enum Incoming {
    /// Answer to one of our requests.
    Response { id: RequestId, result: Value },
    /// Error answer to one of our requests.
    Error { id: RequestId, error: ErrorObject },
    /// The server asks *us* something (for example an approval).
    Request {
        id: RequestId,
        method: String,
        params: Option<Value>,
    },
    /// The server tells us something, no answer expected.
    Notification {
        method: String,
        params: Option<Value>,
    },
}

/// Helper with every field optional. We parse into this first and then decide
/// which kind of message it is by looking at which fields are present.
#[derive(Deserialize)]
struct RawMessage {
    id: Option<RequestId>,
    method: Option<String>,
    params: Option<Value>,
    result: Option<Value>,
    error: Option<ErrorObject>,
}

/// Why a line from the app-server could not be understood.
#[derive(Debug)]
pub enum ParseError {
    Json(serde_json::Error),
    NotJsonRpc,
}

// `Display` says how the error looks as text, `Error` marks it as an error
// type so it works with `?` and `Box<dyn Error>`.
impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ParseError::Json(e) => write!(f, "invalid JSON: {e}"),
            ParseError::NotJsonRpc => write!(f, "not a JSON-RPC message"),
        }
    }
}

impl std::error::Error for ParseError {}

impl Incoming {
    /// Parse one line from the app-server's stdout.
    pub fn parse(line: &str) -> Result<Self, ParseError> {
        let raw: RawMessage = serde_json::from_str(line).map_err(ParseError::Json)?;
        // `match` on a tuple of Options: each arm describes one message shape.
        match (raw.id, raw.method, raw.error) {
            (Some(id), None, Some(error)) => Ok(Incoming::Error { id, error }),
            (Some(id), None, None) => Ok(Incoming::Response {
                id,
                // `"result": null` is valid and arrives here as `None`.
                result: raw.result.unwrap_or(Value::Null),
            }),
            (Some(id), Some(method), None) => Ok(Incoming::Request {
                id,
                method,
                params: raw.params,
            }),
            (None, Some(method), None) => Ok(Incoming::Notification {
                method,
                params: raw.params,
            }),
            _ => Err(ParseError::NotJsonRpc),
        }
    }
}

/// A request we send. `'a` is a lifetime: the struct borrows the id, method
/// and params instead of copying them, and can't outlive them.
#[derive(Serialize)]
pub struct OutgoingRequest<'a, P> {
    pub id: &'a RequestId,
    pub method: &'a str,
    pub params: &'a P,
}

/// A notification we send. `initialized` has no params, so they're optional.
#[derive(Serialize)]
pub struct OutgoingNotification<'a> {
    pub method: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<&'a Value>,
}

/// Our answer to a request from the server.
#[derive(Serialize)]
pub struct OutgoingResponse<'a, R> {
    pub id: &'a RequestId,
    pub result: &'a R,
}

/// Our error answer to a request from the server.
#[derive(Serialize)]
pub struct OutgoingError<'a> {
    pub id: &'a RequestId,
    pub error: &'a ErrorObject,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_all_four_kinds() {
        assert_eq!(
            Incoming::parse(r#"{"id":1,"result":{"ok":true}}"#).unwrap(),
            Incoming::Response {
                id: RequestId::Integer(1),
                result: json!({"ok": true})
            }
        );
        assert!(matches!(
            Incoming::parse(r#"{"id":"a","error":{"code":-32600,"message":"bad"}}"#).unwrap(),
            Incoming::Error {
                error: ErrorObject { code: -32600, .. },
                ..
            }
        ));
        assert!(matches!(
            Incoming::parse(r#"{"id":7,"method":"item/fileChange/requestApproval","params":{}}"#)
                .unwrap(),
            Incoming::Request { .. }
        ));
        assert!(matches!(
            Incoming::parse(r#"{"method":"account/updated","params":{}}"#).unwrap(),
            Incoming::Notification { .. }
        ));
    }

    #[test]
    fn null_result_is_a_response() {
        assert_eq!(
            Incoming::parse(r#"{"id":2,"result":null}"#).unwrap(),
            Incoming::Response {
                id: RequestId::Integer(2),
                result: Value::Null
            }
        );
    }

    #[test]
    fn rejects_garbage() {
        assert!(matches!(Incoming::parse("hello"), Err(ParseError::Json(_))));
        assert!(matches!(Incoming::parse("{}"), Err(ParseError::NotJsonRpc)));
    }

    #[test]
    fn request_and_notification_serialize_like_the_schema() {
        let id = RequestId::Integer(1);
        let req = OutgoingRequest {
            id: &id,
            method: "model/list",
            params: &json!({}),
        };
        assert_eq!(
            serde_json::to_string(&req).unwrap(),
            r#"{"id":1,"method":"model/list","params":{}}"#
        );
        let n = OutgoingNotification {
            method: "initialized",
            params: None,
        };
        assert_eq!(
            serde_json::to_string(&n).unwrap(),
            r#"{"method":"initialized"}"#
        );
    }
}
