//! The requests and notifications milestone 1 needs, with their params and
//! response types. Each block names the schema file it follows.

use crate::{Notification, Request};
use serde::{Deserialize, Serialize};
use serde_json::Value;

// ---------------------------------------------------------------------------
// initialize  (schemas/v1/InitializeParams.json, InitializeResponse.json)
// ---------------------------------------------------------------------------

/// `initialize`: the first request on every connection.
pub enum Initialize {}

impl Request for Initialize {
    const METHOD: &'static str = "initialize";
    type Params = InitializeParams;
    type Response = InitializeResponse;
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InitializeParams {
    pub client_info: ClientInfo,
}

/// Who we are. The app-server uses this e.g. for its user agent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClientInfo {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InitializeResponse {
    /// Absolute path to the server's `$CODEX_HOME`.
    pub codex_home: String,
    /// For example `"unix"` or `"windows"`.
    pub platform_family: String,
    /// For example `"macos"`, `"linux"` or `"windows"`.
    pub platform_os: String,
    pub user_agent: String,
}

/// `initialized`: sent right after the `initialize` response arrived.
pub enum Initialized {}

impl Notification for Initialized {
    const METHOD: &'static str = "initialized";
}

// ---------------------------------------------------------------------------
// account/read  (schemas/v2/GetAccountParams.json, GetAccountResponse.json)
// ---------------------------------------------------------------------------

/// `account/read`: which account the app-server is signed in with.
pub enum AccountRead {}

impl Request for AccountRead {
    const METHOD: &'static str = "account/read";
    type Params = GetAccountParams;
    type Response = GetAccountResponse;
}

// `Default` lets us write `GetAccountParams::default()` for "no options".
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GetAccountParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GetAccountResponse {
    /// `None` means: not signed in.
    #[serde(default)]
    pub account: Option<Account>,
    pub requires_openai_auth: bool,
}

/// The kind of account. In JSON the variant sits in a `"type"` field
/// (`{"type":"chatgpt", ...}`), which serde calls an internally tagged enum.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Account {
    ApiKey,
    #[serde(rename_all = "camelCase")]
    Chatgpt {
        email: Option<String>,
        /// Kept as a string: the schema's list of plans grows often.
        plan_type: String,
        #[serde(default)]
        workspace_name: Option<String>,
    },
    AmazonBedrock,
    Gcp,
    /// Any account type a newer Codex adds that we don't know yet.
    #[serde(other)]
    Unknown,
}

// ---------------------------------------------------------------------------
// account/login/start, account/login/cancel, account/logout
// (schemas/v2/LoginAccount*.json, CancelLoginAccount*.json, LogoutAccount*.json)
// ---------------------------------------------------------------------------

/// `account/login/start`: sign in with ChatGPT in the browser. The
/// app-server opens a local callback, keeps the tokens itself and reports
/// the end with `account/login/completed`. Corrode only opens the URL.
pub enum AccountLoginStart {}

impl Request for AccountLoginStart {
    const METHOD: &'static str = "account/login/start";
    type Params = AccountLoginStartParams;
    type Response = AccountLoginStartResponse;
}

/// How to sign in. Only the browser flow; tagged by `"type"`, so this is
/// sent as `{"type": "chatgpt"}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum AccountLoginStartParams {
    Chatgpt,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum AccountLoginStartResponse {
    /// Open `auth_url` in the browser; `login_id` cancels it again.
    #[serde(rename_all = "camelCase")]
    Chatgpt { auth_url: String, login_id: String },
    /// A sign-in kind Corrode didn't ask for.
    #[serde(other)]
    Other,
}

/// `account/login/cancel`: stop a sign-in that is still waiting.
pub enum AccountLoginCancel {}

