//! One conversation (a thread): what was said, what ran, and whether Codex
//! is busy right now.

use corrode_protocol::{CommandStatus, ServerNotification, ThreadItem, TurnStatus};

#[derive(Debug, Clone, PartialEq)]
pub struct Conversation {
    pub thread_id: String,
    /// The project folder.
    pub cwd: String,
    pub model: String,
    pub entries: Vec<Entry>,
    pub turn: TurnState,
    /// A passing status such as "Reconnecting... 2/5". Not kept in the history.
    pub status_line: Option<String>,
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
    /// Something Corrode wants to tell the user (stopped, declined, error).
    Notice {
        text: String,
        is_error: bool,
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
            status_line: None,
        }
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
        self.notice(error, true);
    }

    pub fn notice(&mut self, text: impl Into<String>, is_error: bool) {
        self.entries.push(Entry::Notice {
            text: text.into(),
            is_error,
        });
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
                self.turn = TurnState::Idle;
                self.status_line = None;
                match n.turn.status {
                    TurnStatus::Interrupted => self.notice("Stopped.", false),
                    TurnStatus::Failed => {
                        let msg = n
                            .turn
                            .error
                            .map(|e| e.message)
                            .unwrap_or_else(|| "The turn failed.".into());
                        // The same error often came as an `error` notification
                        // just before. Don't show it twice.
                        let already_shown = matches!(
                            self.entries.last(),
                            Some(Entry::Notice { text, is_error: true }) if text.starts_with(&msg)
                        );
                        if !already_shown {
                            self.notice(msg, true);
                        }
                    }
                    _ => {}
                }
            }
            ServerNotification::ItemStarted(n) => match n.item {
                ThreadItem::AgentMessage { id, text } => {
                    self.agent_text(&id).push_str(&text);
                }
                ThreadItem::CommandExecution { id, command, .. } => {
                    self.command(&id, &command);
                }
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
            ServerNotification::Other(_) => {}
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
               "error": if status == "failed" { json!({"message": "boom"}) } else { json!(null) }}})
    }

    #[test]
    fn a_whole_turn() {
        let mut c = conv();
        assert!(c.send_message("hi".into()));
        assert!(!c.send_message("again".into()), "busy while the turn runs");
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
        assert_eq!(
            c.entries[1],
            Entry::Agent {
                item_id: "a".into(),
                text: "Hello!".into()
            }
        );

        c.apply(n("turn/completed", turn("completed")));
        assert_eq!(c.turn, TurnState::Idle);
        assert_eq!(c.entries.len(), 2);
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
    fn stopped_and_failed_turns_leave_a_notice() {
        let mut c = conv();
        c.send_message("hi".into());
        c.apply(n("turn/completed", turn("interrupted")));
        assert!(
            matches!(&c.entries[1], Entry::Notice { text, is_error: false } if text == "Stopped.")
        );

        c.send_message("hi".into());
        c.apply(n("turn/completed", turn("failed")));
        assert!(matches!(&c.entries[3], Entry::Notice { text, is_error: true } if text == "boom"));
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
        assert_eq!(c.entries.len(), 2, "user message + one error");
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
}
