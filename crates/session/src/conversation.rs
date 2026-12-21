//! One conversation (a thread): what was said, what ran, and whether Codex
//! is busy right now.

use std::time::Instant;

use corrode_protocol::{
    CommandStatus, FileUpdateChange, RequestId, ServerNotification, ThreadItem, ThreadTokenUsage,
    Turn, TurnStatus, UserInput,
};

#[derive(Debug, Clone, PartialEq)]
pub struct Conversation {
    pub thread_id: String,
    /// The project folder.
    pub cwd: String,
    pub model: String,
    pub entries: Vec<Entry>,
    pub turn: TurnState,
    /// When the running turn started, for "Working 5s".
    pub turn_started_at: Option<Instant>,
    /// A passing status such as "Reconnecting... 2/5". Not kept in the history.
    pub status_line: Option<String>,
    /// Questions Codex waits on, oldest first.
    pub approvals: Vec<Approval>,
    /// When the user last said no, for the ghost's head shake.
    pub declined_at: Option<Instant>,
    /// Tokens used so far, once the server has told us. In a `Box` (on the
    /// heap): it's big and rarely changes, and keeps `Conversation` small.
    pub tokens: Option<Box<ThreadTokenUsage>>,
}

/// Codex asks before it goes on.
#[derive(Debug, Clone, PartialEq)]
pub struct Approval {
    /// The id of the server's request; our answer goes back with it.
    pub id: RequestId,
    /// The command or file change it is about.
    pub item_id: String,
    pub reason: Option<String>,
    pub kind: ApprovalKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ApprovalKind {
    /// Run a command. `cwd` is where.
    Command {
        command: String,
        cwd: Option<String>,
    },
    /// Change files. The changes themselves are in the matching
    /// [`Entry::FileChange`].
    Files,
}

/// Is Codex working?
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TurnState {
    Idle,
    /// We sent `turn/start` and wait for its id.
    Starting,
    /// Codex is working on the turn with this id.
    Running(String),
}

/// One line in the conversation.
#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    User(String),
    Agent {
        item_id: String,
        text: String,
    },
    Command {
        item_id: String,
        command: String,
        output: String,
        status: CommandStatus,
        exit_code: Option<i32>,
    },
    /// Files Codex changes, each with its diff.
    FileChange {
        item_id: String,
        changes: Vec<FileUpdateChange>,
        status: CommandStatus,
    },
    /// Something Corrode wants to tell the user (stopped, declined, error).
    Notice {
        text: String,
        is_error: bool,
    },
    /// Marks the end of a turn. The window uses it to fold the work into
    /// "Worked for 8s".
    TurnDone {
        duration_ms: Option<i64>,
    },
}

impl Conversation {
    pub fn new(thread_id: String, cwd: String, model: String) -> Self {
        Conversation {
            thread_id,
            cwd,
            model,
            entries: Vec::new(),
            turn: TurnState::Idle,
            turn_started_at: None,
            status_line: None,
            approvals: Vec::new(),
            declined_at: None,
            tokens: None,
        }
    }

    /// Rebuild a conversation from the history `thread/resume` returned.
    pub fn from_history(thread_id: String, cwd: String, model: String, turns: &[Turn]) -> Self {
        let mut c = Conversation::new(thread_id, cwd, model);
        for turn in turns {
            for item in &turn.items {
                match item {
                    ThreadItem::UserMessage { content, .. } => {
                        // `filter_map` keeps only the text parts and unwraps them.
                        let text: Vec<&str> = content
                            .iter()
                            .filter_map(|i| match i {
                                UserInput::Text { text } => Some(text.as_str()),
                                UserInput::Unsupported => None,
                            })
                            .collect();
                        c.entries.push(Entry::User(text.join("\n")));
                    }
                    ThreadItem::AgentMessage { id, text } => c.entries.push(Entry::Agent {
                        item_id: id.clone(),
                        text: text.clone(),
                    }),
                    ThreadItem::CommandExecution {
                        id,
                        command,
                        status,
                        aggregated_output,
                        exit_code,
                        ..
                    } => c.entries.push(Entry::Command {
                        item_id: id.clone(),
                        command: command.clone(),
                        output: aggregated_output.clone().unwrap_or_default(),
                        status: *status,
                        exit_code: *exit_code,
                    }),
                    ThreadItem::FileChange {
                        id,
                        changes,
                        status,
                    } => c.entries.push(Entry::FileChange {
                        item_id: id.clone(),
                        changes: changes.clone(),
                        status: status.unwrap_or(CommandStatus::Completed),
                    }),
                    _ => {}
                }
            }
            if turn.status != TurnStatus::InProgress {
                c.finish_turn(turn);
            }
        }
        c
    }

