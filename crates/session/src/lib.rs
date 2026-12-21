//! App state: what Corrode currently knows about the app-server and the
//! conversation.
//!
//! This crate is plain logic: no processes, no async, no GUI. The app feeds it
//! [`Event`]s and draws whatever is in [`Session`]. That makes it easy to test.

mod conversation;

pub use conversation::{Approval, ApprovalKind, Conversation, Entry, TurnState};

use corrode_protocol::{
    Account, ApprovalPolicy, GetAccountResponse, InitializeResponse, Model, RateLimitSnapshot,
    SandboxPolicy, ServerNotification, Thread,
};

/// What Codex may do in a chat without asking.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Access {
    /// Read the project, change nothing. Anything more needs a yes.
    ReadOnly,
    /// Change files in the project folder; ask for anything beyond it.
    #[default]
    Workspace,
    /// Everything, everywhere, never asks.
    Full,
}

impl Access {
    pub const ALL: [Access; 3] = [Access::ReadOnly, Access::Workspace, Access::Full];

    pub fn label(self) -> &'static str {
        match self {
            Access::ReadOnly => "Read-only",
            Access::Workspace => "Workspace",
            Access::Full => "Full access",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Access::ReadOnly => "Reads the project. Asks before changing anything.",
            Access::Workspace => "Changes files in the project. Asks for anything else.",
            Access::Full => "Runs anything, anywhere, without asking.",
        }
    }

    /// The sandbox for `turn/start`. No network in the first two, like the
    /// Codex defaults.
    pub fn sandbox(self) -> SandboxPolicy {
        match self {
            Access::ReadOnly => SandboxPolicy::ReadOnly {
                network_access: false,
            },
            Access::Workspace => SandboxPolicy::WorkspaceWrite {
                network_access: false,
            },
            Access::Full => SandboxPolicy::DangerFullAccess,
        }
    }

    /// When Codex asks first.
    pub fn approval_policy(self) -> ApprovalPolicy {
        match self {
            Access::ReadOnly | Access::Workspace => ApprovalPolicy::OnRequest,
            Access::Full => ApprovalPolicy::Never,
        }
    }

    /// Read back what the server says a thread uses.
    pub fn from_sandbox(sandbox: Option<&SandboxPolicy>) -> Option<Access> {
        match sandbox? {
            SandboxPolicy::ReadOnly { .. } => Some(Access::ReadOnly),
            SandboxPolicy::WorkspaceWrite { .. } => Some(Access::Workspace),
            SandboxPolicy::DangerFullAccess => Some(Access::Full),
            SandboxPolicy::Other => None,
        }
    }
}

/// Something that happened in the background.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Handshake done.
    Connected(InitializeResponse),
    /// The app-server could not be started or the handshake failed.
    ConnectFailed(String),
    AccountLoaded(GetAccountResponse),
    AccountFailed(String),
    ModelsLoaded(Vec<Model>),
    ModelsFailed(String),
    /// The plan's limits, from `account/rateLimits/read`.
    RateLimitsLoaded(RateLimitSnapshot),
    ThreadStarted {
        thread_id: String,
        cwd: String,
        model: String,
    },
    /// An earlier conversation was opened again, with its history.
    ThreadResumed {
        thread: Thread,
        cwd: String,
        model: String,
        /// What the server says the thread may do, if it says.
        access: Option<Access>,
    },
    ThreadFailed(String),
    /// The list of earlier conversations for the sidebar.
    ThreadsLoaded(Vec<Thread>),
    ThreadsFailed(String),
    /// A conversation was deleted.
    ThreadDeleted(String),
    /// Deleting a conversation didn't work.
    DeleteFailed(String),
    ThreadArchived(String),
    ThreadArchiveFailed(String),
    ThreadUnarchiveFailed(String),
    ThreadRenamed {
        thread_id: String,
        name: Option<String>,
    },
    ThreadRenameFailed(String),
    LoginStarted {
        auth_url: String,
        login_id: String,
    },
    LoginFailed(String),
    LoginCompleted {
        success: bool,
        error: Option<String>,
    },
    /// The answer to `turn/start`.
    TurnStarted {
        thread_id: String,
        turn_id: String,
    },
    TurnFailed {
        thread_id: String,
        error: String,
    },
    /// A notification from the app-server.
    Server(ServerNotification),
    /// Something to show in the conversation.
    Notice {
        thread_id: String,
        text: String,
    },
    /// Codex asks for a yes before it goes on.
    ApprovalRequested {
        thread_id: String,
        approval: Approval,
    },
    /// The app-server went away.
    Disconnected,
}

