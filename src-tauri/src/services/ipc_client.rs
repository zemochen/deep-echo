//! Persistent IPC client for the Python backend.
//!
//! The Python backend (`backend/ipc/ipc_server.py`) speaks newline-delimited
//! JSON over TCP and drains its queued events to whichever client is
//! connected. Rust used to open a fresh connection per command and close it,
//! so pushed events had nowhere to go. This client keeps one connection open:
//!
//! * request  → `{"id": ..., "command": ..., "params": {...}}`
//! * response → `{"id": ..., "status": "success"|"error", "data": {...}}`
//! * event    → `{"type": "...", "data": {...}}` (no `id`), e.g. `transcript-updated`
//!
//! Messages are routed by the presence of `id`; everything else with a `type`
//! is forwarded to [`IpcClient::subscribe`] consumers.

use serde_json::{json, Value};
use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, oneshot};

pub const DEFAULT_ADDR: &str = "127.0.0.1:9876";
const RECONNECT_DELAY: Duration = Duration::from_millis(500);
const CONNECT_GRACE: Duration = Duration::from_secs(3);

/// An event pushed by the Python backend (e.g. `transcript-updated`).
#[derive(Debug, Clone)]
pub struct ServerEvent {
    pub kind: String,
    pub data: Value,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IpcError {
    NotConnected,
    Timeout,
    ConnectionLost,
    Backend(String),
    Closed,
}

impl fmt::Display for IpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IpcError::NotConnected => write!(f, "Python backend not connected"),
            IpcError::Timeout => write!(f, "timed out waiting for Python backend"),
            IpcError::ConnectionLost => write!(f, "Python backend connection lost"),
            IpcError::Backend(message) => write!(f, "Python backend error: {message}"),
            IpcError::Closed => write!(f, "IPC client is shut down"),
        }
    }
}

impl std::error::Error for IpcError {}

type PendingReply = oneshot::Sender<Result<Value, IpcError>>;

pub struct IpcClient {
    addr: String,
    connected: Arc<AtomicBool>,
    outgoing: mpsc::UnboundedSender<String>,
    outgoing_rx: Mutex<Option<mpsc::UnboundedReceiver<String>>>,
    pending: Mutex<HashMap<String, PendingReply>>,
    events: mpsc::UnboundedSender<ServerEvent>,
    events_rx: Mutex<Option<mpsc::UnboundedReceiver<ServerEvent>>>,
    next_id: AtomicU64,
}

impl IpcClient {
    pub fn new(addr: impl Into<String>) -> Self {
        let (outgoing, outgoing_rx) = mpsc::unbounded_channel();
        let (events, events_rx) = mpsc::unbounded_channel();
        Self {
            addr: addr.into(),
            connected: Arc::new(AtomicBool::new(false)),
            outgoing,
            outgoing_rx: Mutex::new(Some(outgoing_rx)),
            pending: Mutex::new(HashMap::new()),
            events,
            events_rx: Mutex::new(Some(events_rx)),
            next_id: AtomicU64::new(1),
        }
    }

    pub fn with_default_addr() -> Self {
        Self::new(DEFAULT_ADDR)
    }

