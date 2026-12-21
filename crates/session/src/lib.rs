//! App state: what Corrode currently knows about the app-server.
//!
//! This crate is plain logic: no processes, no async, no GUI. The app feeds it
//! [`Event`]s and draws whatever is in [`Session`]. That makes it easy to test.
//! Threads, turns, items and approvals come in later milestones.

use corrode_protocol::{Account, GetAccountResponse, InitializeResponse, Model};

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

/// Everything the window shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Session {
    pub connection: Connection,
    pub account: Load<GetAccountResponse>,
    pub models: Load<Vec<Model>>,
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
            Event::Disconnected => self.connection = Connection::Disconnected,
        }
    }
}

/// One line describing the signed-in account, for the window.
pub fn account_label(response: &GetAccountResponse) -> String {
    match &response.account {
        None if response.requires_openai_auth => {
            "Not signed in. Run `codex login` in a terminal.".into()
        }
        None => "No sign-in needed for this provider".into(),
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
        Some(Account::ApiKey) => "API key".into(),
        Some(Account::AmazonBedrock) => "Amazon Bedrock".into(),
        Some(Account::Gcp) => "Google Cloud Vertex AI".into(),
        Some(Account::Unknown) => "Unknown account type".into(),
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
            user_agent: "ua".into(),
        }
    }

    #[test]
    fn starts_loading() {
        let s = Session::default();
        assert_eq!(s.connection, Connection::Starting);
        assert_eq!(s.account, Load::Loading);
        assert_eq!(s.models, Load::Loading);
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
    fn labels() {
        let signed_out = GetAccountResponse {
            account: None,
            requires_openai_auth: true,
        };
        assert!(account_label(&signed_out).contains("codex login"));
        let chatgpt = GetAccountResponse {
            account: Some(Account::Chatgpt {
                email: Some("a@b.c".into()),
                plan_type: "plus".into(),
                workspace_name: None,
            }),
            requires_openai_auth: true,
        };
        assert_eq!(account_label(&chatgpt), "ChatGPT, a@b.c, plan: plus");
    }
}