/// A value that is fetched in the background: still loading, there, or failed.
/// Generic over `T`, so one type covers account, models and later more.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Load<T> {
    #[default]
    Loading,
    Ready(T),
    Failed(String),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub enum Connection {
    #[default]
    Starting,
    Connected(InitializeResponse),
    Failed(String),
    Disconnected,
}

/// The conversation part of the window.
#[derive(Debug, Clone, PartialEq)]
pub enum ThreadState {
    /// A new chat: nothing sent yet, so no thread exists on the server.
    Draft {
        cwd: Option<String>,
    },
    /// `thread/start` or `thread/resume` is on its way. `pending` is the first
    /// message, sent as soon as the thread exists.
    Starting {
        cwd: String,
        pending: Option<String>,
    },
    Ready(Conversation),
    Failed {
        cwd: String,
        error: String,
    },
}

// `Default` by hand, because the default variant has a field.
impl Default for ThreadState {
    fn default() -> Self {
        ThreadState::Draft { cwd: None }
    }
}

/// Everything the window shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Session {
    pub connection: Connection,
    pub account: Load<GetAccountResponse>,
    pub models: Load<Vec<Model>>,
    pub thread: ThreadState,
    /// Earlier conversations, newest first.
    pub threads: Load<Vec<Thread>>,
    /// A problem with the conversation list to show in the sidebar.
    pub sidebar_error: Option<String>,
    /// What Codex may do in the chat on screen. Sent with every message, so
    /// a change applies from the next message on.
    pub access: Access,
    /// How much of the plan's limits is used, if known.
    pub rate_limits: Option<RateLimitSnapshot>,
}

