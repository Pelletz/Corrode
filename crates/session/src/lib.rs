//! App state: what Corrode currently knows about the app-server and the
//! conversation.
//!
//! This crate is plain logic: no processes, no async, no GUI. The app feeds it
//! [`Event`]s and draws whatever is in [`Session`]. That makes it easy to test.

mod conversation;

pub use conversation::{Conversation, Entry, TurnState};

use corrode_protocol::{
    Account, GetAccountResponse, InitializeResponse, Model, ServerNotification,
};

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
    ThreadStarted {
        thread_id: String,
        cwd: String,
        model: String,
    },
    ThreadFailed(String),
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
    /// Something to show in the conversation, e.g. a declined approval.
    Notice {
        thread_id: String,
        text: String,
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
#[derive(Debug, Clone, Default, PartialEq)]
pub enum ThreadState {
    /// No project folder chosen yet.
    #[default]
    NoProject,
    Starting {
        cwd: String,
    },
    Ready(Conversation),
    Failed {
        cwd: String,
        error: String,
    },
}

/// Everything the window shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Session {
    pub connection: Connection,
    pub account: Load<GetAccountResponse>,
    pub models: Load<Vec<Model>>,
    pub thread: ThreadState,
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
            Event::ThreadStarted {
                thread_id,
                cwd,
                model,
            } => self.thread = ThreadState::Ready(Conversation::new(thread_id, cwd, model)),
            Event::ThreadFailed(error) => {
                let cwd = match &self.thread {
                    ThreadState::Starting { cwd } => cwd.clone(),
                    _ => String::new(),
                };
                self.thread = ThreadState::Failed { cwd, error };
            }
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
            Event::Disconnected => self.connection = Connection::Disconnected,
        }
    }

    /// The UI asks for a new thread in `cwd`.
    pub fn start_thread(&mut self, cwd: String) {
        self.thread = ThreadState::Starting { cwd };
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
        assert_eq!(s.thread, ThreadState::NoProject);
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
        s.start_thread("/p".into());
        s.apply(Event::ThreadFailed("nope".into()));
        assert_eq!(
            s.thread,
            ThreadState::Failed {
                cwd: "/p".into(),
                error: "nope".into()
            }
        );
        s.start_thread("/p".into());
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
