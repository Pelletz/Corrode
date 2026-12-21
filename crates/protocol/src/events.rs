//! What the app-server sends on its own: notifications (progress of a turn)
//! and requests (it asks us for an approval).
//!
//! Each kind is turned into a Rust enum with one `parse` function, so the
//! rest of Corrode can `match` on it instead of comparing method strings.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Turn, TurnError, UserInput};

// ---------------------------------------------------------------------------
// Notifications  (schemas/ServerNotification.json, v2/*Notification.json)
// ---------------------------------------------------------------------------

/// The notifications Corrode understands. Everything else becomes `Other`.
#[derive(Debug, Clone, PartialEq)]
pub enum ServerNotification {
    TurnStarted(TurnNotification),
    TurnCompleted(TurnNotification),
    ItemStarted(ItemNotification),
    ItemCompleted(ItemNotification),
    /// A piece of Codex's answer text (`item/agentMessage/delta`).
    AgentMessageDelta(DeltaNotification),
    /// A piece of a command's output (`item/commandExecution/outputDelta`).
    CommandOutputDelta(DeltaNotification),
    Error(ErrorNotification),
    /// A method Corrode doesn't handle (yet).
    Other(String),
}

impl ServerNotification {
    /// Turn a method name and its params into a typed notification.
    pub fn parse(method: &str, params: Option<Value>) -> Result<Self, serde_json::Error> {
        let params = params.unwrap_or(Value::Null);
        // `serde_json::from_value` needs to know the target type. Here it
        // learns it from the enum variant each arm builds.
        Ok(match method {
            "turn/started" => Self::TurnStarted(serde_json::from_value(params)?),
            "turn/completed" => Self::TurnCompleted(serde_json::from_value(params)?),
            "item/started" => Self::ItemStarted(serde_json::from_value(params)?),
            "item/completed" => Self::ItemCompleted(serde_json::from_value(params)?),
            "item/agentMessage/delta" => Self::AgentMessageDelta(serde_json::from_value(params)?),
            "item/commandExecution/outputDelta" => {
                Self::CommandOutputDelta(serde_json::from_value(params)?)
            }
            "error" => Self::Error(serde_json::from_value(params)?),
            other => Self::Other(other.to_string()),
        })
    }

    /// The thread a notification belongs to, if it has one.
    pub fn thread_id(&self) -> Option<&str> {
        match self {
            Self::TurnStarted(n) | Self::TurnCompleted(n) => Some(&n.thread_id),
            Self::ItemStarted(n) | Self::ItemCompleted(n) => Some(&n.thread_id),
            Self::AgentMessageDelta(n) | Self::CommandOutputDelta(n) => Some(&n.thread_id),
            Self::Error(n) => Some(&n.thread_id),
            Self::Other(_) => None,
        }
    }
}

/// `turn/started`, `turn/completed`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnNotification {
    pub thread_id: String,
    pub turn: Turn,
}

/// `item/started`, `item/completed`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemNotification {
    pub thread_id: String,
    pub turn_id: String,
    pub item: ThreadItem,
}

/// `item/agentMessage/delta`, `item/commandExecution/outputDelta`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeltaNotification {
    pub thread_id: String,
    pub turn_id: String,
    pub item_id: String,
    pub delta: String,
}

/// `error`. With `will_retry` the server tries again by itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorNotification {
    pub thread_id: String,
    pub turn_id: String,
    pub error: TurnError,
    pub will_retry: bool,
}

/// One thing that happens in a turn (schema: `ThreadItem`, tagged by `"type"`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ThreadItem {
    UserMessage {
        id: String,
        content: Vec<UserInput>,
    },
    /// Codex's answer text.
    AgentMessage {
        id: String,
        text: String,
    },
    /// A shell command Codex runs.
    #[serde(rename_all = "camelCase")]
    CommandExecution {
        id: String,
        command: String,
        cwd: String,
        status: CommandStatus,
        #[serde(default)]
        aggregated_output: Option<String>,
        #[serde(default)]
        exit_code: Option<i32>,
    },
    /// Files Codex changes. Details come in milestone 3.
    FileChange {
        id: String,
    },
    Reasoning {
        id: String,
    },
    /// Item types Corrode doesn't show yet (web search, MCP tools, ...).
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CommandStatus {
    InProgress,
    Completed,
    Failed,
    Declined,
    #[serde(other)]
    Unknown,
}

// ---------------------------------------------------------------------------
// Requests from the server  (schemas/ServerRequest.json)
// ---------------------------------------------------------------------------

/// The server asks us something and waits for an answer.
#[derive(Debug, Clone, PartialEq)]
pub enum ServerRequest {
    /// `item/commandExecution/requestApproval`: may Codex run this command?
    CommandApproval(CommandApprovalParams),
    /// `item/fileChange/requestApproval`: may Codex change these files?
    FileChangeApproval(FileChangeApprovalParams),
    /// A request Corrode can't answer yet. We reply with an error.
    Other(String),
}

