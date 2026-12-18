//! Mobile Remote Cockpit WebSocket client (`remote/client.rs`).
//!
//! What this file does:
//! - Discovers online Desktop / VS Code hosts sharing the signed-in Google `sub` (`remote.devices`).
//! - Manages the paired remote target (`remote.connect`, `remote.disconnect`, `remote.status`).
//! - Transparently proxies Work-mode JSON-RPC requests (`session.*`, `workspace.*`,
//!   `approval.respond`, `ask.respond`) to the paired host while emitting incoming
//!   streamed `session.event` / `storage.changed` notifications onto Mobile's `RpcSink`.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures_util::{SinkExt, StreamExt};
use operon_rs::config::ConfigStore;
use operon_rs::config::schema::HostKind;
use operon_rs::error::{OperonError, Result as EngineResult};
use operon_rs::sync::device::load_or_init_device_identity;
use operon_rs::sync::oauth::GoogleAuthManager;
use serde_json::Value;
use tokio::sync::{Mutex as AsyncMutex, RwLock, mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;
use ulid::Ulid;

use crate::protocol::{ERR_REMOTE_OFFLINE, RpcError};
use crate::transport::RpcSink;

use super::protocol::{RelayFrame, RelayRole, RemoteDeviceInfo};
use super::{RemoteStatusResult, resolve_relay_url};

const RELAY_CALL_TIMEOUT: Duration = Duration::from_secs(20);
const PING_INTERVAL: Duration = Duration::from_secs(20);

type PendingRpcMap = Arc<AsyncMutex<HashMap<String, oneshot::Sender<Result<String, RpcError>>>>>;
type PendingListSlot = Arc<AsyncMutex<Option<oneshot::Sender<Vec<RemoteDeviceInfo>>>>>;

struct RelayClientConnection {
    relay_url: String,
    device_id: String,
    tx: mpsc::UnboundedSender<RelayFrame>,
    reader_handle: JoinHandle<()>,
    writer_handle: JoinHandle<()>,
}

impl Drop for RelayClientConnection {
    fn drop(&mut self) {
        self.reader_handle.abort();
        self.writer_handle.abort();
    }
}

/// Manages Mobile's outbound connection to `operon-relay` and transparent Work RPC proxying.
pub struct RemoteClientManager {
    active_target: RwLock<Option<RemoteDeviceInfo>>,
    conn_lock: AsyncMutex<Option<RelayClientConnection>>,
    pending_rpcs: PendingRpcMap,
    pending_list: PendingListSlot,
}

impl std::fmt::Debug for RemoteClientManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RemoteClientManager")
            .finish_non_exhaustive()
    }
}

impl Default for RemoteClientManager {
    fn default() -> Self {
        Self::new()
    }
}

impl RemoteClientManager {
    /// Creates an empty, disconnected [`RemoteClientManager`].
    #[must_use]
    pub fn new() -> Self {
        Self {
            active_target: RwLock::new(None),
            conn_lock: AsyncMutex::new(None),
            pending_rpcs: Arc::new(AsyncMutex::new(HashMap::new())),
            pending_list: Arc::new(AsyncMutex::new(None)),
        }
    }

    /// Returns the current Remote Cockpit connection status.
    pub async fn status(&self, config: &ConfigStore) -> RemoteStatusResult {
        let app_cfg = config.load_app().await.unwrap_or_default();
        let relay_configured = resolve_relay_url(&app_cfg).is_some();
        let target = self.active_target.read().await.clone();
        RemoteStatusResult {
            connected: target.is_some(),
            device_id: target.as_ref().map(|d| d.device_id.clone()),
            device: target,
            relay_configured,
        }
    }