    pub fn is_busy(&self) -> bool {
        self.turn != TurnState::Idle
    }

    /// The user sends a message. Returns `false` if Codex is still busy.
    pub fn send_message(&mut self, text: String) -> bool {
        if self.is_busy() {
            return false;
        }
        self.entries.push(Entry::User(text));
        self.turn = TurnState::Starting;
        self.turn_started_at = Some(Instant::now());
        true
    }

    /// The answer to our `turn/start` arrived.
    pub fn turn_started(&mut self, turn_id: String) {
        // Only while we're waiting: the turn may have finished already.
        if self.turn == TurnState::Starting {
            self.turn = TurnState::Running(turn_id);
        }
    }

    /// `turn/start` itself failed.
    pub fn turn_failed(&mut self, error: String) {
        self.turn = TurnState::Idle;
        self.turn_started_at = None;
        self.entries.push(Entry::TurnDone { duration_ms: None });
        self.notice(error, true);
    }

    pub fn notice(&mut self, text: impl Into<String>, is_error: bool) {
        self.entries.push(Entry::Notice {
            text: text.into(),
            is_error,
        });
    }

    /// Seconds since the running turn started.
    pub fn elapsed_secs(&self) -> Option<u64> {
        self.turn_started_at.map(|t| t.elapsed().as_secs())
    }

    /// End marker plus a notice for stopped or failed turns.
    fn finish_turn(&mut self, turn: &Turn) {
        // An error that already came as an `error` notification just before.
        let already_shown = |msg: &str, entries: &[Entry]| {
            matches!(
                entries.last(),
                Some(Entry::Notice { text, is_error: true }) if text.starts_with(msg)
            )
        };
        let duration_ms = turn
            .duration_ms
            .or_else(|| self.turn_started_at.map(|t| t.elapsed().as_millis() as i64));
        match turn.status {
            TurnStatus::Interrupted => {
                self.entries.push(Entry::TurnDone { duration_ms });
                self.notice("Stopped.", false);
            }
            TurnStatus::Failed => {
                let msg = turn
                    .error
                    .as_ref()
                    .map(|e| e.message.clone())
                    .unwrap_or_else(|| "The turn failed.".into());
                if already_shown(&msg, &self.entries) {
                    // Keep the error after the end marker, where the window shows it.
                    let error = self.entries.pop();
                    self.entries.push(Entry::TurnDone { duration_ms });
                    self.entries.extend(error);
                } else {
                    self.entries.push(Entry::TurnDone { duration_ms });
                    self.notice(msg, true);
                }
            }
            _ => self.entries.push(Entry::TurnDone { duration_ms }),
        }
    }