impl Session {
    /// Apply one event. `&mut self`: this changes the session in place.
    pub fn apply(&mut self, event: Event) {
        match event {
            Event::Connected(info) => self.connection = Connection::Connected(info),
            Event::ConnectFailed(e) => {
                self.connection = Connection::Failed(e.clone());
                // Without a connection nothing else will arrive.
                self.account = Load::Failed(e.clone());
                self.models = Load::Failed(e);
            }
            Event::AccountLoaded(a) => self.account = Load::Ready(a),
            Event::AccountFailed(e) => self.account = Load::Failed(e),
            Event::ModelsLoaded(m) => self.models = Load::Ready(m),
            Event::ModelsFailed(e) => self.models = Load::Failed(e),
            Event::RateLimitsLoaded(r) => self.rate_limits = Some(r),
            Event::ThreadStarted {
                thread_id,
                cwd,
                model,
            } => {
                let mut c = Conversation::new(thread_id, cwd, model);
                // The first message was typed before the thread existed.
                if let ThreadState::Starting {
                    pending: Some(text),
                    ..
                } = &self.thread
                {
                    c.send_message(text.clone());
                }
                self.thread = ThreadState::Ready(c);
            }
            Event::ThreadResumed {
                thread,
                cwd,
                model,
                access,
            } => {
                self.access = access.unwrap_or_default();
                self.thread = ThreadState::Ready(Conversation::from_history(
                    thread.id,
                    cwd,
                    model,
                    &thread.turns,
                ));
            }
            Event::ThreadFailed(error) => {
                let cwd = self.cwd().unwrap_or_default().to_string();
                self.thread = ThreadState::Failed { cwd, error };
            }
            Event::ThreadsLoaded(threads) => self.threads = Load::Ready(threads),
            Event::ThreadDeleted(id) => {
                if let Load::Ready(list) = &mut self.threads {
                    // `retain` keeps only the elements for which this is true.
                    list.retain(|t| t.id != id);
                }
                // The open chat was deleted: back to a new chat in its folder.
                if self.thread_id() == Some(id.as_str()) {
                    let cwd = self.cwd().map(String::from);
                    self.new_chat(cwd);
                }
                self.sidebar_error = None;
            }
            Event::DeleteFailed(e) => self.sidebar_error = Some(format!("Could not delete: {e}")),
            Event::ThreadArchived(id) => {
                if let Load::Ready(list) = &mut self.threads {
                    list.retain(|t| t.id != id);
                }
                if self.thread_id() == Some(id.as_str()) {
                    let cwd = self.cwd().map(String::from);
                    self.new_chat(cwd);
                }
                self.sidebar_error = None;
            }
            Event::ThreadArchiveFailed(e) => {
                self.sidebar_error = Some(format!("Could not archive: {e}"));
            }
            Event::ThreadUnarchiveFailed(e) => {
                self.sidebar_error = Some(format!("Could not unarchive: {e}"));
            }
            Event::ThreadRenamed { thread_id, name } => {
                if let Load::Ready(list) = &mut self.threads {
                    if let Some(thread) = list.iter_mut().find(|t| t.id == thread_id) {
                        thread.name = name;
                    }
                }
                self.sidebar_error = None;
            }
            Event::ThreadRenameFailed(e) => {
                self.sidebar_error = Some(format!("Could not rename: {e}"));
            }
            Event::LoginStarted { .. } | Event::LoginFailed(_) | Event::LoginCompleted { .. } => {}
            Event::ThreadsFailed(e) => self.threads = Load::Failed(e),
            Event::TurnStarted { thread_id, turn_id } => {
                if let Some(c) = self.conversation_mut(&thread_id) {
                    c.turn_started(turn_id);
                }
            }
            Event::TurnFailed { thread_id, error } => {
                if let Some(c) = self.conversation_mut(&thread_id) {
                    c.turn_failed(error);
                }
            }
            Event::Server(ServerNotification::RateLimitsUpdated(u)) => {
                // A rolling update: merge what it brings into what we know.
                self.rate_limits
                    .get_or_insert_with(RateLimitSnapshot::default)
                    .merge(u.rate_limits);
            }
            Event::Server(ServerNotification::ThreadArchived(n)) => {
                if let Load::Ready(list) = &mut self.threads {
                    list.retain(|t| t.id != n.thread_id);
                }
            }
            Event::Server(ServerNotification::ThreadNameUpdated(n)) => {
                if let Load::Ready(list) = &mut self.threads {
                    if let Some(thread) = list.iter_mut().find(|t| t.id == n.thread_id) {
                        thread.name = n.thread_name;
                    }
                }
            }
            Event::Server(ServerNotification::AccountLoginCompleted(n)) => {
                if n.success {
                    self.sidebar_error = None;
                } else if let Some(error) = n.error {
                    self.sidebar_error = Some(format!("Sign-in failed: {error}"));
                }
            }
            Event::Server(n) => {
                if let ThreadState::Ready(c) = &mut self.thread {
                    c.apply(n);
                }
            }
            Event::Notice { thread_id, text } => {
                if let Some(c) = self.conversation_mut(&thread_id) {
                    c.notice(text, false);
                }
            }
            Event::ApprovalRequested {
                thread_id,
                approval,
            } => {
                if let Some(c) = self.conversation_mut(&thread_id) {
                    c.approvals.push(approval);
                }
            }
            Event::Disconnected => self.connection = Connection::Disconnected,
        }
    }

    /// A fresh, empty chat, optionally already in a folder.
    /// The chat on screen, if one is open.
    pub fn conversation(&self) -> Option<&Conversation> {
        match &self.thread {
            ThreadState::Ready(c) => Some(c),
            _ => None,
        }
    }