impl Request for AccountLoginCancel {
    const METHOD: &'static str = "account/login/cancel";
    type Params = AccountLoginCancelParams;
    type Response = AccountLoginCancelResponse;
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountLoginCancelParams {
    pub login_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccountLoginCancelResponse {
    /// "canceled" or "notFound" (it had finished already).
    pub status: String,
}

/// `account/logout`: the app-server forgets the account. No params.
pub enum AccountLogout {}

impl Request for AccountLogout {
    const METHOD: &'static str = "account/logout";
    type Params = ();
    /// An empty object.
    type Response = serde::de::IgnoredAny;
}

// ---------------------------------------------------------------------------
// model/list  (schemas/v2/ModelListParams.json, ModelListResponse.json)
// ---------------------------------------------------------------------------

/// `model/list`: the models available to this account (paginated).
pub enum ModelList {}

impl Request for ModelList {
    const METHOD: &'static str = "model/list";
    type Params = ModelListParams;
    type Response = ModelListResponse;
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelListParams {
    /// Cursor from the previous page, `None` for the first page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub include_hidden: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelListResponse {
    pub data: Vec<Model>,
    /// `None` means: this was the last page.
    #[serde(default)]
    pub next_cursor: Option<String>,
}

/// One model. Only the fields Corrode shows so far; the schema has more.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    pub id: String,
    pub model: String,
    pub display_name: String,
    pub description: String,
    pub hidden: bool,
    pub is_default: bool,
}

// ---------------------------------------------------------------------------
// account/rateLimits/read  (schemas/v2/GetAccountRateLimitsResponse.json)
// ---------------------------------------------------------------------------

/// `account/rateLimits/read`: how much of the plan's limits is used.
pub enum RateLimitsRead {}

impl Request for RateLimitsRead {
    const METHOD: &'static str = "account/rateLimits/read";
    type Params = GetRateLimitsParams;
    type Response = GetRateLimitsResponse;
}

/// No options: an empty object.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GetRateLimitsParams {}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GetRateLimitsResponse {
    pub rate_limits: RateLimitSnapshot,
}

/// The limits of the plan. Every field may be missing; a rolling update
/// only carries what changed (schema: `RateLimitSnapshot`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RateLimitSnapshot {
    /// The short window, e.g. 5 hours.
    #[serde(default)]
    pub primary: Option<RateLimitWindow>,
    /// The long window, e.g. a week.
    #[serde(default)]
    pub secondary: Option<RateLimitWindow>,
    /// "free", "plus", "pro", ... kept as text, the list keeps growing.
    #[serde(default)]
    pub plan_type: Option<String>,
}