    /// Apply a notification from the app-server. Notifications for other
    /// threads are ignored.
    pub fn apply(&mut self, notification: ServerNotification) {
        if notification.thread_id() != Some(self.thread_id.as_str()) {
            return;
        }
        match notification {
            ServerNotification::TurnStarted(n) => self.turn_started(n.turn.id),
            ServerNotification::TurnCompleted(n) => {
                self.finish_turn(&n.turn);
                self.turn = TurnState::Idle;
                self.turn_started_at = None;
                self.status_line = None;
                // Nothing is waiting on an answer once the turn is over.
                self.approvals.clear();
            }
            ServerNotification::ItemStarted(n) => match n.item {
                ThreadItem::AgentMessage { id, text } => {
                    self.agent_text(&id).push_str(&text);
                }
                ThreadItem::CommandExecution { id, command, .. } => {
                    self.command(&id, &command);
                }
                ThreadItem::FileChange {
                    id,
                    changes,
                    status,
                } => self.file_change(id, changes, status),
                // We show the user's own message as soon as they send it.
                _ => {}
            },
            ServerNotification::ItemCompleted(n) => match n.item {
                // The final text is the full answer; it replaces the deltas.
                ThreadItem::AgentMessage { id, text } => *self.agent_text(&id) = text,
                ThreadItem::CommandExecution {
                    id,
                    command,
                    status: new_status,
                    aggregated_output,
                    exit_code: new_exit_code,
                    ..
                } => {
                    if let Entry::Command {
                        output,
                        status,
                        exit_code,
                        ..
                    } = self.command(&id, &command)
                    {
                        *status = new_status;
                        *exit_code = new_exit_code;
                        if let Some(full) = aggregated_output.filter(|o| !o.is_empty()) {
                            *output = full;
                        }
                    }
                }
                ThreadItem::FileChange {
                    id,
                    changes,
                    status,
                } => self.file_change(id, changes, status),
                _ => {}
            },
            ServerNotification::AgentMessageDelta(d) => {
                self.agent_text(&d.item_id).push_str(&d.delta);
            }
            ServerNotification::CommandOutputDelta(d) => {
                if let Entry::Command { output, .. } = self.command(&d.item_id, "") {
                    output.push_str(&d.delta);
                }
            }
            ServerNotification::Error(e) => {
                if e.will_retry {
                    self.status_line = Some(e.error.message);
                } else {
                    self.status_line = None;
                    let mut text = e.error.message;
                    if let Some(details) = e.error.additional_details {
                        text = format!("{text}\n{details}");
                    }
                    self.notice(text, true);
                }
            }
            ServerNotification::ServerRequestResolved(r) => {
                self.approvals.retain(|a| a.id != r.request_id);
            }
            ServerNotification::TokenUsageUpdated(u) => {
                self.tokens = Some(Box::new(u.token_usage));
            }
            // Account-wide, handled by the session.
            ServerNotification::RateLimitsUpdated(_)
            | ServerNotification::ThreadArchived(_)
            | ServerNotification::ThreadUnarchived(_)
            | ServerNotification::ThreadNameUpdated(_)
            | ServerNotification::AccountLoginCompleted(_)
            | ServerNotification::Other(_) => {}
        }
    }

    /// How full the context window is, 0 to 100, if known.
    pub fn context_percent(&self) -> Option<u8> {
        let t = self.tokens.as_ref()?;
        let window = t.model_context_window.filter(|w| *w > 0)?;
        let used = t.last.total_tokens.max(0) as f64 / window as f64;
        Some((used * 100.0).round().clamp(0.0, 100.0) as u8)
    }

    /// The user answered an approval. Returns it, so the caller can send
    /// the answer; `None` if it was already settled.
    pub fn answer(&mut self, id: &RequestId, yes: bool) -> Option<Approval> {
        let pos = self.approvals.iter().position(|a| &a.id == id)?;
        if !yes {
            self.declined_at = Some(Instant::now());
        }
        Some(self.approvals.remove(pos))
    }

