use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

use corrode_protocol::jsonrpc::{
    OutgoingError, OutgoingNotification, OutgoingRequest, OutgoingResponse,
};
use corrode_protocol::{ErrorObject, Incoming, Notification, Request, RequestId};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, oneshot};

use crate::RpcError;

/// Something the server sent on its own, not as an answer to us.
#[derive(Debug, Clone, PartialEq)]
pub enum ServerMessage {
    Notification {
        method: String,
        params: Option<Value>,
    },
    Request {
        id: RequestId,
        method: String,
        params: Option<Value>,
    },
}

/// Requests that are sent but not answered yet: id -> where to deliver the answer.
/// `None` instead of a map means the connection is closed.
///
/// `Arc` = shared ownership across tasks, `Mutex` = only one task changes the
/// map at a time. We never hold the lock across an `.await`, so the plain
/// `std::sync::Mutex` is fine here.
type Pending = Arc<Mutex<Option<HashMap<RequestId, Waiter>>>>;
type Waiter = oneshot::Sender<Result<Value, ErrorObject>>;

/// A JSON-RPC connection to the app-server.
///
/// Internally two background tasks run:
/// - the *writer* takes finished lines from a channel and writes them out,
/// - the *reader* reads lines, delivers answers to waiting requests and
///   forwards everything else as [`ServerMessage`].
pub struct Client {
    next_id: AtomicI64,
    pending: Pending,
    outgoing: mpsc::UnboundedSender<String>,
}

impl Client {
    /// Start a connection on the given reader and writer.
    ///
    /// Must be called inside a tokio runtime, because it spawns the two tasks.
    /// Returns the client and a receiver for messages the server sends on its own.
    /// The receiver ends (`recv()` returns `None`) when the server disconnects.
    pub fn new<R, W>(reader: R, writer: W) -> (Self, mpsc::UnboundedReceiver<ServerMessage>)
    where
        // `Send + 'static`: the tasks may run on other threads and may live
        // as long as they like, so they must own their data.
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        let pending: Pending = Arc::new(Mutex::new(Some(HashMap::new())));
        let (out_tx, out_rx) = mpsc::unbounded_channel();
        let (msg_tx, msg_rx) = mpsc::unbounded_channel();

        tokio::spawn(write_loop(writer, out_rx));
        // `Arc::clone` only copies the pointer, both sides share one map.
        tokio::spawn(read_loop(reader, Arc::clone(&pending), msg_tx));

        let client = Client {
            next_id: AtomicI64::new(1),
            pending,
            outgoing: out_tx,
        };
        (client, msg_rx)
    }

    /// Send a request and wait for its answer.
    ///
    /// `R` is one of the request types from `corrode_protocol`, e.g.
    /// `client.request::<ModelList>(&ModelListParams::default())`.
    pub async fn request<R: Request>(&self, params: &R::Params) -> Result<R::Response, RpcError> {
        let id = RequestId::Integer(self.next_id.fetch_add(1, Ordering::Relaxed));
        let line = serde_json::to_string(&OutgoingRequest {
            id: &id,
            method: R::METHOD,
            params,
        })?;

        // Register *before* sending, so a very fast answer can't get lost.
        let (tx, rx) = oneshot::channel();
        match self.pending.lock().unwrap().as_mut() {
            Some(map) => map.insert(id.clone(), tx),
            None => return Err(RpcError::Closed),
        };

        if self.outgoing.send(line).is_err() {
            if let Some(map) = self.pending.lock().unwrap().as_mut() {
                map.remove(&id);
            }
            return Err(RpcError::Closed);
        }

        // If the reader task ends, it drops all senders and `rx` returns Err.
        match rx.await.map_err(|_| RpcError::Closed)? {
            Ok(result) => Ok(serde_json::from_value(result)?),
            Err(e) => Err(RpcError::Server {
                code: e.code,
                message: e.message,
            }),
        }
    }

    /// Send a notification without params (for example `initialized`).
    pub fn notify<N: Notification>(&self) -> Result<(), RpcError> {
        let line = serde_json::to_string(&OutgoingNotification {
            method: N::METHOD,
            params: None,
        })?;
        self.outgoing.send(line).map_err(|_| RpcError::Closed)
    }
}

impl Client {
    /// Answer a request the server sent us (see [`ServerMessage::Request`]).
    pub fn respond<T: serde::Serialize>(&self, id: &RequestId, result: &T) -> Result<(), RpcError> {
        let line = serde_json::to_string(&OutgoingResponse { id, result })?;
        self.outgoing.send(line).map_err(|_| RpcError::Closed)
    }

    /// Answer a request from the server with an error, e.g. "not supported".
    pub fn respond_error(&self, id: &RequestId, code: i64, message: &str) -> Result<(), RpcError> {
        let error = ErrorObject {
            code,
            message: message.to_string(),
            data: None,
        };
        let line = serde_json::to_string(&OutgoingError { id, error: &error })?;
        self.outgoing.send(line).map_err(|_| RpcError::Closed)
    }
}

/// JSON-RPC error code for "method not found".
pub const METHOD_NOT_FOUND: i64 = -32601;

async fn write_loop<W: AsyncWrite + Unpin>(
    mut writer: W,
    mut lines: mpsc::UnboundedReceiver<String>,
) {
    while let Some(mut line) = lines.recv().await {
        // The protocol is newline-delimited JSON: one message per line.
        line.push('\n');
        if writer.write_all(line.as_bytes()).await.is_err() || writer.flush().await.is_err() {
            break;
        }
    }
}