    /// Queries `operon-relay` for all online Desktop / VS Code hosts sharing the user's Google `sub`.
    pub async fn list_devices(
        &self,
        config: &ConfigStore,
        auth: &GoogleAuthManager,
        local_sink: Option<Arc<dyn RpcSink>>,
    ) -> EngineResult<Vec<RemoteDeviceInfo>> {
        let tx = self.ensure_connected(config, auth, local_sink).await?;
        let (resp_tx, resp_rx) = oneshot::channel();
        {
            let mut slot = self.pending_list.lock().await;
            *slot = Some(resp_tx);
        }

        if tx.send(RelayFrame::ListDevices).is_err() {
            let _ = self.pending_list.lock().await.take();
            return Err(OperonError::RemoteOffline(
                "remote relay connection closed before listing devices".to_string(),
            ));
        }

        match tokio::time::timeout(Duration::from_secs(10), resp_rx).await {
            Ok(Ok(devices)) => Ok(devices),
            Ok(Err(_)) => Err(OperonError::RemoteOffline(
                "remote relay dropped before returning device list".to_string(),
            )),
            Err(_) => {
                let _ = self.pending_list.lock().await.take();
                Err(OperonError::RemoteOffline(
                    "timed out querying remote devices from relay".to_string(),
                ))
            }
        }
    }

    /// Connects and pins `device_id` as the active Remote Cockpit target.
    pub async fn connect(
        &self,
        config: &ConfigStore,
        auth: &GoogleAuthManager,
        local_sink: Option<Arc<dyn RpcSink>>,
        device_id: &str,
    ) -> EngineResult<RemoteDeviceInfo> {
        let target_id = device_id.trim();
        if target_id.is_empty() {
            return Err(OperonError::Validation(
                "remote.connect requires a non-empty device_id".to_string(),
            ));
        }

        let devices = self.list_devices(config, auth, local_sink).await?;
        let matched = devices
            .into_iter()
            .find(|d| d.device_id == target_id && d.online)
            .ok_or_else(|| {
                OperonError::RemoteOffline(format!(
                    "remote host '{target_id}' is offline or not paired with this Google account"
                ))
            })?;

        *self.active_target.write().await = Some(matched.clone());
        Ok(matched)
    }

    /// Disconnects from the active Remote Cockpit target and closes the relay client socket.
    pub async fn disconnect(&self) -> RemoteStatusResult {
        *self.active_target.write().await = None;
        *self.conn_lock.lock().await = None;
        let mut pending = self.pending_rpcs.lock().await;
        for (_, tx) in pending.drain() {
            let _ = tx.send(Err(RpcError::new(
                ERR_REMOTE_OFFLINE,
                "disconnected from remote host",
            )));
        }
        RemoteStatusResult {
            connected: false,
            device_id: None,
            device: None,
            relay_configured: false,
        }
    }

    /// Returns `true` when `method` + `params` should be routed to the connected remote Desktop/VS Code host.
    ///
    /// Local `res_*` AI Research sessions, `settings.*`, `auth.*`, `sync.*`, `remote.*`, and `system.*`
    /// always execute locally.
    pub async fn should_proxy_to_remote(&self, method: &str, params: &Value) -> bool {
        if self.active_target.read().await.is_none() {
            return false;
        }

        if matches!(
            method,
            "workspace.branches" | "workspace.checkout" | "mcp.list"
        ) {
            return true;
        }

        if method == "session.list" {
            let is_work = params.get("mode").and_then(Value::as_str) == Some("work");
            let explicit_remote = params.get("remote").and_then(Value::as_bool) == Some(true);
            return is_work || explicit_remote;
        }

        if method == "session.create" {
            let mode = params.get("mode").and_then(Value::as_str);
            return mode != Some("research");
        }

        if method.starts_with("session.") || method == "approval.respond" || method == "ask.respond"
        {
            if params.get("remote").and_then(Value::as_bool) == Some(true) {
                return true;
            }
            if let Some(session_id) = params.get("session_id").and_then(Value::as_str) {
                return session_id.starts_with("wrk_")
                    || session_id.starts_with("chn_")
                    || session_id.starts_with("sub_");
            }
        }

        false
    }