    /// Add or update the file-change entry with this id.
    fn file_change(
        &mut self,
        item_id: String,
        changes: Vec<FileUpdateChange>,
        status: Option<CommandStatus>,
    ) {
        let status = status.unwrap_or(CommandStatus::InProgress);
        let existing = self.entries.iter_mut().find_map(|e| match e {
            Entry::FileChange {
                item_id: id,
                changes: c,
                status: s,
            } if *id == item_id => Some((c, s)),
            _ => None,
        });
        match existing {
            Some((c, s)) => {
                if !changes.is_empty() {
                    *c = changes;
                }
                *s = status;
            }
            None => self.entries.push(Entry::FileChange {
                item_id,
                changes,
                status,
            }),
        }
    }

    /// The text of the agent message with this id; created if it's new.
    ///
    /// Returns `&mut String`: a mutable borrow into `self.entries`, so the
    /// caller can change the text in place.
    fn agent_text(&mut self, item_id: &str) -> &mut String {
        let pos = self
            .entries
            .iter()
            .position(|e| matches!(e, Entry::Agent { item_id: id, .. } if id == item_id));
        let pos = pos.unwrap_or_else(|| {
            self.entries.push(Entry::Agent {
                item_id: item_id.to_string(),
                text: String::new(),
            });
            self.entries.len() - 1
        });
        match &mut self.entries[pos] {
            Entry::Agent { text, .. } => text,
            _ => unreachable!("position() only matched agent entries"),
        }
    }

