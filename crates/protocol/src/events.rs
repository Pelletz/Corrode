//! What the app-server sends on its own: notifications (progress of a turn)
//! and requests (it asks us for an approval).
//!
//! Each kind is turned into a Rust enum with one `parse` function, so the
//! rest of Corrode can `match` on it instead of comparing method strings.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{RateLimitSnapshot, RequestId, Turn, TurnError, UserInput};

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
    /// A request the server sent us is settled without our answer, e.g.
    /// because the turn was stopped (`serverRequest/resolved`).
    ServerRequestResolved(RequestResolvedNotification),
    /// How many tokens the thread has used (`thread/tokenUsage/updated`).
    TokenUsageUpdated(TokenUsageNotification),
    /// New numbers for the plan's limits (`account/rateLimits/updated`).
    /// Not tied to a thread.
    RateLimitsUpdated(RateLimitsNotification),
    /// A thread was archived (`thread/archived`), here or in another
    /// Codex app.
    ThreadArchived(ThreadIdNotification),
    /// A thread came back from the archive (`thread/unarchived`).
    ThreadUnarchived(ThreadIdNotification),
    /// A thread got a new name (`thread/name/updated`).
    ThreadNameUpdated(ThreadNameUpdatedNotification),
    /// A sign-in finished, well or not (`account/login/completed`).
    AccountLoginCompleted(AccountLoginCompletedNotification),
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
            "serverRequest/resolved" => {
                Self::ServerRequestResolved(serde_json::from_value(params)?)
            }
            "thread/tokenUsage/updated" => Self::TokenUsageUpdated(serde_json::from_value(params)?),
            "account/rateLimits/updated" => {
                Self::RateLimitsUpdated(serde_json::from_value(params)?)
            }
            "thread/archived" => Self::ThreadArchived(serde_json::from_value(params)?),
            "thread/unarchived" => Self::ThreadUnarchived(serde_json::from_value(params)?),
            "thread/name/updated" => Self::ThreadNameUpdated(serde_json::from_value(params)?),
            "account/login/completed" => {
                Self::AccountLoginCompleted(serde_json::from_value(params)?)
            }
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
            Self::ServerRequestResolved(n) => Some(&n.thread_id),
            Self::TokenUsageUpdated(n) => Some(&n.thread_id),
            Self::ThreadArchived(n) | Self::ThreadUnarchived(n) => Some(&n.thread_id),
            Self::ThreadNameUpdated(n) => Some(&n.thread_id),
            Self::RateLimitsUpdated(_) | Self::AccountLoginCompleted(_) | Self::Other(_) => None,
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

/// `serverRequest/resolved`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestResolvedNotification {
    pub thread_id: String,
    pub request_id: RequestId,
}

/// `thread/archived`, `thread/unarchived`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadIdNotification {
    pub thread_id: String,
}

/// `thread/name/updated`. No name: back to the generated title.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadNameUpdatedNotification {
    pub thread_id: String,
    #[serde(default)]
    pub thread_name: Option<String>,
}

/// `account/login/completed`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountLoginCompletedNotification {
    pub success: bool,
    #[serde(default)]
    pub login_id: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
}

/// `thread/tokenUsage/updated`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenUsageNotification {
    pub thread_id: String,
    pub token_usage: ThreadTokenUsage,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadTokenUsage {
    /// The whole thread so far.
    pub total: TokenUsage,
    /// The last model call: about what the context window holds now.
    pub last: TokenUsage,
    /// How many tokens fit into the model's context.
    #[serde(default)]
    pub model_context_window: Option<i64>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenUsage {
    pub input_tokens: i64,
    pub cached_input_tokens: i64,
    pub output_tokens: i64,
    pub total_tokens: i64,
}

/// `account/rateLimits/updated`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RateLimitsNotification {
    pub rate_limits: RateLimitSnapshot,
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
    /// Files Codex changes, each with its diff.
    FileChange {
        id: String,
        #[serde(default)]
        changes: Vec<FileUpdateChange>,
        #[serde(default)]
        status: Option<CommandStatus>,
    },
    Reasoning {
        id: String,
    },
    /// Item types Corrode doesn't show yet (web search, MCP tools, ...).
    #[serde(other)]
    Other,
}

/// One file in a `fileChange` item (schema: `FileUpdateChange`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileUpdateChange {
    pub path: String,
    pub kind: PatchChangeKind,
    /// A unified diff; for a new file, its content.
    pub diff: String,
}

/// What happens to the file (schema: `PatchChangeKind`, tagged by `"type"`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum PatchChangeKind {
    Add,
    Delete,
    Update {
        /// Set when the file is also renamed. The schema spells it this way.
        #[serde(default)]
        move_path: Option<String>,
    },
}