impl RateLimitSnapshot {
    /// Take what a rolling update brings; keep the rest.
    pub fn merge(&mut self, update: RateLimitSnapshot) {
        if update.primary.is_some() {
            self.primary = update.primary;
        }
        if update.secondary.is_some() {
            self.secondary = update.secondary;
        }
        if update.plan_type.is_some() {
            self.plan_type = update.plan_type;
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RateLimitWindow {
    pub used_percent: i32,
    /// How long the window is, in minutes.
    #[serde(default)]
    pub window_duration_mins: Option<i64>,
    /// Unix time in seconds when it starts over.
    #[serde(default)]
    pub resets_at: Option<i64>,
}

// ---------------------------------------------------------------------------
// thread/start  (schemas/v2/ThreadStartParams.json, ThreadStartResponse.json)
// ---------------------------------------------------------------------------

/// `thread/start`: start a new conversation in a project folder.
pub enum ThreadStart {}

impl Request for ThreadStart {
    const METHOD: &'static str = "thread/start";
    type Params = ThreadStartParams;
    type Response = ThreadStartResponse;
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadStartParams {
    /// The project folder Codex works in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    /// Model id from `model/list`; `None` = the server's default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval_policy: Option<ApprovalPolicy>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sandbox: Option<SandboxMode>,
}

/// When Codex has to ask before doing something (schema: `AskForApproval`,
/// we only model the simple string forms).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ApprovalPolicy {
    Untrusted,
    OnRequest,
    Never,
}

/// What Codex may touch on its own (schema: `SandboxMode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SandboxMode {
    ReadOnly,
    WorkspaceWrite,
    DangerFullAccess,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadStartResponse {
    pub thread: Thread,
    /// The model this thread uses.
    pub model: String,
    pub cwd: String,
    /// What the thread may do on its own. `None` if the server leaves it out.
    #[serde(default)]
    pub sandbox: Option<SandboxPolicy>,
    /// When it asks first. Kept loose: besides the simple strings, the
    /// schema has a detailed object form Corrode doesn't use.
    #[serde(default)]
    pub approval_policy: Option<Value>,
}

/// The sandbox in detail, as `turn/start` takes it and `thread/start`
/// reports it (schema: `SandboxPolicy`, tagged by `"type"`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum SandboxPolicy {
    /// Read anything, change nothing.
    #[serde(rename_all = "camelCase")]
    ReadOnly {
        #[serde(default)]
        network_access: bool,
    },
    /// Change files inside the project folder.
    #[serde(rename_all = "camelCase")]
    WorkspaceWrite {
        #[serde(default)]
        network_access: bool,
    },
    /// No sandbox at all.
    DangerFullAccess,
    /// Kinds Corrode doesn't offer (e.g. an external sandbox).
    #[serde(other)]
    Other,
}

/// A conversation. Only the fields Corrode shows; the schema has more.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Thread {
    pub id: String,
    /// Not in the schema: Corrode sets it from which list the thread came
    /// (`thread/list` with `archived: true` or `false`).
    #[serde(skip)]
    pub archived: bool,
    /// A generated title, once Codex has made one.
    #[serde(default)]
    pub name: Option<String>,
    /// The start of the first message.
    #[serde(default)]
    pub preview: String,
    #[serde(default)]
    pub cwd: String,
    /// Unix time in seconds.
    #[serde(default)]
    pub updated_at: i64,
    /// Filled by `thread/resume`, empty in `thread/list`.
    #[serde(default)]
    pub turns: Vec<Turn>,
}

impl Thread {
    /// What to show in a list: the title, or else the preview.
    pub fn title(&self) -> &str {
        match &self.name {
            Some(name) if !name.trim().is_empty() => name,
            _ if !self.preview.trim().is_empty() => &self.preview,
            _ => "New chat",
        }
    }
}

// ---------------------------------------------------------------------------
// thread/list, thread/resume  (schemas/v2/ThreadList*.json, ThreadResume*.json)
// ---------------------------------------------------------------------------

/// `thread/list`: earlier conversations, newest first.
pub enum ThreadList {}

impl Request for ThreadList {
    const METHOD: &'static str = "thread/list";
    type Params = ThreadListParams;
    type Response = ThreadListResponse;
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadListParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archived: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadListResponse {
    pub data: Vec<Thread>,
    #[serde(default)]
    pub next_cursor: Option<String>,
}

/// `thread/resume`: open an earlier conversation, with its history.
pub enum ThreadResume {}

impl Request for ThreadResume {
    const METHOD: &'static str = "thread/resume";
    type Params = ThreadResumeParams;
    type Response = ThreadStartResponse;
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadResumeParams {
    pub thread_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval_policy: Option<ApprovalPolicy>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sandbox: Option<SandboxMode>,
}

/// `thread/delete`: delete a conversation for good (also for other Codex apps).
pub enum ThreadDelete {}

impl Request for ThreadDelete {
    const METHOD: &'static str = "thread/delete";
    type Params = ThreadDeleteParams;
    /// The answer is an empty object.
    type Response = serde::de::IgnoredAny;
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadDeleteParams {
    pub thread_id: String,
}

/// `thread/archive`: move a conversation out of the normal list.
pub enum ThreadArchive {}

impl Request for ThreadArchive {
    const METHOD: &'static str = "thread/archive";
    type Params = ThreadIdParams;
    /// An empty object.
    type Response = serde::de::IgnoredAny;
}

/// `thread/unarchive`: bring an archived conversation back.
pub enum ThreadUnarchive {}

impl Request for ThreadUnarchive {
    const METHOD: &'static str = "thread/unarchive";
    type Params = ThreadIdParams;
    type Response = serde::de::IgnoredAny;
}

/// Params that are only a thread id (`thread/archive`, `thread/unarchive`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadIdParams {
    pub thread_id: String,
}

/// `thread/name/set`: give a conversation a name of the user's choosing.
pub enum ThreadSetName {}

impl Request for ThreadSetName {
    const METHOD: &'static str = "thread/name/set";
    type Params = ThreadSetNameParams;
    type Response = serde::de::IgnoredAny;
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadSetNameParams {
    pub thread_id: String,
    pub name: String,
}

// ---------------------------------------------------------------------------
// turn/start, turn/interrupt  (schemas/v2/TurnStart*.json, TurnInterrupt*.json)
// ---------------------------------------------------------------------------

/// `turn/start`: send a message. Codex answers with notifications.
pub enum TurnStart {}

impl Request for TurnStart {
    const METHOD: &'static str = "turn/start";
    type Params = TurnStartParams;
    type Response = TurnStartResponse;
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnStartParams {
    pub thread_id: String,
    pub input: Vec<UserInput>,
    /// Changes when Codex asks, for this turn and the ones after it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval_policy: Option<ApprovalPolicy>,
    /// Changes the sandbox, for this turn and the ones after it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sandbox_policy: Option<SandboxPolicy>,
}

/// One piece of what the user sends. Only text for now.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum UserInput {
    Text {
        text: String,
    },
    /// Images, files, ... that Corrode can't send yet.
    #[serde(other)]
    Unsupported,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TurnStartResponse {
    pub turn: Turn,
}

/// One round: the user's message and everything Codex does in answer to it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Turn {
    pub id: String,
    pub status: TurnStatus,
    #[serde(default)]
    pub error: Option<TurnError>,
    /// Filled when a thread is resumed; empty while a turn is running.
    #[serde(default)]
    pub items: Vec<crate::ThreadItem>,
    /// How long the turn took, once it's done.
    #[serde(default)]
    pub duration_ms: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TurnStatus {
    InProgress,
    Completed,
    Interrupted,
    Failed,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnError {
    pub message: String,
    #[serde(default)]
    pub additional_details: Option<String>,
}

/// `turn/interrupt`: stop the running turn.
pub enum TurnInterrupt {}

impl Request for TurnInterrupt {
    const METHOD: &'static str = "turn/interrupt";
    type Params = TurnInterruptParams;
    /// The answer is an empty object. `IgnoredAny` accepts anything and keeps nothing.
    type Response = serde::de::IgnoredAny;
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnInterruptParams {
    pub thread_id: String,
    pub turn_id: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    /// Our hand-written method names must exist in the official schema.
    #[test]
    fn method_names_exist_in_schema() {
        if !crate::test_schema::available() {
            return;
        }
        fn methods(schema: &str) -> Vec<String> {
            let v: Value = serde_json::from_str(schema).unwrap();
            v["oneOf"]
                .as_array()
                .unwrap()
                .iter()
                .map(|variant| {
                    variant["properties"]["method"]["enum"][0]
                        .as_str()
                        .unwrap()
                        .to_string()
                })
                .collect()
        }
        let requests = methods(&crate::test_schema::text("ClientRequest.json"));
        for m in [
            Initialize::METHOD,
            AccountRead::METHOD,
            ModelList::METHOD,
            ThreadStart::METHOD,
            TurnStart::METHOD,
            TurnInterrupt::METHOD,
            ThreadList::METHOD,
            ThreadResume::METHOD,
            ThreadDelete::METHOD,
            ThreadArchive::METHOD,
            ThreadUnarchive::METHOD,
            ThreadSetName::METHOD,
            AccountLoginStart::METHOD,
            AccountLoginCancel::METHOD,
            AccountLogout::METHOD,
            RateLimitsRead::METHOD,
        ] {
            assert!(requests.iter().any(|r| r == m), "{m} missing in schema");
        }
        let notifications = methods(&crate::test_schema::text("ClientNotification.json"));
        assert!(notifications.iter().any(|n| n == Initialized::METHOD));
    }

    #[test]
    fn thread_and_login_params_match_schema() {
        if !crate::test_schema::available() {
            return;
        }
        let c = schema(&crate::test_schema::text("ClientRequest.json"));
        let d = &c["definitions"];
        check_fields(&d["ThreadArchiveParams"], &["threadId"], &[]);
        check_fields(&d["ThreadUnarchiveParams"], &["threadId"], &[]);
        check_fields(&d["ThreadSetNameParams"], &["threadId", "name"], &[]);
        check_fields(&d["CancelLoginAccountParams"], &["loginId"], &[]);
        // The browser sign-in is the "chatgpt" kind, and needs nothing else.
        let chatgpt = d["LoginAccountParams"]["oneOf"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["properties"]["type"]["enum"][0] == "chatgpt")
            .expect("no chatgpt sign-in in schema");
        assert_eq!(chatgpt["required"], json!(["type"]));
        assert_eq!(
            serde_json::to_value(AccountLoginStartParams::Chatgpt).unwrap(),
            json!({"type": "chatgpt"})
        );
        let r = schema(&crate::test_schema::text("v2/LoginAccountResponse.json"));
        let chatgpt = r["oneOf"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["properties"]["type"]["enum"][0] == "chatgpt")
            .unwrap();
        check_fields(chatgpt, &["authUrl", "loginId", "type"], &[]);
        let r: AccountLoginStartResponse = serde_json::from_value(
            json!({"type": "chatgpt", "authUrl": "https://x", "loginId": "l"}),
        )
        .unwrap();
        assert!(matches!(r, AccountLoginStartResponse::Chatgpt { .. }));
        let r: AccountLoginStartResponse =
            serde_json::from_value(json!({"type": "apiKey"})).unwrap();
        assert_eq!(r, AccountLoginStartResponse::Other);
    }

    /// Checks one of our hand-written types against the official schema.
    ///
    /// `required`: fields our type always expects (no `Option`). They must be
    /// required in the schema too, otherwise a real answer could lack them.
    /// `optional`: fields we read as `Option`. They must at least exist.
    /// If a newer Codex renames or drops a field, this test fails after
    /// regenerating `schemas/`, before Corrode breaks at runtime.
    fn check_fields(object: &Value, required: &[&str], optional: &[&str]) {
        let props = object["properties"].as_object().expect("no properties");
        let schema_required: Vec<&str> = object["required"]
            .as_array()
            .map(|r| r.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        for f in required {
            assert!(
                props.contains_key(*f),
                "field `{f}` is gone from the schema"
            );
            assert!(
                schema_required.contains(f),
                "field `{f}` is no longer required in the schema"
            );
        }
        for f in optional {
            assert!(
                props.contains_key(*f),
                "field `{f}` is gone from the schema"
            );
        }
    }

    fn schema(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn types_match_schema() {
        if !crate::test_schema::available() {
            return;
        }
        let s = schema(&crate::test_schema::text("v1/InitializeParams.json"));
        check_fields(&s, &["clientInfo"], &[]);
        check_fields(
            &s["definitions"]["ClientInfo"],
            &["name", "version"],
            &["title"],
        );

        let s = schema(&crate::test_schema::text("v1/InitializeResponse.json"));
        check_fields(
            &s,
            &["codexHome", "platformFamily", "platformOs", "userAgent"],
            &[],
        );

        let s = schema(&crate::test_schema::text("v2/GetAccountParams.json"));
        check_fields(&s, &[], &["refreshToken"]);

        let s = schema(&crate::test_schema::text("v2/GetAccountResponse.json"));
        check_fields(&s, &["requiresOpenaiAuth"], &["account"]);
        let chatgpt = s["definitions"]["Account"]["oneOf"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["properties"]["type"]["enum"][0] == "chatgpt")
            .expect("no chatgpt account in schema");
        check_fields(chatgpt, &["email", "planType", "type"], &["workspaceName"]);
        let account_types: Vec<&str> = s["definitions"]["Account"]["oneOf"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v["properties"]["type"]["enum"][0].as_str())
            .collect();
        for t in ["apiKey", "chatgpt", "amazonBedrock", "gcp"] {
            assert!(
                account_types.contains(&t),
                "account type `{t}` is gone from the schema"
            );
        }

        let s = schema(&crate::test_schema::text("v2/ModelListParams.json"));
        check_fields(&s, &[], &["cursor", "includeHidden", "limit"]);

        let s = schema(&crate::test_schema::text("v2/ModelListResponse.json"));
        check_fields(&s, &["data"], &["nextCursor"]);
        check_fields(
            &s["definitions"]["Model"],
            &[
                "id",
                "model",
                "displayName",
                "description",
                "hidden",
                "isDefault",
            ],
            &[],
        );

        let s = schema(&crate::test_schema::text("v2/ThreadStartParams.json"));
        check_fields(&s, &[], &["cwd", "model", "approvalPolicy", "sandbox"]);
        let s = schema(&crate::test_schema::text("v2/ThreadStartResponse.json"));
        check_fields(&s, &["thread", "model", "cwd"], &[]);
        check_fields(&s["definitions"]["Thread"], &["id"], &[]);

        let s = schema(&crate::test_schema::text("v2/TurnStartParams.json"));
        check_fields(&s, &["threadId", "input"], &[]);
        let s = schema(&crate::test_schema::text("v2/TurnStartResponse.json"));
        check_fields(&s, &["turn"], &[]);
        check_fields(
            &s["definitions"]["Turn"],
            &["id", "status"],
            &["error", "durationMs"],
        );
        check_fields(
            &s["definitions"]["TurnError"],
            &["message"],
            &["additionalDetails"],
        );

        let s = schema(&crate::test_schema::text("v2/TurnInterruptParams.json"));
        check_fields(&s, &["threadId", "turnId"], &[]);

        let s = schema(&crate::test_schema::text("v2/ThreadListParams.json"));
        check_fields(&s, &[], &["limit", "cursor", "archived"]);
        let s = schema(&crate::test_schema::text("v2/ThreadListResponse.json"));
        check_fields(&s, &["data"], &["nextCursor"]);
        check_fields(
            &s["definitions"]["Thread"],
            &["id", "preview", "cwd", "updatedAt", "turns"],
            &["name"],
        );
        check_fields(&s["definitions"]["Turn"], &["items"], &[]);

        let s = schema(&crate::test_schema::text("v2/ThreadDeleteParams.json"));
        check_fields(&s, &["threadId"], &[]);

        let s = schema(&crate::test_schema::text("v2/ThreadResumeParams.json"));
        check_fields(&s, &["threadId"], &["approvalPolicy", "sandbox"]);
        let s = schema(&crate::test_schema::text("v2/ThreadResumeResponse.json"));
        check_fields(&s, &["thread", "model", "cwd"], &[]);
    }

    /// The string values we send must be allowed by the schema.
    #[test]
    fn enum_values_match_schema() {
        if !crate::test_schema::available() {
            return;
        }
        let s = schema(&crate::test_schema::text("v2/ThreadStartParams.json"));
        let sandbox = s["definitions"]["SandboxMode"]["enum"].as_array().unwrap();
        for m in [SandboxMode::ReadOnly, SandboxMode::WorkspaceWrite] {
            let v = serde_json::to_value(m).unwrap();
            assert!(sandbox.contains(&v), "{v} not in schema");
        }
        let approval = s["definitions"]["AskForApproval"]["oneOf"][0]["enum"]
            .as_array()
            .unwrap();
        for p in [ApprovalPolicy::OnRequest, ApprovalPolicy::Never] {
            let v = serde_json::to_value(p).unwrap();
            assert!(approval.contains(&v), "{v} not in schema");
        }
        // The sandbox kinds we send in `turn/start`.
        let t = schema(&crate::test_schema::text("v2/TurnStartParams.json"));
        let kinds: Vec<Value> = t["definitions"]["SandboxPolicy"]["oneOf"]
            .as_array()
            .unwrap()
            .iter()
            .map(|k| k["properties"]["type"]["enum"][0].clone())
            .collect();
        for p in [
            SandboxPolicy::ReadOnly {
                network_access: false,
            },
            SandboxPolicy::WorkspaceWrite {
                network_access: false,
            },
            SandboxPolicy::DangerFullAccess,
        ] {
            let v = serde_json::to_value(&p).unwrap();
            assert!(kinds.contains(&v["type"]), "{v} not in schema");
            if let Some(field) = v.as_object().unwrap().keys().find(|k| *k != "type") {
                let kind = t["definitions"]["SandboxPolicy"]["oneOf"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|k| k["properties"]["type"]["enum"][0] == v["type"])
                    .unwrap();
                assert!(
                    kind["properties"].get(field).is_some(),
                    "{field} not in schema"
                );
            }
        }
        let p = &t["properties"];
        assert!(p.get("approvalPolicy").is_some() && p.get("sandboxPolicy").is_some());
    }

    #[test]
    fn rate_limit_fields_exist_in_schema() {
        if !crate::test_schema::available() {
            return;
        }
        let s = schema(&crate::test_schema::text(
            "v2/GetAccountRateLimitsResponse.json",
        ));
        assert!(s["properties"].get("rateLimits").is_some());
        let snap = &s["definitions"]["RateLimitSnapshot"]["properties"];
        for f in ["primary", "secondary", "planType"] {
            assert!(snap.get(f).is_some(), "{f} missing");
        }
        let win = &s["definitions"]["RateLimitWindow"]["properties"];
        for f in ["usedPercent", "windowDurationMins", "resetsAt"] {
            assert!(win.get(f).is_some(), "{f} missing");
        }
    }

    #[test]
    fn thread_titles() {
        let t: Thread = serde_json::from_value(json!({"id": "1", "preview": "say hi"})).unwrap();
        assert_eq!(t.title(), "say hi");
        let t: Thread =
            serde_json::from_value(json!({"id": "1", "name": "Greeting", "preview": "say hi"}))
                .unwrap();
        assert_eq!(t.title(), "Greeting");
    }

    #[test]
    fn turn_start_serializes_like_the_schema() {
        let p = TurnStartParams {
            thread_id: "t".into(),
            input: vec![UserInput::Text { text: "hi".into() }],
            ..Default::default()
        };
        assert_eq!(
            serde_json::to_value(&p).unwrap(),
            json!({"threadId": "t", "input": [{"type": "text", "text": "hi"}]})
        );
        // With a sandbox: tagged by "type", fields in camelCase.
        let p = TurnStartParams {
            approval_policy: Some(ApprovalPolicy::OnRequest),
            sandbox_policy: Some(SandboxPolicy::WorkspaceWrite {
                network_access: false,
            }),
            ..p
        };
        let v = serde_json::to_value(&p).unwrap();
        assert_eq!(v["approvalPolicy"], "on-request");
        assert_eq!(
            v["sandboxPolicy"],
            json!({"type": "workspaceWrite", "networkAccess": false})
        );
        assert_eq!(
            serde_json::to_value(SandboxPolicy::DangerFullAccess).unwrap(),
            json!({"type": "dangerFullAccess"})
        );
    }

    #[test]
    fn initialize_params_are_camel_case() {
        let p = InitializeParams {
            client_info: ClientInfo {
                name: "corrode".into(),
                title: Some("Corrode".into()),
                version: "0.1.0".into(),
            },
        };
        assert_eq!(
            serde_json::to_value(&p).unwrap(),
            json!({"clientInfo": {"name": "corrode", "title": "Corrode", "version": "0.1.0"}})
        );
    }

    #[test]
    fn reads_accounts() {
        let r: GetAccountResponse = serde_json::from_value(json!({
            "account": {"type": "chatgpt", "email": "a@b.c", "planType": "plus"},
            "requiresOpenaiAuth": true
        }))
        .unwrap();
        assert!(
            matches!(r.account, Some(Account::Chatgpt { ref plan_type, .. }) if plan_type == "plus")
        );

        let r: GetAccountResponse =
            serde_json::from_value(json!({"account": null, "requiresOpenaiAuth": true})).unwrap();
        assert_eq!(r.account, None);

        let r: GetAccountResponse = serde_json::from_value(
            json!({"account": {"type": "somethingNew"}, "requiresOpenaiAuth": false}),
        )
        .unwrap();
        assert_eq!(r.account, Some(Account::Unknown));
    }

    #[test]
    fn reads_models_and_ignores_extra_fields() {
        let r: ModelListResponse = serde_json::from_value(json!({
            "data": [{
                "id": "m1", "model": "m1", "displayName": "Model One",
                "description": "d", "hidden": false, "isDefault": true,
                "defaultReasoningEffort": "medium", "supportedReasoningEfforts": []
            }],
            "nextCursor": null
        }))
        .unwrap();
        assert_eq!(r.data[0].display_name, "Model One");
        assert!(r.next_cursor.is_none());
    }
}