    pub fn new_chat(&mut self, cwd: Option<String>) {
        self.thread = ThreadState::Draft { cwd };
        // Full access is a choice for one chat, never carried into the next.
        if self.access == Access::Full {
            self.access = Access::default();
        }
    }

    /// The UI asks for a new thread in `cwd`, maybe with a first message.
    pub fn start_thread(&mut self, cwd: String, pending: Option<String>) {
        self.thread = ThreadState::Starting { cwd, pending };
    }

    /// The UI opens an earlier conversation.
    pub fn resume(&mut self, thread: &Thread) {
        self.thread = ThreadState::Starting {
            cwd: thread.cwd.clone(),
            pending: None,
        };
    }

    /// The project folder of what's on screen, if there is one.
    pub fn cwd(&self) -> Option<&str> {
        match &self.thread {
            ThreadState::Draft { cwd } => cwd.as_deref(),
            ThreadState::Starting { cwd, .. } | ThreadState::Failed { cwd, .. } => Some(cwd),
            ThreadState::Ready(c) => Some(&c.cwd),
        }
    }

    /// The id of the open conversation, if any.
    pub fn thread_id(&self) -> Option<&str> {
        match &self.thread {
            ThreadState::Ready(c) => Some(&c.thread_id),
            _ => None,
        }
    }

    /// Earlier conversations, or nothing while loading.
    pub fn thread_list(&self) -> &[Thread] {
        match &self.threads {
            Load::Ready(t) => t,
            _ => &[],
        }
    }

    /// The open conversation, if its id matches. `Option<&mut ..>`: maybe
    /// nothing, maybe a mutable borrow into `self`.
    fn conversation_mut(&mut self, thread_id: &str) -> Option<&mut Conversation> {
        match &mut self.thread {
            ThreadState::Ready(c) if c.thread_id == thread_id => Some(c),
            _ => None,
        }
    }

    /// The models to offer, or an empty list while loading.
    pub fn model_list(&self) -> &[Model] {
        match &self.models {
            Load::Ready(m) => m,
            _ => &[],
        }
    }
}

/// Short description of the account for the top bar, without the email.
pub fn account_short(response: &GetAccountResponse) -> String {
    match &response.account {
        None if response.requires_openai_auth => "Not signed in".into(),
        None => "No sign-in needed".into(),
        Some(Account::Chatgpt { plan_type, .. }) => format!("ChatGPT · {}", capitalize(plan_type)),
        Some(Account::ApiKey) => "API key".into(),
        Some(Account::AmazonBedrock) => "Amazon Bedrock".into(),
        Some(Account::Gcp) => "Google Cloud Vertex AI".into(),
        Some(Account::Unknown) => "Signed in".into(),
    }
}

/// Long description of the account, for a tooltip.
pub fn account_label(response: &GetAccountResponse) -> String {
    match &response.account {
        None if response.requires_openai_auth => {
            "Not signed in. Run `codex login` in a terminal.".into()
        }
        Some(Account::Chatgpt {
            email,
            plan_type,
            workspace_name,
        }) => {
            let mut s = format!("ChatGPT, {}", email.as_deref().unwrap_or("(no email)"));
            s.push_str(&format!(", plan: {plan_type}"));
            if let Some(w) = workspace_name {
                s.push_str(&format!(", workspace: {w}"));
            }
            s
        }
        _ => account_short(response),
    }
}

/// The Codex version, read from the user agent (`"corrode/0.179.0 (...)"`).
pub fn codex_version(info: &InitializeResponse) -> Option<&str> {
    // `?` on an Option: return `None` early if a step finds nothing.
    info.user_agent.split_whitespace().next()?.split('/').nth(1)
}

fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info() -> InitializeResponse {
        InitializeResponse {
            codex_home: "/home/x/.codex".into(),
            platform_family: "unix".into(),
            platform_os: "macos".into(),
            user_agent:
                "corrode/0.179.0 (Mac OS 27.2.1; arm64) Apple_Terminal/488.9 (corrode; 0.1.0)"
                    .into(),
        }
    }

    #[test]
    fn starts_loading() {
        let s = Session::default();
        assert_eq!(s.connection, Connection::Starting);
        assert_eq!(s.account, Load::Loading);
        assert_eq!(s.models, Load::Loading);
        assert_eq!(s.thread, ThreadState::Draft { cwd: None });
    }

    #[test]
    fn events_fill_the_session() {
        let mut s = Session::default();
        s.apply(Event::Connected(info()));
        s.apply(Event::ModelsLoaded(vec![]));
        s.apply(Event::AccountFailed("boom".into()));
        assert_eq!(s.connection, Connection::Connected(info()));
        assert_eq!(s.models, Load::Ready(vec![]));
        assert_eq!(s.account, Load::Failed("boom".into()));
    }

    #[test]
    fn failed_connect_fails_everything() {
        let mut s = Session::default();
        s.apply(Event::ConnectFailed("no codex".into()));
        assert!(matches!(s.account, Load::Failed(_)));
        assert!(matches!(s.models, Load::Failed(_)));
    }

    #[test]
    fn thread_lifecycle() {
        let mut s = Session::default();
        s.start_thread("/p".into(), None);
        s.apply(Event::ThreadFailed("nope".into()));
        assert_eq!(
            s.thread,
            ThreadState::Failed {
                cwd: "/p".into(),
                error: "nope".into()
            }
        );
        s.start_thread("/p".into(), None);
        s.apply(Event::ThreadStarted {
            thread_id: "t".into(),
            cwd: "/p".into(),
            model: "m".into(),
        });
        assert!(matches!(s.thread, ThreadState::Ready(_)));
        // Events for another thread change nothing.
        s.apply(Event::Notice {
            thread_id: "old".into(),
            text: "x".into(),
        });
        let ThreadState::Ready(c) = &s.thread else {
            unreachable!()
        };
        assert!(c.entries.is_empty());
    }

    #[test]
    fn first_message_waits_for_the_thread() {
        let mut s = Session::default();
        s.new_chat(Some("/p".into()));
        assert_eq!(s.cwd(), Some("/p"));
        s.start_thread("/p".into(), Some("hi".into()));
        s.apply(Event::ThreadStarted {
            thread_id: "t".into(),
            cwd: "/p".into(),
            model: "m".into(),
        });
        let ThreadState::Ready(c) = &s.thread else {
            unreachable!()
        };
        assert_eq!(c.entries, vec![Entry::User("hi".into())]);
        assert_eq!(c.turn, TurnState::Starting);
    }

    #[test]
    fn deleting_the_open_chat_starts_a_new_one() {
        let mut s = Session::default();
        let t = Thread {
            id: "t".into(),
            archived: false,
            name: None,
            preview: String::new(),
            cwd: "/p".into(),
            updated_at: 0,
            turns: vec![],
        };
        s.apply(Event::ThreadsLoaded(vec![t]));
        s.apply(Event::ThreadStarted {
            thread_id: "t".into(),
            cwd: "/p".into(),
            model: "m".into(),
        });
        s.apply(Event::ThreadDeleted("t".into()));
        assert!(s.thread_list().is_empty());
        assert_eq!(
            s.thread,
            ThreadState::Draft {
                cwd: Some("/p".into())
            }
        );
    }

    #[test]
    fn labels() {
        let signed_out = GetAccountResponse {
            account: None,
            requires_openai_auth: true,
        };
        assert!(account_label(&signed_out).contains("codex login"));
        assert_eq!(account_short(&signed_out), "Not signed in");
        let chatgpt = GetAccountResponse {
            account: Some(Account::Chatgpt {
                email: Some("a@b.c".into()),
                plan_type: "free".into(),
                workspace_name: None,
            }),
            requires_openai_auth: true,
        };
        assert_eq!(account_label(&chatgpt), "ChatGPT, a@b.c, plan: free");
        assert_eq!(account_short(&chatgpt), "ChatGPT · Free");
        assert!(!account_short(&chatgpt).contains('@'));
    }

    #[test]
    fn reads_codex_version() {
        assert_eq!(codex_version(&info()), Some("0.179.0"));
    }
}
