// mpv JSON IPC client: one JSON object per line, request_id pairing, property events and close propagation.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::{broadcast, mpsc, oneshot};

const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum IpcError {
    #[error("mpv ipc is closed")]
    Closed,
    #[error("mpv command timed out")]
    Timeout,
    #[error("mpv command failed: {0}")]
    Mpv(String),
    #[error("mpv ipc write failed")]
    Write,
}

pub type IpcResult<T> = Result<T, IpcError>;

type Pending = Arc<Mutex<HashMap<u64, oneshot::Sender<IpcResult<Value>>>>>;

struct Shared {
    pending: Pending,
    next: AtomicU64,
    outgoing: mpsc::UnboundedSender<String>,
    events: broadcast::Sender<Value>,
    closed: AtomicBool,
}

/// Cloneable handle to one mpv IPC connection. Commands may be issued concurrently; replies are paired by request_id.
#[derive(Clone)]
pub struct MpvIpcClient {
    shared: Arc<Shared>,
}

impl MpvIpcClient {
    pub fn new<R, W>(reader: R, mut writer: W) -> Self
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        let pending: Pending = Arc::new(Mutex::new(HashMap::new()));
        let (outgoing, mut outgoing_rx) = mpsc::unbounded_channel::<String>();
        let (events, _) = broadcast::channel(128);
        let shared = Arc::new(Shared {
            pending: Arc::clone(&pending),
            next: AtomicU64::new(1),
            outgoing,
            events: events.clone(),
            closed: AtomicBool::new(false),
        });

        let writer_shared = Arc::clone(&shared);
        tokio::spawn(async move {
            while let Some(line) = outgoing_rx.recv().await {
                if writer.write_all(line.as_bytes()).await.is_err() || writer.flush().await.is_err() {
                    writer_shared.close();
                    break;
                }
            }
        });

        let reader_shared = Arc::clone(&shared);
        tokio::spawn(async move {
            let mut lines = BufReader::new(reader).lines();
            loop {
                match lines.next_line().await {
                    Ok(Some(line)) => reader_shared.handle_line(&line),
                    Ok(None) => break,
                    Err(_) => break,
                }
            }
            reader_shared.close();
        });

        Self { shared }
    }

    pub fn subscribe_events(&self) -> broadcast::Receiver<Value> {
        self.shared.events.subscribe()
    }

    pub fn is_closed(&self) -> bool {
        self.shared.closed.load(Ordering::Acquire)
    }

    pub async fn command_values(&self, command: Vec<Value>) -> IpcResult<Value> {
        if self.is_closed() {
            return Err(IpcError::Closed);
        }
        if command.is_empty() {
            return Err(IpcError::Mpv("empty command".to_owned()));
        }
        let request_id = self.shared.next.fetch_add(1, Ordering::AcqRel);
        let (sender, receiver) = oneshot::channel();
        self.shared.pending.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).insert(request_id, sender);
        let line = format!("{}\n", json!({"command": command, "request_id": request_id}));
        if self.shared.outgoing.send(line).is_err() {
            self.shared.pending.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).remove(&request_id);
            return Err(IpcError::Write);
        }
        match tokio::time::timeout(DEFAULT_REQUEST_TIMEOUT, receiver).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err(IpcError::Closed),
            Err(_) => {
                self.shared.pending.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).remove(&request_id);
                Err(IpcError::Timeout)
            }
        }
    }

    pub async fn command(&self, command: &[&str]) -> IpcResult<Value> {
        self.command_values(command.iter().map(|part| Value::from(*part)).collect()).await
    }

    pub async fn observe_property(&self, id: u64, name: &str) -> IpcResult<Value> {
        self.command_values(vec![Value::from("observe_property"), Value::from(id), Value::from(name)]).await
    }

    pub async fn set_property(&self, name: &str, value: Value) -> IpcResult<Value> {
        self.command_values(vec![Value::from("set_property"), Value::from(name), value]).await
    }

    pub async fn get_property(&self, name: &str) -> IpcResult<Value> {
        self.command_values(vec![Value::from("get_property"), Value::from(name)]).await
    }
}

impl Shared {
    fn handle_line(&self, line: &str) {
        let Ok(message) = serde_json::from_str::<Value>(line) else { return };
        if message.get("event").and_then(Value::as_str).is_some() {
            let _ = self.events.send(message);
            return;
        }
        let Some(request_id) = message.get("request_id").and_then(Value::as_u64) else { return };
        let Some(reply) = self.pending.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).remove(&request_id)
        else {
            return;
        };
        let result = if message.get("error").and_then(Value::as_str) == Some("success") {
            Ok(message.get("data").cloned().unwrap_or(Value::Null))
        } else {
            Err(IpcError::Mpv(message.get("error").and_then(Value::as_str).unwrap_or("unknown").to_owned()))
        };
        let _ = reply.send(result);
    }

    fn close(&self) {
        if self.closed.swap(true, Ordering::AcqRel) {
            return;
        }
        let mut pending = self.pending.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        for (_, reply) in pending.drain() {
            let _ = reply.send(Err(IpcError::Closed));
        }
    }
}

#[cfg(unix)]
pub async fn connect_unix(path: &std::path::Path) -> std::io::Result<MpvIpcClient> {
    let stream = tokio::net::UnixStream::connect(path).await?;
    let (reader, writer) = tokio::io::split(stream);
    Ok(MpvIpcClient::new(reader, writer))
}

#[cfg(windows)]
pub async fn connect_named_pipe(path: &str) -> std::io::Result<MpvIpcClient> {
    let pipe = tokio::net::windows::named_pipe::ClientOptions::new().open(path)?;
    let (reader, writer) = tokio::io::split(pipe);
    Ok(MpvIpcClient::new(reader, writer))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    #[tokio::test]
    async fn replies_are_paired_by_request_id_and_events_are_broadcast() {
        let (client_end, server_end) = tokio::io::duplex(8192);
        let (client_reader, client_writer) = tokio::io::split(client_end);
        let client = MpvIpcClient::new(client_reader, client_writer);
        tokio::spawn(async move {
            let (reader, mut writer) = tokio::io::split(server_end);
            let mut lines = BufReader::new(reader).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let request: Value = serde_json::from_str(&line).unwrap();
                let id = request["request_id"].as_u64().unwrap();
                if request["command"][0] == "observe_property" {
                    let event = serde_json::json!({"event":"property-change","id":request["command"][1],"data":false})
                        .to_string();
                    writer.write_all(format!("{event}\n").as_bytes()).await.unwrap();
                }
                let reply = serde_json::json!({"request_id":id,"error":"success","data":null}).to_string();
                writer.write_all(format!("{reply}\n").as_bytes()).await.unwrap();
            }
        });
        let mut events = client.subscribe_events();
        client.observe_property(7, "pause").await.unwrap();
        let event = tokio::time::timeout(Duration::from_secs(1), events.recv()).await.unwrap().unwrap();
        assert_eq!(event["event"], "property-change");
        assert_eq!(event["id"], 7);
        client.set_property("pause", Value::Bool(true)).await.unwrap();
    }
}
