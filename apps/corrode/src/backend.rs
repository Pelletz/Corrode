//! The background thread that talks to the app-server.

use std::sync::mpsc::Sender;

use corrode_protocol::{
    AccountRead, ClientInfo, GetAccountParams, Model, ModelList, ModelListParams,
};
use corrode_rpc::{AppServer, RpcError};
use corrode_session::Event;
use eframe::egui;

/// Start the background thread. Returns right away.
pub fn start(events: Sender<Event>, ctx: egui::Context) {
    // `move` hands ownership of `events` and `ctx` to the new thread.
    std::thread::spawn(move || {
        // A single-threaded tokio runtime is plenty for one connection.
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("could not start the tokio runtime");

        // Every event goes to the window, then we ask egui to redraw so the
        // window shows it right away instead of on the next mouse move.
        let send = |event: Event| {
            let _ = events.send(event);
            ctx.request_repaint();
        };
        runtime.block_on(run(send));
    });
}

/// Which program to start. `codex` from PATH unless `CORRODE_CODEX` says otherwise.
fn codex_program() -> String {
    std::env::var("CORRODE_CODEX").unwrap_or_else(|_| "codex".to_string())
}

// `impl Fn(Event)`: any closure that takes an `Event`. The compiler makes a
// version of `run` for exactly our closure, no boxing needed.
async fn run(send: impl Fn(Event)) {
    let program = codex_program();
    let (server, mut messages) = match AppServer::spawn(&program) {
        Ok(started) => started,
        Err(e) => {
            send(Event::ConnectFailed(format!(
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
        Ok(info) => send(Event::Connected(info)),
        Err(e) => {
            send(Event::ConnectFailed(e.to_string()));
            return;
        }
    }

    match server
        .client()
        .request::<AccountRead>(&GetAccountParams::default())
        .await
    {
        Ok(account) => send(Event::AccountLoaded(account)),
        Err(e) => send(Event::AccountFailed(e.to_string())),
    }

    match all_models(&server).await {
        Ok(models) => send(Event::ModelsLoaded(models)),
        Err(e) => send(Event::ModelsFailed(e.to_string())),
    }

    // Keep the connection (and with it the child process) alive until the
    // app-server goes away. Milestone 1 doesn't react to notifications yet.
    while messages.recv().await.is_some() {}
    send(Event::Disconnected);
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