    /// Forwards a raw JSON-RPC 2.0 request to the paired remote host and awaits its reply.
    pub async fn forward_rpc(
        &self,
        config: &ConfigStore,
        auth: &GoogleAuthManager,
        local_sink: Option<Arc<dyn RpcSink>>,
        raw_json: &str,
    ) -> Result<String, RpcError> {
        let target_id = self
            .active_target
            .read()
            .await
            .as_ref()
            .map(|d| d.device_id.clone())
            .ok_or_else(|| RpcError::new(ERR_REMOTE_OFFLINE, "no remote host connected"))?;

        let tx = self
            .ensure_connected(config, auth, local_sink)
            .await
            .map_err(|e| RpcError::from_operon(&e))?;

        let request_id = format!("rem_{}", Ulid::new());
        let (reply_tx, reply_rx) = oneshot::channel();
        self.pending_rpcs
            .lock()
            .await
            .insert(request_id.clone(), reply_tx);

        let from_id = {
            let guard = self.conn_lock.lock().await;
            guard.as_ref().map(|c| c.device_id.clone())
        };

        let frame = RelayFrame::Forward {
            request_id: request_id.clone(),
            target_device_id: target_id.clone(),
            from_device_id: from_id,
            payload: raw_json.to_string(),
        };

        if tx.send(frame).is_err() {
            self.pending_rpcs.lock().await.remove(&request_id);
            return Err(RpcError::new(
                ERR_REMOTE_OFFLINE,
                "remote relay connection is closed",
            ));
        }

        match tokio::time::timeout(RELAY_CALL_TIMEOUT, reply_rx).await {
            Ok(Ok(outcome)) => outcome,
            Ok(Err(_)) => Err(RpcError::new(
                ERR_REMOTE_OFFLINE,
                format!("remote host '{target_id}' disconnected"),
            )),
            Err(_) => {
                self.pending_rpcs.lock().await.remove(&request_id);
                Err(RpcError::new(
                    ERR_REMOTE_OFFLINE,
                    format!("timed out waiting for remote host '{target_id}'"),
                ))
            }
        }
    }