impl ServerRequest {
    pub fn parse(method: &str, params: Option<Value>) -> Result<Self, serde_json::Error> {
        let params = params.unwrap_or(Value::Null);
        Ok(match method {
            "item/commandExecution/requestApproval" => {
                Self::CommandApproval(serde_json::from_value(params)?)
            }
            "item/fileChange/requestApproval" => {
                Self::FileChangeApproval(serde_json::from_value(params)?)
            }
            other => Self::Other(other.to_string()),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandApprovalParams {
    pub thread_id: String,
    pub turn_id: String,
    pub item_id: String,
    #[serde(default)]
    pub command: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileChangeApprovalParams {
    pub thread_id: String,
    pub turn_id: String,
    pub item_id: String,
    #[serde(default)]
    pub reason: Option<String>,
}

/// Our answer to an approval request. Only the simple decisions for now.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApprovalResponse {
    pub decision: ApprovalDecision,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ApprovalDecision {
    Accept,
    AcceptForSession,
    Decline,
    Cancel,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn schema(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }

    fn methods(schema: &Value) -> Vec<String> {
        schema["oneOf"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| {
                v["properties"]["method"]["enum"][0]
                    .as_str()
                    .unwrap()
                    .to_string()
            })
            .collect()
    }

    #[test]
    fn method_names_exist_in_schema() {
        if !crate::test_schema::available() {
            return;
        }
        let n = methods(&schema(&crate::test_schema::text(
            "ServerNotification.json",
        )));
        for m in [
            "turn/started",
            "turn/completed",
            "item/started",
            "item/completed",
            "item/agentMessage/delta",
            "item/commandExecution/outputDelta",
            "error",
        ] {
            assert!(n.iter().any(|x| x == m), "{m} missing in schema");
        }
        let r = methods(&schema(&crate::test_schema::text("ServerRequest.json")));
        for m in [
            "item/commandExecution/requestApproval",
            "item/fileChange/requestApproval",
        ] {
            assert!(r.iter().any(|x| x == m), "{m} missing in schema");
        }
    }

    #[test]
    fn item_types_and_decisions_exist_in_schema() {
        if !crate::test_schema::available() {
            return;
        }
        let s = schema(&crate::test_schema::text("v2/ItemStartedNotification.json"));
        let types: Vec<&str> = s["definitions"]["ThreadItem"]["oneOf"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v["properties"]["type"]["enum"][0].as_str())
            .collect();
        for t in [
            "userMessage",
            "agentMessage",
            "commandExecution",
            "fileChange",
            "reasoning",
        ] {
            assert!(types.contains(&t), "item type {t} missing in schema");
        }
        let s = schema(&crate::test_schema::text(
            "CommandExecutionRequestApprovalResponse.json",
        ));
        let decisions = s["definitions"]["CommandExecutionApprovalDecision"].to_string();
        for d in ["accept", "acceptForSession", "decline", "cancel"] {
            assert!(
                decisions.contains(&format!("\"{d}\"")),
                "decision {d} missing"
            );
        }
    }

    /// A real `item/started` line captured from codex-cli 0.179.0.
    #[test]
    fn parses_real_item_started() {
        let params = json!({"item":{"type":"userMessage","id":"u1","clientId":null,
            "content":[{"type":"text","text":"say hi","text_elements":[]}],
            "startedAtMs":1,"completedAtMs":null},
            "threadId":"t1","turnId":"r1","startedAtMs":1});
        let n = ServerNotification::parse("item/started", Some(params)).unwrap();
        assert_eq!(n.thread_id(), Some("t1"));
        let ServerNotification::ItemStarted(n) = n else {
            panic!("wrong variant")
        };
        assert_eq!(
            n.item,
            ThreadItem::UserMessage {
                id: "u1".into(),
                content: vec![UserInput::Text {
                    text: "say hi".into()
                }]
            }
        );
    }

    #[test]
    fn parses_command_and_unknown_items() {
        let n = ServerNotification::parse(
            "item/completed",
            Some(
                json!({"threadId":"t","turnId":"r","item":{"type":"commandExecution",
                "id":"c","command":"ls","cwd":"/p","commandActions":[],"status":"completed",
                "aggregatedOutput":"a\n","exitCode":0}}),
            ),
        )
        .unwrap();
        assert!(matches!(
            n,
            ServerNotification::ItemCompleted(ItemNotification {
                item: ThreadItem::CommandExecution {
                    exit_code: Some(0),
                    ..
                },
                ..
            })
        ));
        let n = ServerNotification::parse(
            "item/started",
            Some(json!({"threadId":"t","turnId":"r","item":{"type":"webSearch","id":"w","query":"q"}})),
        )
        .unwrap();
        assert!(matches!(
            n,
            ServerNotification::ItemStarted(ItemNotification {
                item: ThreadItem::Other,
                ..
            })
        ));
    }

    /// A real `error` line captured from codex-cli 0.179.0 (not signed in).
    #[test]
    fn parses_real_error() {
        let params = json!({"error":{"message":"Reconnecting... 2/5","codexErrorInfo":{},
            "additionalDetails":"unexpected status 401","misalignment":null},
            "willRetry":true,"threadId":"t","turnId":"r"});
        let ServerNotification::Error(e) =
            ServerNotification::parse("error", Some(params)).unwrap()
        else {
            panic!("wrong variant")
        };
        assert!(e.will_retry);
        assert_eq!(e.error.message, "Reconnecting... 2/5");
    }

    #[test]
    fn unknown_methods_are_other() {
        assert_eq!(
            ServerNotification::parse("thread/status/changed", None).unwrap(),
            ServerNotification::Other("thread/status/changed".into())
        );
        assert_eq!(
            ServerRequest::parse("item/tool/call", None).unwrap(),
            ServerRequest::Other("item/tool/call".into())
        );
    }

    #[test]
    fn approval_response_serializes() {
        let r = ApprovalResponse {
            decision: ApprovalDecision::Decline,
        };
        assert_eq!(
            serde_json::to_value(&r).unwrap(),
            json!({"decision": "decline"})
        );
    }
}
