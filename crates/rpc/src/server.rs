use std::process::Stdio;

use corrode_protocol::{ClientInfo, Initialize, InitializeParams, InitializeResponse, Initialized};
use tokio::process::{Child, Command};
use tokio::sync::mpsc;

use crate::{Client, RpcError, ServerMessage};

/// A running `codex app-server` child process plus the connection to it.
pub struct AppServer {
    client: Client,
    // We keep the child only so it lives as long as `AppServer`:
    // `kill_on_drop` below stops the process when this struct is dropped.
    _child: Child,
}

impl AppServer {
    /// Start `<program> app-server`, e.g. `program = "codex"`.
    ///
    /// Must be called inside a tokio runtime.
    pub fn spawn(
        program: &str,
    ) -> Result<(Self, mpsc::UnboundedReceiver<ServerMessage>), RpcError> {
        Self::spawn_with_path(program, None)
    }

    /// Like [`AppServer::spawn`], with the child's `PATH` set to `path`.
    /// An app opened from Finder gets a bare `PATH`; `codex` may need more
    /// (e.g. to find `node` when it was installed with npm).
    pub fn spawn_with_path(
        program: &str,
        path: Option<&std::ffi::OsStr>,
    ) -> Result<(Self, mpsc::UnboundedReceiver<ServerMessage>), RpcError> {
        let mut command = Command::new(program);
        if let Some(path) = path {
            command.env("PATH", path);
        }
        let mut child = command
            .arg("app-server")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            // The app-server logs to stderr; we pass that through to our terminal.
            .stderr(Stdio::inherit())
            .kill_on_drop(true)
            .spawn()
            .map_err(|source| RpcError::Spawn {
                program: program.to_string(),
                source,
            })?;

        // `take()` moves the pipes out of `child` (leaving `None` behind),
        // so the client can own them. They're always `Some` because we asked
        // for `Stdio::piped()` above.
        let stdin = child.stdin.take().expect("stdin is piped");
        let stdout = child.stdout.take().expect("stdout is piped");
        let (client, messages) = Client::new(stdout, stdin);
        Ok((
            AppServer {
                client,
                _child: child,
            },
            messages,
        ))
    }

    /// The handshake: `initialize`, then the `initialized` notification.
    /// Every other request is only allowed after this.
    pub async fn initialize(
        &self,
        client_info: ClientInfo,
    ) -> Result<InitializeResponse, RpcError> {
        let response = self
            .client
            .request::<Initialize>(&InitializeParams { client_info })
            .await?;
        self.client.notify::<Initialized>()?;
        Ok(response)
    }

    /// The JSON-RPC connection, for all further requests.
    pub fn client(&self) -> &Client {
        &self.client
    }
}
