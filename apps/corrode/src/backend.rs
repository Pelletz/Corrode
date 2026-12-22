//! The background thread that talks to the app-server.
//!
//! Two channels connect it to the window:
//! - [`Command`]s go from the window to here (start a thread, send, stop),
//! - [`Event`]s go from here to the window.

use std::sync::Arc;
use std::sync::mpsc::Sender;

use corrode_protocol::{
    AccountLoginCancel, AccountLoginCancelParams, AccountLoginStart, AccountLoginStartParams,
    AccountLoginStartResponse, AccountLogout, AccountRead, ApprovalDecision, ApprovalResponse,
    ClientInfo, GetAccountParams, Model, ModelList, ModelListParams, RateLimitsRead, RequestId,
    SandboxMode, ServerNotification, ServerRequest, Thread, ThreadArchive, ThreadDelete,
    ThreadDeleteParams, ThreadIdParams, ThreadList, ThreadListParams, ThreadResume,
    ThreadResumeParams, ThreadSetName, ThreadSetNameParams, ThreadStart, ThreadStartParams,
    ThreadUnarchive, TurnInterrupt, TurnInterruptParams, TurnStart, TurnStartParams, UserInput,
};
use corrode_rpc::{AppServer, METHOD_NOT_FOUND, RpcError, ServerMessage};
use corrode_session::{Access, Approval, ApprovalKind, Event};
use eframe::egui;
use tokio::sync::mpsc;