    /// Take the receiving end of the pushed-event stream. Call once.
    pub fn subscribe(&self) -> Option<mpsc::UnboundedReceiver<ServerEvent>> {
        self.events_rx.lock().unwrap().take()
    }

    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::SeqCst)
    }

    /// Send one command and wait for its response.
    ///
    /// Waits up to [`CONNECT_GRACE`] for a connection so the frontend can issue
    /// commands while the backend is still starting up.
    pub async fn command(
        &self,
        command: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, IpcError> {
        if !self.wait_until_connected(CONNECT_GRACE).await {
            return Err(IpcError::NotConnected);
        }

        let id = format!("req-{}", self.next_id.fetch_add(1, Ordering::SeqCst));
        let request = json!({ "id": id, "command": command, "params": params });
        let (reply, response) = oneshot::channel();
        self.pending.lock().unwrap().insert(id.clone(), reply);

        if self.outgoing.send(format!("{request}\n")).is_err() {
            self.pending.lock().unwrap().remove(&id);
            return Err(IpcError::Closed);
        }

        match tokio::time::timeout(timeout, response).await {
            Ok(Ok(Ok(value))) => Ok(value),
            Ok(Ok(Err(error))) => Err(error),
            Ok(Err(_)) => {
                self.pending.lock().unwrap().remove(&id);
                Err(IpcError::ConnectionLost)
            }
            Err(_) => {
                self.pending.lock().unwrap().remove(&id);
                Err(IpcError::Timeout)
            }
        }
    }

    async fn wait_until_connected(&self, grace: Duration) -> bool {
        if self.is_connected() {
            return true;
        }
        let deadline = tokio::time::Instant::now() + grace;
        while tokio::time::Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(50)).await;
            if self.is_connected() {
                return true;
            }
        }
        self.is_connected()
    }

    /// Keep one connection open: serve it until it drops, then reconnect forever.
    pub async fn run(self: Arc<Self>) {
        let mut outgoing = self
            .outgoing_rx
            .lock()
            .unwrap()
            .take()
            .expect("IpcClient::run must only be called once");

        let mut reported_down = false;
        loop {
            match Arc::clone(&self).serve(&mut outgoing).await {
                Ok(()) => {
                    println!("[IPC] connection to {} closed, reconnecting...", self.addr);
                    reported_down = false;
                }
                Err(error) => {
                    if !reported_down {
                        eprintln!(
                            "[IPC] {} (retrying in {}ms)",
                            error,
                            RECONNECT_DELAY.as_millis()
                        );
                        reported_down = true;
                    }
                }
            }
            // Never replay commands queued for the connection that just died: their
            // callers already get ConnectionLost from fail_pending below.
            self.connected.store(false, Ordering::SeqCst);
            while outgoing.try_recv().is_ok() {}
            self.fail_pending(IpcError::ConnectionLost);
            tokio::time::sleep(RECONNECT_DELAY).await;
        }
    }

    async fn serve(self: Arc<Self>, outgoing: &mut mpsc::UnboundedReceiver<String>) -> Result<(), IpcError> {
        let stream = TcpStream::connect(&self.addr)
            .await
            .map_err(|_| IpcError::NotConnected)?;
        let _ = stream.set_nodelay(true);
        let (read_half, mut write_half) = stream.into_split();
        self.connected.store(true, Ordering::SeqCst);
        println!("[IPC] connected to Python backend at {}", self.addr);

        // Reads live in their own task: `read_line` is not cancellation safe, so
        // it must not be a `select!` branch.
        let reader_client = Arc::clone(&self);
        let mut reader_task = tokio::spawn(async move {
            let mut reader = BufReader::new(read_half);
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line).await {
                    Ok(0) | Err(_) => break,
                    Ok(_) => reader_client.dispatch_line(line.trim_end()),
                }
            }
        });

        let outcome = loop {
            tokio::select! {
                _ = &mut reader_task => break Ok(()),
                request = outgoing.recv() => match request {
                    Some(line) => {
                        if write_half.write_all(line.as_bytes()).await.is_err() {
                            break Err(IpcError::ConnectionLost);
                        }
                        if write_half.flush().await.is_err() {
                            break Err(IpcError::ConnectionLost);
                        }
                    }
                    None => break Ok(()),
                },
            }
        };

        reader_task.abort();
        self.connected.store(false, Ordering::SeqCst);
        outcome
    }

    fn dispatch_line(&self, line: &str) {
        if line.is_empty() {
            return;
        }
        let value: Value = match serde_json::from_str(line) {
            Ok(value) => value,
            Err(error) => {
                eprintln!("[IPC] ignoring malformed message: {error}");
                return;
            }
        };

        if let Some(id) = value.get("id").and_then(Value::as_str) {
            if let Some(reply) = self.pending.lock().unwrap().remove(id) {
                let success = value.get("status").and_then(Value::as_str) == Some("success");
                let result = if success {
                    Ok(value)
                } else {
                    let message = value
                        .get("error")
                        .and_then(Value::as_str)
                        .unwrap_or("command failed")
                        .to_string();
                    Err(IpcError::Backend(message))
                };
                let _ = reply.send(result);
            }
            return;
        }

        let Some(kind) = value.get("type").and_then(Value::as_str) else {
            return;
        };
        if kind == "welcome" {
            return;
        }
        let data = value.get("data").cloned().unwrap_or(Value::Null);
        let _ = self.events.send(ServerEvent {
            kind: kind.to_string(),
            data,
        });
    }

    fn fail_pending(&self, error: IpcError) {
        for (_, reply) in self.pending.lock().unwrap().drain() {
            let _ = reply.send(Err(error.clone()));
        }
    }
}

