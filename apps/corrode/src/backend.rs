//! The background thread that talks to the app-server.
//!
//! Two channels connect it to the window:
//! - [`Command`]s go from the window to here (start a thread, send, stop),
//! - [`Event`]s go from here to the window.

use std::sync::Arc;
use std::sync::mpsc::Sender;

use corrode_protocol::{
    AccountRead, ApprovalDecision, ApprovalPolicy, ApprovalResponse, ClientInfo, GetAccountParams,
    Model, ModelList, ModelListParams, SandboxMode, ServerNotification, ServerRequest,
    ThreadDelete, ThreadDeleteParams, ThreadList, ThreadListParams, ThreadResume,
    ThreadResumeParams, ThreadStart, ThreadStartParams, TurnInterrupt, TurnInterruptParams,
    TurnStart, TurnStartParams, UserInput,
};
use corrode_rpc::{AppServer, METHOD_NOT_FOUND, RpcError, ServerMessage};
use corrode_session::Event;
use eframe::egui;
use tokio::sync::mpsc;

/// What the window asks the background thread to do.
#[derive(Debug, Clone)]
pub enum Command {
    /// Start a thread and, if given, send the first message right away.
    StartThread {
        cwd: String,
        model: Option<String>,
        first_message: Option<String>,
    },
    /// Open an earlier conversation.
    Resume {
        thread_id: String,
    },
    SendMessage {
        thread_id: String,
        text: String,
    },
    Interrupt {
        thread_id: String,
        turn_id: String,
    },
    /// Delete a conversation for good.
    Delete {
        thread_id: String,
    },
}

/// The window's handle to the background thread.
pub struct Backend {
    commands: mpsc::UnboundedSender<Command>,
}

impl Backend {
    /// Start the background thread. Returns right away.
    pub fn start(events: Sender<Event>, ctx: egui::Context) -> Self {
        // A tokio channel: the window sends without waiting (`send` is not
        // async), the background side `.await`s new commands.
        let (commands_tx, commands_rx) = mpsc::unbounded_channel();
        // `move` hands ownership of everything the closure uses to the new thread.
        std::thread::spawn(move || {
            // A single-threaded tokio runtime is plenty for one connection.
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("could not start the tokio runtime");
            runtime.block_on(run(Ui { events, ctx }, commands_rx));
        });
        Backend {
            commands: commands_tx,
        }
    }

    pub fn send(&self, command: Command) {
        // Fails only if the background thread is gone; the window shows that already.
        let _ = self.commands.send(command);
    }
}

/// Sends events to the window and wakes it up. `Clone`, so every background
/// task can have its own copy.
#[derive(Clone)]
struct Ui {
    events: Sender<Event>,
    ctx: egui::Context,
}

impl Ui {
    fn send(&self, event: Event) {
        let _ = self.events.send(event);
        // Redraw now, not on the next mouse move.
        self.ctx.request_repaint();
    }
}

/// Which program to start. `codex` from PATH unless `CORRODE_CODEX` says otherwise.
fn codex_program() -> String {
    std::env::var("CORRODE_CODEX").unwrap_or_else(|_| "codex".to_string())
}

async fn run(ui: Ui, mut commands: mpsc::UnboundedReceiver<Command>) {
    let program = codex_program();
    let (server, mut messages) = match AppServer::spawn(&program) {
        Ok(started) => started,
        Err(e) => {
            ui.send(Event::ConnectFailed(format!(
                "{e}. Is Codex installed? Set CORRODE_CODEX to its path if it's not on your PATH."
            )));
            return;
        }
    };

    let client_info = ClientInfo {
        name: "corrode".into(),
        title: Some("Corrode".into()),
        // `env!` reads the version from Cargo.toml at compile time.
        version: env!("CARGO_PKG_VERSION").into(),
    };
    match server.initialize(client_info).await {
        Ok(info) => ui.send(Event::Connected(info)),
        Err(e) => {
            ui.send(Event::ConnectFailed(e.to_string()));
            return;
        }
    }

    match server
        .client()
        .request::<AccountRead>(&GetAccountParams::default())
        .await
    {
        Ok(account) => ui.send(Event::AccountLoaded(account)),
        Err(e) => ui.send(Event::AccountFailed(e.to_string())),
    }

    match all_models(&server).await {
        Ok(models) => ui.send(Event::ModelsLoaded(models)),
        Err(e) => ui.send(Event::ModelsFailed(e.to_string())),
    }

    refresh_threads(&server, &ui).await;

    // `Arc` so each command can run as its own task while this loop keeps
    // reading notifications. Otherwise a slow request would hold up the stream.
    let server = Arc::new(server);
    loop {
        // `select!` waits on both channels and runs whichever is ready first.
        tokio::select! {
            Some(command) = commands.recv() => {
                tokio::spawn(handle_command(Arc::clone(&server), ui.clone(), command));
            }
            message = messages.recv() => match message {
                Some(message) => handle_server_message(&server, &ui, message),
                None => break, // the app-server is gone
            },
        }
    }
    ui.send(Event::Disconnected);
}