    async fn ensure_connected(
        &self,
        config: &ConfigStore,
        auth: &GoogleAuthManager,
        local_sink: Option<Arc<dyn RpcSink>>,
    ) -> EngineResult<mpsc::UnboundedSender<RelayFrame>> {
        let app_cfg = config.load_app().await?;
        let relay_url = resolve_relay_url(&app_cfg).ok_or_else(|| {
            OperonError::Validation(
                "Remote Control relay URL is not configured. Set OPERON_RELAY_URL or Settings -> General -> Remote Relay URL."
                    .to_string(),
            )
        })?;

        let mut guard = self.conn_lock.lock().await;
        if let Some(existing) = guard.as_ref()
            && existing.relay_url == relay_url
            && !existing.reader_handle.is_finished()
            && !existing.writer_handle.is_finished()
        {
            return Ok(existing.tx.clone());
        }
        *guard = None;

        let id_token = auth.get_valid_id_token().await?;
        let identity = load_or_init_device_identity(config.paths(), config.locks()).await?;

        let (ws, _) = tokio_tungstenite::connect_async(&relay_url)
            .await
            .map_err(|e| {
                OperonError::RemoteOffline(format!("cannot reach relay '{relay_url}': {e}"))
            })?;
        let (mut ws_write, mut ws_read) = ws.split();

        let client_host = if cfg!(any(target_os = "android", target_os = "ios")) {
            HostKind::Mobile
        } else {
            HostKind::Desktop
        };

        let hello = RelayFrame::Hello {
            role: RelayRole::Client,
            device_id: identity.device_id.clone(),
            device_name: identity.device_name.clone(),
            host: client_host,
            workspace_dir: None,
            id_token,
        };
        let hello_str = serde_json::to_string(&hello)
            .map_err(|e| OperonError::json("serialize relay Hello", e))?;
        ws_write
            .send(Message::Text(hello_str.into()))
            .await
            .map_err(|e| OperonError::RemoteOffline(format!("relay Hello send failed: {e}")))?;

        match tokio::time::timeout(Duration::from_secs(10), ws_read.next()).await {
            Ok(Some(Ok(Message::Text(txt)))) => match serde_json::from_str::<RelayFrame>(&txt) {
                Ok(RelayFrame::Welcome { .. }) => {}
                Ok(RelayFrame::AuthError { message }) => {
                    return Err(OperonError::AuthRequired(format!(
                        "relay rejected Google sign-in: {message}"
                    )));
                }
                other => {
                    return Err(OperonError::RemoteOffline(format!(
                        "unexpected relay handshake response: {other:?}"
                    )));
                }
            },
            _ => {
                return Err(OperonError::RemoteOffline(
                    "timed out waiting for relay Welcome".to_string(),
                ));
            }
        }

        let (tx, mut rx) = mpsc::unbounded_channel::<RelayFrame>();
        let tx_ping = tx.clone();

        let writer_handle = tokio::spawn(async move {
            let mut ping_interval = tokio::time::interval(PING_INTERVAL);
            ping_interval.tick().await;
            loop {
                tokio::select! {
                    _ = ping_interval.tick() => {
                        let ts = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
                        let Ok(txt) = serde_json::to_string(&RelayFrame::Ping { ts }) else { continue };
                        if ws_write.send(Message::Text(txt.into())).await.is_err() {
                            break;
                        }
                    }
                    maybe_frame = rx.recv() => {
                        let Some(frame) = maybe_frame else { break };
                        let Ok(txt) = serde_json::to_string(&frame) else { continue };
                        if ws_write.send(Message::Text(txt.into())).await.is_err() {
                            break;
                        }
                    }
                }
            }
        });

        let pending_rpcs = Arc::clone(&self.pending_rpcs);
        let pending_list = Arc::clone(&self.pending_list);

        let reader_handle = tokio::spawn(async move {
            while let Some(msg_res) = ws_read.next().await {
                let Ok(msg) = msg_res else {
                    break;
                };
                let text = match msg {
                    Message::Text(t) => t,
                    Message::Close(_) => break,
                    _ => continue,
                };
                let Ok(frame) = serde_json::from_str::<RelayFrame>(&text) else {
                    continue;
                };

                match frame {
                    RelayFrame::Devices { devices } => {
                        if let Some(waiter) = pending_list.lock().await.take() {
                            let _ = waiter.send(devices);
                        }
                    }
                    RelayFrame::Forward {
                        request_id,
                        payload,
                        ..
                    } => {
                        if !request_id.is_empty()
                            && let Some(waiter) = pending_rpcs.lock().await.remove(&request_id)
                        {
                            let _ = waiter.send(Ok(payload));
                            continue;
                        }
                        if let Some(sink) = local_sink.as_ref() {
                            let _ = sink.send_frame(&payload).await;
                        }
                    }
                    RelayFrame::PeerOffline {
                        target_device_id,
                        request_id,
                    } => {
                        if let Some(req_id) = request_id
                            && let Some(waiter) = pending_rpcs.lock().await.remove(&req_id)
                        {
                            let _ = waiter.send(Err(RpcError::new(
                                ERR_REMOTE_OFFLINE,
                                format!("remote host '{target_device_id}' is offline"),
                            )));
                        }
                    }
                    RelayFrame::AuthError { .. } => break,
                    _ => {}
                }
            }

            let mut pending = pending_rpcs.lock().await;
            for (_, tx) in pending.drain() {
                let _ = tx.send(Err(RpcError::new(
                    ERR_REMOTE_OFFLINE,
                    "relay connection dropped",
                )));
            }
        });

        *guard = Some(RelayClientConnection {
            relay_url,
            device_id: identity.device_id,
            tx: tx_ping.clone(),
            reader_handle,
            writer_handle,
        });

        Ok(tx_ping)
    }
}