/// Tauri-managed handle to the shared client.
pub struct IpcClientState(pub Arc<IpcClient>);

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncReadExt;
    use tokio::net::TcpListener;

    /// Mock backend: sends `welcome`, answers every request, then pushes an
    /// unsolicited `transcript-updated` event on the same socket.
    async fn mock_backend() -> std::net::SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            socket
                .write_all(b"{\"type\":\"welcome\",\"message\":\"hi\"}\n")
                .await
                .unwrap();
            let mut buffer = Vec::new();
            let mut chunk = [0u8; 1024];
            loop {
                let read = match socket.read(&mut chunk).await {
                    Ok(0) | Err(_) => break,
                    Ok(read) => read,
                };
                buffer.extend_from_slice(&chunk[..read]);
                while let Some(position) = buffer.iter().position(|byte| *byte == b'\n') {
                    let line: Vec<u8> = buffer.drain(..=position).collect();
                    let request: Value = serde_json::from_slice(&line).unwrap();
                    let id = request["id"].as_str().unwrap();
                    socket
                        .write_all(
                            format!(
                                "{{\"id\":\"{id}\",\"status\":\"success\",\"data\":{{\"message\":\"pong\"}}}}\n"
                            )
                            .as_bytes(),
                        )
                        .await
                        .unwrap();
                    socket
                        .write_all(
                            b"{\"type\":\"transcript-updated\",\"data\":{\"id\":\"t1\",\"text\":\"hello\"}}\n",
                        )
                        .await
                        .unwrap();
                }
            }
        });
        addr
    }

    #[tokio::test]
    async fn command_response_and_pushed_event_share_one_connection() {
        let addr = mock_backend().await;
        let client = Arc::new(IpcClient::new(addr.to_string()));
        let mut events = client.subscribe().unwrap();
        tokio::spawn(Arc::clone(&client).run());

        let response = client
            .command("ping", json!({}), Duration::from_secs(5))
            .await
            .expect("ping should succeed");
        assert_eq!(response["data"]["message"], "pong");

        let event = tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .expect("pushed event should arrive while the connection is idle")
            .expect("event stream open");
        assert_eq!(event.kind, "transcript-updated");
        assert_eq!(event.data["text"], "hello");
    }

    #[tokio::test]
    async fn dispatch_routes_by_id_and_ignores_welcome() {
        let client = IpcClient::new("127.0.0.1:1");
        let mut events = client.subscribe().unwrap();

        client.dispatch_line("{\"type\":\"welcome\",\"message\":\"hi\"}");
        assert!(events.try_recv().is_err());

        client.dispatch_line("{\"type\":\"audio-started\",\"data\":{}}");
        assert_eq!(events.try_recv().unwrap().kind, "audio-started");

        let (reply, response) = oneshot::channel();
        client
            .pending
            .lock()
            .unwrap()
            .insert("req-9".to_string(), reply);
        client.dispatch_line("{\"id\":\"req-9\",\"status\":\"success\",\"data\":{\"ok\":true}}");
        assert_eq!(response.await.unwrap().unwrap()["data"]["ok"], true);

        let (reply, response) = oneshot::channel();
        client
            .pending
            .lock()
            .unwrap()
            .insert("req-10".to_string(), reply);
        client.dispatch_line("{\"id\":\"req-10\",\"status\":\"error\",\"error\":\"boom\"}");
        assert_eq!(
            response.await.unwrap(),
            Err(IpcError::Backend("boom".to_string()))
        );
    }
}