/// What the window asks the background thread to do.
#[derive(Debug, Clone)]
pub enum Command {
    /// Start a thread and, if given, send the first message right away.
    StartThread {
        cwd: String,
        model: Option<String>,
        access: Access,
        first_message: Option<String>,
    },
    /// Open an earlier conversation.
    Resume {
        thread_id: String,
    },
    /// Send a message. `access` goes along, so a changed setting applies
    /// from this turn on.
    SendMessage {
        thread_id: String,
        text: String,
        access: Access,
    },
    /// The user's answer to an approval request.
    Answer {
        id: RequestId,
        decision: ApprovalDecision,
    },
    Interrupt {
        thread_id: String,
        turn_id: String,
    },
    /// Delete a conversation for good.
    Delete {
        thread_id: String,
    },
    /// Move a thread into the archive, or (`archived: false`) back out.
    Archive {
        thread_id: String,
        archived: bool,
    },
    /// Give a thread a name of the user's choosing.
    Rename {
        thread_id: String,
        name: String,
    },
    /// Sign in with ChatGPT in the browser.
    Login,
    /// Stop a sign-in that is still waiting.
    CancelLogin {
        login_id: String,
    },
    /// The app-server forgets the account.
    Logout,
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

async fn run(ui: Ui, mut commands: mpsc::UnboundedReceiver<Command>) {
    // Find `codex` the way a terminal would, also when opened from Finder.
    let codex = match crate::codex_path::find() {
        Ok(codex) => codex,
        Err(e) => {
            ui.send(Event::ConnectFailed(e));
            return;
        }
    };
    let program = codex.program.to_string_lossy();
    let (server, mut messages) = match AppServer::spawn_with_path(&program, Some(&codex.path)) {
        Ok(started) => started,
        Err(e) => {
            ui.send(Event::ConnectFailed(format!(
                "{e}. {}",
                crate::codex_path::NOT_FOUND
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
    refresh_rate_limits(&server, &ui).await;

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
            access,
            first_message,
        } => {
            let params = ThreadStartParams {
                cwd: Some(cwd),
                model,
                approval_policy: Some(access.approval_policy()),
                sandbox: Some(match access {
                    Access::ReadOnly => SandboxMode::ReadOnly,
                    Access::Workspace => SandboxMode::WorkspaceWrite,
                    Access::Full => SandboxMode::DangerFullAccess,
                }),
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
                        send_message(&server, &ui, thread_id, text, access).await;
                    }
                    refresh_threads(&server, &ui).await;
                }
                Err(e) => ui.send(Event::ThreadFailed(e.to_string())),
            }
        }
        Command::Resume { thread_id } => {
            // The thread keeps the settings it had; the server tells us which.
            let params = ThreadResumeParams {
                thread_id,
                approval_policy: None,
                sandbox: None,
            };
            match client.request::<ThreadResume>(&params).await {
                Ok(r) => ui.send(Event::ThreadResumed {
                    access: Access::from_sandbox(r.sandbox.as_ref()),
                    thread: r.thread,
                    cwd: r.cwd,
                    model: r.model,
                }),
                Err(e) => ui.send(Event::ThreadFailed(e.to_string())),
            }
        }
        Command::SendMessage {
            thread_id,
            text,
            access,
        } => {
            send_message(&server, &ui, thread_id, text, access).await;
        }
        Command::Answer { id, decision } => {
            if let Err(e) = client.respond(&id, &ApprovalResponse { decision }) {
                eprintln!("corrode: could not answer the approval: {e}");
            }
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
        Command::Archive {
            thread_id,
            archived,
        } => {
            let params = ThreadIdParams {
                thread_id: thread_id.clone(),
            };
            let result = if archived {
                client.request::<ThreadArchive>(&params).await
            } else {
                client.request::<ThreadUnarchive>(&params).await
            };
            match result {
                Ok(_) => {
                    ui.send(Event::ThreadArchived {
                        thread_id: thread_id.clone(),
                        archived,
                    });
                    refresh_threads_trusting(&server, &ui, Some((&thread_id, archived))).await;
                }
                Err(e) => {
                    let what = if archived { "archive" } else { "unarchive" };
                    ui.send(Event::ThreadActionFailed(format!("Could not {what}: {e}")));
                }
            }
        }
        Command::Rename { thread_id, name } => {
            let params = ThreadSetNameParams {
                thread_id: thread_id.clone(),
                name: name.clone(),
            };
            match client.request::<ThreadSetName>(&params).await {
                Ok(_) => ui.send(Event::ThreadRenamed { thread_id, name }),
                Err(e) => ui.send(Event::ThreadActionFailed(format!("Could not rename: {e}"))),
            }
        }
        Command::Login => {
            match client
                .request::<AccountLoginStart>(&AccountLoginStartParams::Chatgpt)
                .await
            {
                Ok(AccountLoginStartResponse::Chatgpt { auth_url, login_id }) => {
                    open_in_browser(&auth_url);
                    ui.send(Event::LoginStarted { auth_url, login_id });
                }
                Ok(AccountLoginStartResponse::Other) => ui.send(Event::LoginFailed(
                    "The app-server offered a kind of sign-in Corrode doesn't support.".into(),
                )),
                Err(e) => ui.send(Event::LoginFailed(e.to_string())),
            }
        }
        Command::CancelLogin { login_id } => {
            let params = AccountLoginCancelParams { login_id };
            match client.request::<AccountLoginCancel>(&params).await {
                Ok(_) => ui.send(Event::LoginCancelled),
                Err(e) => ui.send(Event::LoginFailed(format!("Could not cancel: {e}"))),
            }
        }
        Command::Logout => match client.request::<AccountLogout>(&()).await {
            Ok(_) => after_account_change(&server, &ui).await,
            Err(e) => ui.send(Event::AccountFailed(format!("Could not sign out: {e}"))),
        },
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

async fn send_message(
    server: &AppServer,
    ui: &Ui,
    thread_id: String,
    text: String,
    access: Access,
) {
    let params = TurnStartParams {
        thread_id: thread_id.clone(),
        input: vec![UserInput::Text { text }],
        approval_policy: Some(access.approval_policy()),
        sandbox_policy: Some(access.sandbox()),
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

/// Ask how much of the plan's limits is used. Not every account has limits
/// (e.g. an API key), so a failure is simply not shown.
async fn refresh_rate_limits(server: &AppServer, ui: &Ui) {
    if let Ok(r) = server
        .client()
        .request::<RateLimitsRead>(&Default::default())
        .await
    {
        ui.send(Event::RateLimitsLoaded(r.rate_limits));
    }
}

/// Reload the sidebar's list of conversations: the normal ones and the
/// archived ones.
async fn refresh_threads(server: &AppServer, ui: &Ui) {
    refresh_threads_trusting(server, ui, None).await;
}

/// Like `refresh_threads`, but right after we archived or unarchived a
/// thread: the list can lag behind for a moment, and our own change is
/// what counts, so `changed` overrides it.
async fn refresh_threads_trusting(server: &AppServer, ui: &Ui, changed: Option<(&str, bool)>) {
    let mut threads: Vec<Thread> = Vec::new();
    for archived in [false, true] {
        let params = ThreadListParams {
            limit: Some(50),
            archived: Some(archived),
            ..Default::default()
        };
        match server.client().request::<ThreadList>(&params).await {
            Ok(r) => threads.extend(r.data.into_iter().map(|mut t| {
                t.archived = archived;
                t
            })),
            Err(e) => {
                ui.send(Event::ThreadsFailed(e.to_string()));
                return;
            }
        }
    }
    if let Some((id, archived)) = changed {
        // A thread may show up in both lists for a moment; keep one.
        let mut seen = false;
        threads.retain_mut(|t| {
            if t.id != id {
                return true;
            }
            t.archived = archived;
            !std::mem::replace(&mut seen, true)
        });
    }
    ui.send(Event::ThreadsLoaded(threads));
}

/// After sign-in or sign-out: everything that depends on the account.
async fn after_account_change(server: &AppServer, ui: &Ui) {
    match server
        .client()
        .request::<AccountRead>(&GetAccountParams::default())
        .await
    {
        Ok(account) => ui.send(Event::AccountLoaded(account)),
        Err(e) => ui.send(Event::AccountFailed(e.to_string())),
    }
    match all_models(server).await {
        Ok(models) => ui.send(Event::ModelsLoaded(models)),
        Err(e) => ui.send(Event::ModelsFailed(e.to_string())),
    }
    refresh_rate_limits(server, ui).await;
    refresh_threads(server, ui).await;
}

/// Open a web page in the user's browser.
fn open_in_browser(url: &str) {
    let mut command = if cfg!(target_os = "macos") {
        std::process::Command::new("open")
    } else if cfg!(target_os = "windows") {
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", "start", ""]);
        c
    } else {
        std::process::Command::new("xdg-open")
    };
    if let Err(e) = command.arg(url).spawn() {
        eprintln!("corrode: could not open the browser: {e}");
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
                        tokio::spawn(async move {
                            refresh_threads(&server, &ui).await;
                            refresh_rate_limits(&server, &ui).await;
                        });
                    }
                    // Signed in: reload what depends on the account.
                    if matches!(
                        n,
                        ServerNotification::AccountLoginCompleted(ref c) if c.success
                    ) {
                        let (server, ui) = (Arc::clone(server), ui.clone());
                        tokio::spawn(async move { after_account_change(&server, &ui).await });
                    }
                    ui.send(Event::Server(n));
                }
                Err(e) => eprintln!("corrode: could not read {method}: {e}"),
            }
        }
        ServerMessage::Request { id, method, params } => {
            // Approvals go to the window; the user answers there and the
            // answer comes back as `Command::Answer`.
            let approval = match ServerRequest::parse(&method, params) {
                Ok(ServerRequest::CommandApproval(p)) => Some((
                    p.thread_id,
                    Approval {
                        id: id.clone(),
                        item_id: p.item_id,
                        reason: p.reason,
                        kind: ApprovalKind::Command {
                            command: p.command.unwrap_or_default(),
                            cwd: p.cwd,
                        },
                    },
                )),
                Ok(ServerRequest::FileChangeApproval(p)) => Some((
                    p.thread_id,
                    Approval {
                        id: id.clone(),
                        item_id: p.item_id,
                        reason: p.reason,
                        kind: ApprovalKind::Files,
                    },
                )),
                Ok(ServerRequest::Other(_)) | Err(_) => None,
            };
            match approval {
                Some((thread_id, approval)) => ui.send(Event::ApprovalRequested {
                    thread_id,
                    approval,
                }),
                None => {
                    let answer = server.client().respond_error(
                        &id,
                        METHOD_NOT_FOUND,
                        &format!("Corrode doesn't support {method} yet"),
                    );
                    if let Err(e) = answer {
                        eprintln!("corrode: could not answer {method}: {e}");
                    }
                }
            }
        }
    }
}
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