/// Status of a command, and of a file change (the schema's
/// `PatchApplyStatus` has the same values).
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
    /// The folder the command runs in.
    #[serde(default)]
    pub cwd: Option<String>,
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
            "serverRequest/resolved",
            "thread/tokenUsage/updated",
            "account/rateLimits/updated",
            "thread/archived",
            "thread/unarchived",
            "thread/name/updated",
            "account/login/completed",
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

    #[test]
    fn file_change_decisions_exist_in_schema() {
        if !crate::test_schema::available() {
            return;
        }
        let s = schema(&crate::test_schema::text(
            "FileChangeRequestApprovalResponse.json",
        ));
        let decisions = s["definitions"]["FileChangeApprovalDecision"].to_string();
        for d in [
            ApprovalDecision::Accept,
            ApprovalDecision::AcceptForSession,
            ApprovalDecision::Decline,
            ApprovalDecision::Cancel,
        ] {
            let v = serde_json::to_value(d).unwrap().to_string();
            assert!(decisions.contains(&v), "decision {v} missing");
        }
        // The fields of a changed file, and the kinds of change.
        let s = schema(&crate::test_schema::text("v2/ItemStartedNotification.json"));
        let change = &s["definitions"]["FileUpdateChange"]["properties"];
        for f in ["path", "kind", "diff"] {
            assert!(change.get(f).is_some(), "{f} missing");
        }
        let kinds = s["definitions"]["PatchChangeKind"].to_string();
        for k in ["add", "delete", "update", "move_path"] {
            assert!(kinds.contains(&format!("\"{k}\"")), "{k} missing");
        }
    }

    #[test]
    fn parses_a_file_change_with_its_diff() {
        let n = ServerNotification::parse(
            "item/completed",
            Some(json!({"threadId": "t", "turnId": "r", "item": {
            "type": "fileChange", "id": "f1", "status": "completed",
            "changes": [
                {"path": "/p/a.txt", "kind": {"type": "add"}, "diff": "hello\n"},
                {"path": "/p/b.rs", "kind": {"type": "update", "move_path": null},
                 "diff": "@@ -1 +1 @@\n-old\n+new\n"}
            ]}})),
        )
        .unwrap();
        let ServerNotification::ItemCompleted(n) = n else {
            panic!("not item/completed");
        };
        let ThreadItem::FileChange {
            changes, status, ..
        } = n.item
        else {
            panic!("not a file change");
        };
        assert_eq!(status, Some(CommandStatus::Completed));
        assert_eq!(changes.len(), 2);
        assert_eq!(changes[0].kind, PatchChangeKind::Add);
        assert_eq!(changes[1].kind, PatchChangeKind::Update { move_path: None });
    }

    #[test]
    fn parses_resolved_requests() {
        let n = ServerNotification::parse(
            "serverRequest/resolved",
            Some(json!({"threadId": "t", "requestId": 7})),
        )
        .unwrap();
        assert_eq!(n.thread_id(), Some("t"));
        assert!(matches!(
            n,
            ServerNotification::ServerRequestResolved(RequestResolvedNotification {
                request_id: RequestId::Integer(7),
                ..
            })
        ));
    }

    #[test]
    fn parses_token_usage_and_rate_limits() {
        let n = ServerNotification::parse(
            "thread/tokenUsage/updated",
            Some(json!({"threadId": "t", "turnId": "r", "tokenUsage": {
                "total": {"inputTokens": 100, "cachedInputTokens": 0, "outputTokens": 20,
                          "reasoningOutputTokens": 5, "totalTokens": 120},
                "last": {"inputTokens": 50, "cachedInputTokens": 0, "outputTokens": 10,
                         "reasoningOutputTokens": 0, "totalTokens": 60},
                "modelContextWindow": 200000}})),
        )
        .unwrap();
        assert_eq!(n.thread_id(), Some("t"));
        let n = ServerNotification::parse(
            "account/rateLimits/updated",
            Some(
                json!({"rateLimits": {"primary": {"usedPercent": 12, "windowDurationMins": 300,
                        "resetsAt": 1700000000}, "secondary": null, "planType": "plus"}}),
            ),
        )
        .unwrap();
        let ServerNotification::RateLimitsUpdated(r) = n else {
            panic!("not a rate-limit update");
        };
        assert_eq!(r.rate_limits.primary.unwrap().used_percent, 12);
        assert_eq!(r.rate_limits.plan_type.as_deref(), Some("plus"));
    }

    #[test]
    fn token_usage_fields_exist_in_schema() {
        if !crate::test_schema::available() {
            return;
        }
        let s = schema(&crate::test_schema::text(
            "v2/ThreadTokenUsageUpdatedNotification.json",
        ));
        let usage = &s["definitions"]["ThreadTokenUsage"]["properties"];
        for f in ["total", "last", "modelContextWindow"] {
            assert!(usage.get(f).is_some(), "{f} missing");
        }
        let b = &s["definitions"]["TokenUsageBreakdown"]["properties"];
        for f in [
            "inputTokens",
            "cachedInputTokens",
            "outputTokens",
            "totalTokens",
        ] {
            assert!(b.get(f).is_some(), "{f} missing");
        }
    }

    #[test]
    fn thread_and_login_notifications_match_schema() {
        if !crate::test_schema::available() {
            return;
        }
        let d = &schema(&crate::test_schema::text("ServerNotification.json"))["definitions"];
        for k in ["ThreadArchivedNotification", "ThreadUnarchivedNotification"] {
            assert_eq!(d[k]["required"], json!(["threadId"]), "{k}");
        }
        let name = &d["ThreadNameUpdatedNotification"]["properties"];
        assert!(name.get("threadName").is_some());
        let login = &d["AccountLoginCompletedNotification"]["properties"];
        for f in ["success", "loginId", "error"] {
            assert!(login.get(f).is_some(), "{f} missing");
        }
        let n = ServerNotification::parse(
            "account/login/completed",
            Some(json!({"success": false, "loginId": "l", "error": "denied"})),
        )
        .unwrap();
        assert!(matches!(
            n,
            ServerNotification::AccountLoginCompleted(AccountLoginCompletedNotification {
                success: false,
                ..
            })
        ));
        let n = ServerNotification::parse("thread/name/updated", Some(json!({"threadId": "t"})))
            .unwrap();
        assert_eq!(n.thread_id(), Some("t"));
    }
}