    /// The command entry with this id; created if it's new.
    fn command(&mut self, item_id: &str, command: &str) -> &mut Entry {
        let pos = self
            .entries
            .iter()
            .position(|e| matches!(e, Entry::Command { item_id: id, .. } if id == item_id));
        let pos = pos.unwrap_or_else(|| {
            self.entries.push(Entry::Command {
                item_id: item_id.to_string(),
                command: command.to_string(),
                output: String::new(),
                status: CommandStatus::InProgress,
                exit_code: None,
            });
            self.entries.len() - 1
        });
        &mut self.entries[pos]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn conv() -> Conversation {
        Conversation::new("t".into(), "/p".into(), "m".into())
    }

    fn n(method: &str, params: serde_json::Value) -> ServerNotification {
        ServerNotification::parse(method, Some(params)).unwrap()
    }

    fn turn(status: &str) -> serde_json::Value {
        json!({"threadId": "t", "turn": {"id": "r", "status": status, "items": [],
               "durationMs": 8000,
               "error": if status == "failed" { json!({"message": "boom"}) } else { json!(null) }}})
    }

    #[test]
    fn a_whole_turn() {
        let mut c = conv();
        assert!(c.send_message("hi".into()));
        assert!(!c.send_message("again".into()), "busy while the turn runs");
        assert!(c.elapsed_secs().is_some());
        c.turn_started("r".into());
        assert_eq!(c.turn, TurnState::Running("r".into()));

        let delta = |d: &str| {
            n(
                "item/agentMessage/delta",
                json!({"threadId": "t", "turnId": "r", "itemId": "a", "delta": d}),
            )
        };
        c.apply(delta("Hel"));
        c.apply(delta("lo"));
        assert_eq!(
            c.entries[1],
            Entry::Agent {
                item_id: "a".into(),
                text: "Hello".into()
            }
        );

        c.apply(n(
            "item/completed",
            json!({"threadId": "t", "turnId": "r",
            "item": {"type": "agentMessage", "id": "a", "text": "Hello!"}}),
        ));
        c.apply(n("turn/completed", turn("completed")));
        assert_eq!(c.turn, TurnState::Idle);
        assert_eq!(c.turn_started_at, None);
        assert_eq!(
            c.entries,
            vec![
                Entry::User("hi".into()),
                Entry::Agent {
                    item_id: "a".into(),
                    text: "Hello!".into()
                },
                Entry::TurnDone {
                    duration_ms: Some(8000)
                },
            ]
        );
    }

    #[test]
    fn commands_stream_their_output() {
        let mut c = conv();
        c.apply(n(
            "item/started",
            json!({"threadId": "t", "turnId": "r", "item": {
            "type": "commandExecution", "id": "c", "command": "ls", "cwd": "/p",
            "status": "inProgress"}}),
        ));
        c.apply(n(
            "item/commandExecution/outputDelta",
            json!({"threadId": "t", "turnId": "r", "itemId": "c", "delta": "a\n"}),
        ));
        c.apply(n(
            "item/completed",
            json!({"threadId": "t", "turnId": "r", "item": {
            "type": "commandExecution", "id": "c", "command": "ls", "cwd": "/p",
            "status": "completed", "aggregatedOutput": "a\nb\n", "exitCode": 0}}),
        ));
        assert_eq!(
            c.entries[0],
            Entry::Command {
                item_id: "c".into(),
                command: "ls".into(),
                output: "a\nb\n".into(),
                status: CommandStatus::Completed,
                exit_code: Some(0)
            }
        );
    }

    #[test]
    fn other_threads_are_ignored() {
        let mut c = conv();
        c.apply(n(
            "item/agentMessage/delta",
            json!({"threadId": "other", "turnId": "r", "itemId": "a", "delta": "x"}),
        ));
        assert!(c.entries.is_empty());
    }

    #[test]
    fn stopped_and_failed_turns_leave_a_notice_after_the_marker() {
        let mut c = conv();
        c.send_message("hi".into());
        c.apply(n("turn/completed", turn("interrupted")));
        assert!(matches!(c.entries[1], Entry::TurnDone { .. }));
        assert!(
            matches!(&c.entries[2], Entry::Notice { text, is_error: false } if text == "Stopped.")
        );

        c.send_message("hi".into());
        c.apply(n("turn/completed", turn("failed")));
        assert!(matches!(&c.entries[5], Entry::Notice { text, is_error: true } if text == "boom"));
        assert!(!c.is_busy());
    }

    #[test]
    fn final_error_is_shown_once() {
        let mut c = conv();
        c.send_message("hi".into());
        c.apply(n(
            "error",
            json!({"threadId": "t", "turnId": "r",
            "error": {"message": "boom"}, "willRetry": false}),
        ));
        c.apply(n("turn/completed", turn("failed")));
        assert_eq!(c.entries.len(), 3, "user message + marker + one error");
        assert!(matches!(c.entries[1], Entry::TurnDone { .. }));
        assert!(matches!(c.entries[2], Entry::Notice { is_error: true, .. }));
    }

    #[test]
    fn retrying_errors_only_set_the_status_line() {
        let mut c = conv();
        let err = |retry: bool| {
            n(
                "error",
                json!({"threadId": "t", "turnId": "r",
            "error": {"message": "Reconnecting... 2/5"}, "willRetry": retry}),
            )
        };
        c.apply(err(true));
        assert_eq!(c.status_line.as_deref(), Some("Reconnecting... 2/5"));
        assert!(c.entries.is_empty());
        c.apply(err(false));
        assert_eq!(c.status_line, None);
        assert_eq!(c.entries.len(), 1);
    }

    #[test]
    fn late_turn_start_answer_does_not_revive_a_finished_turn() {
        let mut c = conv();
        c.send_message("hi".into());
        c.apply(n("turn/started", turn("inProgress")));
        c.apply(n("turn/completed", turn("completed")));
        c.turn_started("r".into()); // the response to turn/start comes last
        assert_eq!(c.turn, TurnState::Idle);
    }

    #[test]
    fn rebuilds_history() {
        let turns: Vec<Turn> = serde_json::from_value(json!([
            {"id": "r1", "status": "completed", "durationMs": 21000, "items": [
                {"type": "userMessage", "id": "u", "content": [{"type": "text", "text": "hi"}]},
                {"type": "commandExecution", "id": "c", "command": "ls", "cwd": "/p",
                 "status": "completed", "aggregatedOutput": "a", "exitCode": 0},
                {"type": "agentMessage", "id": "a", "text": "hello"}
            ]},
            {"id": "r2", "status": "failed", "error": {"message": "boom"}, "items": [
                {"type": "userMessage", "id": "u2", "content": [{"type": "text", "text": "again"}]}
            ]}
        ]))
        .unwrap();
        let c = Conversation::from_history("t".into(), "/p".into(), "m".into(), &turns);
        assert_eq!(c.entries.len(), 7);
        assert_eq!(c.entries[0], Entry::User("hi".into()));
        assert!(matches!(
            &c.entries[1],
            Entry::Command {
                exit_code: Some(0),
                ..
            }
        ));
        assert_eq!(
            c.entries[3],
            Entry::TurnDone {
                duration_ms: Some(21000)
            }
        );
        assert!(matches!(
            &c.entries[6],
            Entry::Notice { is_error: true, .. }
        ));
        assert!(!c.is_busy());
    }

    fn approval(id: i64) -> Approval {
        Approval {
            id: RequestId::Integer(id),
            item_id: format!("i{id}"),
            reason: None,
            kind: ApprovalKind::Files,
        }
    }

    #[test]
    fn approvals_are_answered_resolved_and_cleared() {
        let mut c = conv();
        c.send_message("go".into());
        c.apply(n("turn/started", turn("inProgress")));
        c.approvals.push(approval(1));
        c.approvals.push(approval(2));
        c.approvals.push(approval(3));
        // Answering takes it out; a second answer finds nothing.
        assert!(c.answer(&RequestId::Integer(1), true).is_some());
        assert!(c.answer(&RequestId::Integer(1), true).is_none());
        assert!(c.declined_at.is_none());
        // Settled by the server (e.g. the turn was stopped).
        c.apply(n(
            "serverRequest/resolved",
            json!({"threadId": "t", "requestId": 2}),
        ));
        assert_eq!(c.approvals, vec![approval(3)]);
        // A "no" is remembered for the ghost.
        assert!(c.answer(&RequestId::Integer(3), false).is_some());
        assert!(c.declined_at.is_some());
        // The end of the turn clears whatever is left.
        c.approvals.push(approval(4));
        c.apply(n("turn/completed", turn("completed")));
        assert!(c.approvals.is_empty());
    }

    #[test]
    fn file_changes_become_entries() {
        let mut c = conv();
        let item = |status: &str| {
            json!({"threadId": "t", "turnId": "r", "item": {
                "type": "fileChange", "id": "f", "status": status,
                "changes": [{"path": "/p/a.txt", "kind": {"type": "add"}, "diff": "hi\n"}]}})
        };
        c.apply(n("item/started", item("inProgress")));
        c.apply(n("item/completed", item("completed")));
        assert_eq!(c.entries.len(), 1);
        let Entry::FileChange {
            changes, status, ..
        } = &c.entries[0]
        else {
            panic!("not a file change");
        };
        assert_eq!(changes[0].path, "/p/a.txt");
        assert_eq!(*status, CommandStatus::Completed);
    }

    #[test]
    fn context_fill_comes_from_the_last_call() {
        let mut c = conv();
        assert_eq!(c.context_percent(), None);
        let usage = |last: i64| {
            json!({"threadId": "t", "turnId": "r", "tokenUsage": {
                "total": {"inputTokens": 0, "cachedInputTokens": 0, "outputTokens": 0,
                          "reasoningOutputTokens": 0, "totalTokens": 90000},
                "last": {"inputTokens": 0, "cachedInputTokens": 0, "outputTokens": 0,
                         "reasoningOutputTokens": 0, "totalTokens": last},
                "modelContextWindow": 200000}})
        };
        c.apply(n("thread/tokenUsage/updated", usage(50000)));
        assert_eq!(c.context_percent(), Some(25));
        c.apply(n("thread/tokenUsage/updated", usage(250000)));
        assert_eq!(c.context_percent(), Some(100));
    }
}