async fn read_loop<R: AsyncRead + Unpin>(
    reader: R,
    pending: Pending,
    messages: mpsc::UnboundedSender<ServerMessage>,
) {
    let mut lines = BufReader::new(reader).lines();
    // `Ok(Some(line))` = a line, `Ok(None)` = end of stream, `Err` = I/O error.
    while let Ok(Some(line)) = lines.next_line().await {
        if line.trim().is_empty() {
            continue;
        }
        match Incoming::parse(&line) {
            Ok(Incoming::Response { id, result }) => answer(&pending, id, Ok(result)),
            Ok(Incoming::Error { id, error }) => answer(&pending, id, Err(error)),
            Ok(Incoming::Notification { method, params }) => {
                let _ = messages.send(ServerMessage::Notification { method, params });
            }
            Ok(Incoming::Request { id, method, params }) => {
                let _ = messages.send(ServerMessage::Request { id, method, params });
            }
            Err(e) => eprintln!("corrode-rpc: ignoring line from app-server ({e}): {line}"),
        }
    }
    // Connection gone: `take()` swaps the map for `None` (so new requests fail
    // at once) and dropping the old map wakes every waiting request with `Closed`.
    pending.lock().unwrap().take();
}

fn answer(pending: &Pending, id: RequestId, result: Result<Value, ErrorObject>) {
    // `if let Some(..)`: only if someone is actually waiting for this id.
    let waiter = pending
        .lock()
        .unwrap()
        .as_mut()
        .and_then(|map| map.remove(&id));
    if let Some(tx) = waiter {
        let _ = tx.send(result);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use corrode_protocol::{Initialized, ModelList, ModelListParams};
    use serde_json::json;
    use tokio::io::{DuplexStream, Lines, duplex};

    /// A fake app-server: `duplex` gives two connected in-memory pipes.
    struct FakeServer {
        lines: Lines<BufReader<tokio::io::ReadHalf<DuplexStream>>>,
        writer: tokio::io::WriteHalf<DuplexStream>,
    }

    impl FakeServer {
        async fn recv(&mut self) -> Value {
            let line = self.lines.next_line().await.unwrap().unwrap();
            serde_json::from_str(&line).unwrap()
        }
        async fn send(&mut self, v: Value) {
            let line = format!("{v}\n");
            self.writer.write_all(line.as_bytes()).await.unwrap();
        }
    }

    fn connect() -> (Client, mpsc::UnboundedReceiver<ServerMessage>, FakeServer) {
        let (client_side, server_side) = duplex(64 * 1024);
        let (r, w) = tokio::io::split(client_side);
        let (client, messages) = Client::new(r, w);
        let (sr, sw) = tokio::io::split(server_side);
        let server = FakeServer {
            lines: BufReader::new(sr).lines(),
            writer: sw,
        };
        (client, messages, server)
    }

    fn model_list_result() -> Value {
        json!({"data": [{"id": "m", "model": "m", "displayName": "M",
                         "description": "", "hidden": false, "isDefault": true}]})
    }

    #[tokio::test]
    async fn request_gets_its_response() {
        let (client, _messages, mut server) = connect();
        let params = ModelListParams::default();
        // `tokio::join!` runs both futures at the same time on this task.
        let (response, ()) = tokio::join!(client.request::<ModelList>(&params), async {
            let req = server.recv().await;
            assert_eq!(req["method"], "model/list");
            server
                .send(json!({"id": req["id"], "result": model_list_result()}))
                .await;
        });
        assert_eq!(response.unwrap().data[0].display_name, "M");
    }

    #[tokio::test]
    async fn error_response_becomes_server_error() {
        let (client, _messages, mut server) = connect();
        let params = ModelListParams::default();
        let (response, ()) = tokio::join!(client.request::<ModelList>(&params), async {
            let req = server.recv().await;
            server
                .send(json!({"id": req["id"], "error": {"code": -32600, "message": "nope"}}))
                .await;
        });
        assert!(matches!(
            response,
            Err(RpcError::Server { code: -32600, .. })
        ));
    }

    #[tokio::test]
    async fn notifications_are_forwarded_and_sent() {
        let (client, mut messages, mut server) = connect();
        client.notify::<Initialized>().unwrap();
        assert_eq!(server.recv().await, json!({"method": "initialized"}));

        server
            .send(json!({"method": "account/updated", "params": {}}))
            .await;
        assert_eq!(
            messages.recv().await,
            Some(ServerMessage::Notification {
                method: "account/updated".into(),
                params: Some(json!({}))
            })
        );
    }

    #[tokio::test]
    async fn answers_server_requests() {
        let (client, _messages, mut server) = connect();
        let id = RequestId::Integer(9);
        client
            .respond(&id, &json!({"decision": "decline"}))
            .unwrap();
        assert_eq!(
            server.recv().await,
            json!({"id": 9, "result": {"decision": "decline"}})
        );
        client.respond_error(&id, METHOD_NOT_FOUND, "nope").unwrap();
        assert_eq!(
            server.recv().await,
            json!({"id": 9, "error": {"code": -32601, "message": "nope"}})
        );
    }

    #[tokio::test]
    async fn closed_connection_fails_pending_requests() {
        let (client, mut messages, server) = connect();
        let params = ModelListParams::default();
        let request = client.request::<ModelList>(&params);
        drop(server); // the "server" goes away
        assert!(matches!(request.await, Err(RpcError::Closed)));
        assert_eq!(messages.recv().await, None);
    }
}