async fn handle_command(server: Arc<AppServer>, ui: Ui, command: Command) {
    let client = server.client();
    match command {
        Command::StartThread {
            cwd,
            model,
            first_message,
        } => {
            let params = ThreadStartParams {
                cwd: Some(cwd),
                model,
                // Until approvals exist in Corrode (milestone 3), Codex may
                // only read the project. Anything more gets declined.
                approval_policy: Some(ApprovalPolicy::OnRequest),
                sandbox: Some(SandboxMode::ReadOnly),
            };
            match client.request::<ThreadStart>(&params).await {
                Ok(r) => {
                    let thread_id = r.thread.id;
                    ui.send(Event::ThreadStarted {
                        thread_id: thread_id.clone(),
                        cwd: r.cwd,
                        model: r.model,
                    });
                    if let Some(text) = first_message {
                        send_message(&server, &ui, thread_id, text).await;
                    }
                    refresh_threads(&server, &ui).await;
                }
                Err(e) => ui.send(Event::ThreadFailed(e.to_string())),
            }
        }
        Command::Resume { thread_id } => {
            let params = ThreadResumeParams {
                thread_id,
                approval_policy: Some(ApprovalPolicy::OnRequest),
                sandbox: Some(SandboxMode::ReadOnly),
            };
            match client.request::<ThreadResume>(&params).await {
                Ok(r) => ui.send(Event::ThreadResumed {
                    thread: r.thread,
                    cwd: r.cwd,
                    model: r.model,
                }),
                Err(e) => ui.send(Event::ThreadFailed(e.to_string())),
            }
        }
        Command::SendMessage { thread_id, text } => {
            send_message(&server, &ui, thread_id, text).await;
        }
        Command::Delete { thread_id } => {
            let params = ThreadDeleteParams {
                thread_id: thread_id.clone(),
            };
            match client.request::<ThreadDelete>(&params).await {
                Ok(_) => {
                    ui.send(Event::ThreadDeleted(thread_id));
                    refresh_threads(&server, &ui).await;
                }
                Err(e) => ui.send(Event::DeleteFailed(e.to_string())),
            }
        }
        Command::Interrupt { thread_id, turn_id } => {
            let params = TurnInterruptParams {
                thread_id: thread_id.clone(),
                turn_id,
            };
            if let Err(e) = client.request::<TurnInterrupt>(&params).await {
                ui.send(Event::Notice {
                    thread_id,
                    text: format!("Could not stop: {e}"),
                });
            }
        }
    }
}

async fn send_message(server: &AppServer, ui: &Ui, thread_id: String, text: String) {
    let params = TurnStartParams {
        thread_id: thread_id.clone(),
        input: vec![UserInput::Text { text }],
    };
    match server.client().request::<TurnStart>(&params).await {
        Ok(r) => ui.send(Event::TurnStarted {
            thread_id,
            turn_id: r.turn.id,
        }),
        Err(e) => ui.send(Event::TurnFailed {
            thread_id,
            error: e.to_string(),
        }),
    }
}

/// Reload the sidebar's list of conversations.
async fn refresh_threads(server: &AppServer, ui: &Ui) {
    let params = ThreadListParams {
        limit: Some(50),
        ..Default::default()
    };
    match server.client().request::<ThreadList>(&params).await {
        Ok(r) => ui.send(Event::ThreadsLoaded(r.data)),
        Err(e) => ui.send(Event::ThreadsFailed(e.to_string())),
    }
}

fn handle_server_message(server: &Arc<AppServer>, ui: &Ui, message: ServerMessage) {
    match message {
        ServerMessage::Notification { method, params } => {
            match ServerNotification::parse(&method, params) {
                Ok(ServerNotification::Other(_)) => {} // not shown yet
                Ok(n) => {
                    // A finished turn may have given the thread a title.
                    if matches!(n, ServerNotification::TurnCompleted(_)) {
                        let (server, ui) = (Arc::clone(server), ui.clone());
                        tokio::spawn(async move { refresh_threads(&server, &ui).await });
                    }
                    ui.send(Event::Server(n));
                }
                Err(e) => eprintln!("corrode: could not read {method}: {e}"),
            }
        }
        ServerMessage::Request { id, method, params } => {
            let client = server.client();
            let answer = match ServerRequest::parse(&method, params) {
                // Approvals come in milestone 3. Until then: decline, and say so.
                Ok(ServerRequest::CommandApproval(p)) => {
                    let what = p.command.unwrap_or_else(|| "a command".into());
                    ui.send(Event::Notice {
                        thread_id: p.thread_id,
                        text: format!(
                            "Codex asked to run `{what}` with more rights. Corrode can't approve that yet, so it was declined."
                        ),
                    });
                    client.respond(&id, &decline())
                }
                Ok(ServerRequest::FileChangeApproval(p)) => {
                    ui.send(Event::Notice {
                        thread_id: p.thread_id,
                        text: "Codex asked to change files. Corrode can't approve that yet, so it was declined.".into(),
                    });
                    client.respond(&id, &decline())
                }
                Ok(ServerRequest::Other(_)) | Err(_) => client.respond_error(
                    &id,
                    METHOD_NOT_FOUND,
                    &format!("Corrode doesn't support {method} yet"),
                ),
            };
            if let Err(e) = answer {
                eprintln!("corrode: could not answer {method}: {e}");
            }
        }
    }
}

fn decline() -> ApprovalResponse {
    ApprovalResponse {
        decision: ApprovalDecision::Decline,
    }
}

/// `model/list` is paginated: keep asking with `nextCursor` until it's `None`.
async fn all_models(server: &AppServer) -> Result<Vec<Model>, RpcError> {
    let mut models = Vec::new();
    let mut params = ModelListParams::default();
    loop {
        let page = server.client().request::<ModelList>(&params).await?;
        models.extend(page.data);
        match page.next_cursor {
            Some(cursor) => params.cursor = Some(cursor),
            None => return Ok(models),
        }
    }
}
