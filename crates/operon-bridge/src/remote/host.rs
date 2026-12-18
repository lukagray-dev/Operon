//! Desktop / VS Code outbound Remote Control host listener (`remote/host.rs`).
//!
//! What this file does:
//! - Maintains an outbound WebSocket connection from Desktop / VS Code `operon` to
//!   `operon-relay` authenticated via Google ID token (zero open local ports).
//! - Reconnects with exponential backoff (`1s` -> `30s` cap) and 20s ping/pong keepalives.
//! - Executes incoming allowlisted remote Work/session JSON-RPC calls locally through
//!   `RpcRouter::handle_local_json_str` and streams `session.event` / `storage.changed`
//!   notifications back to connected Mobile clients via `BroadcastSink`.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures_util::{SinkExt, StreamExt};
use operon_rs::config::schema::HostKind;
use operon_rs::sync::device::load_or_init_device_identity;
use serde_json::Value;
use tokio::sync::{RwLock, mpsc};
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;

use crate::RpcRouter;
use crate::protocol::{ERR_PERMISSION_DENIED, RpcError, RpcResponse};
use crate::transport::{RpcSink, SinkFuture};

use super::protocol::{RelayFrame, RelayRole};
use super::resolve_relay_url;

const PING_INTERVAL: Duration = Duration::from_secs(20);
const INITIAL_BACKOFF: Duration = Duration::from_secs(1);
const MAX_BACKOFF: Duration = Duration::from_secs(30);
const REMOTE_HOST_SINK_KEY: &str = "remote_host";

/// Returns `true` when `method` is permitted to be invoked remotely by Mobile Remote Cockpit.
#[must_use]
pub fn is_allowed_remote_method(method: &str) -> bool {
    matches!(
        method,
        "system.ping"
            | "system.info"
            | "settings.get"
            | "mcp.list"
            | "provider.list"
            | "provider.model_metadata"
            | "approval.respond"
            | "ask.respond"
    ) || method.starts_with("session.")
        || method.starts_with("workspace.")
}

/// Secondary [`RpcSink`] forwarding local `session.event` and `storage.changed` notifications
/// over the relay WebSocket to all Mobile clients currently interacting with this host.
struct RemoteHostSink {
    host_device_id: String,
    active_clients: Arc<RwLock<HashSet<String>>>,
    relay_tx: mpsc::UnboundedSender<RelayFrame>,
}

impl RpcSink for RemoteHostSink {
    fn send_frame<'a>(&'a self, json: &'a str) -> SinkFuture<'a> {
        let payload = json.to_string();
        Box::pin(async move {
            let clients: Vec<String> = self.active_clients.read().await.iter().cloned().collect();
            for client_id in clients {
                let frame = RelayFrame::Forward {
                    request_id: String::new(),
                    target_device_id: client_id,
                    from_device_id: Some(self.host_device_id.clone()),
                    payload: payload.clone(),
                };
                if self.relay_tx.send(frame).is_err() {
                    return Err("remote relay host channel closed".to_string());
                }
            }
            Ok(())
        })
    }
}

/// Spawns the background outbound Remote Control host loop for Desktop / VS Code daemons.
#[must_use]
pub fn spawn_remote_host_loop(router: RpcRouter, host_kind: HostKind) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut backoff = INITIAL_BACKOFF;
        loop {
            let state = router.state();
            let app_cfg = match state.config.load_app().await {
                Ok(cfg) => cfg,
                Err(_) => {
                    wait_or_notify(state.remote_wake_notify(), Duration::from_secs(5)).await;
                    continue;
                }
            };

            let relay_url = resolve_relay_url(&app_cfg);
            let signed_in = state
                .auth
                .status()
                .await
                .map(|s| s.signed_in)
                .unwrap_or(false);

            if !app_cfg.sync.remote_enabled || !signed_in || relay_url.is_none() {
                wait_or_notify(state.remote_wake_notify(), Duration::from_secs(10)).await;
                backoff = INITIAL_BACKOFF;
                continue;
            }

            let url = relay_url.expect("checked Some");
            match run_single_host_session(&router, host_kind, &url, &app_cfg.workspace.default_dir)
                .await
            {
                Ok(()) => {
                    backoff = INITIAL_BACKOFF;
                }
                Err(err) => {
                    tracing::debug!("remote host relay session ended: {err}");
                }
            }

            state
                .broadcast_sink
                .remove_remote_sink(REMOTE_HOST_SINK_KEY)
                .await;

            wait_or_notify(state.remote_wake_notify(), backoff).await;
            backoff = (backoff * 2).min(MAX_BACKOFF);
        }
    })
}

async fn run_single_host_session(
    router: &RpcRouter,
    host_kind: HostKind,
    relay_url: &str,
    default_workspace: &str,
) -> Result<(), String> {
    let state = router.state();
    let id_token = state
        .auth
        .get_valid_id_token()
        .await
        .map_err(|e| format!("cannot obtain Google id_token: {e}"))?;
    let identity = load_or_init_device_identity(state.config.paths(), state.config.locks())
        .await
        .map_err(|e| format!("cannot resolve device identity: {e}"))?;

    let (ws, _) = tokio_tungstenite::connect_async(relay_url)
        .await
        .map_err(|e| format!("relay WebSocket connect failed: {e}"))?;
    let (mut ws_write, mut ws_read) = ws.split();

    let hello = RelayFrame::Hello {
        role: RelayRole::Host,
        device_id: identity.device_id.clone(),
        device_name: identity.device_name.clone(),
        host: host_kind,
        workspace_dir: Some(default_workspace.to_string()),
        id_token,
    };
    let hello_json =
        serde_json::to_string(&hello).map_err(|e| format!("serialize Hello failed: {e}"))?;
    ws_write
        .send(Message::Text(hello_json.into()))
        .await
        .map_err(|e| format!("failed to send Hello: {e}"))?;

    // Expect `Welcome` (or `AuthError`) before registering sink.
    match tokio::time::timeout(Duration::from_secs(10), ws_read.next()).await {
        Ok(Some(Ok(Message::Text(txt)))) => match serde_json::from_str::<RelayFrame>(&txt) {
            Ok(RelayFrame::Welcome { .. }) => {}
            Ok(RelayFrame::AuthError { message }) => {
                return Err(format!("relay auth rejected: {message}"));
            }
            other => {
                return Err(format!("unexpected frame during handshake: {other:?}"));
            }
        },
        _ => return Err("timed out waiting for relay Welcome".to_string()),
    }

    let (tx, mut rx) = mpsc::unbounded_channel::<RelayFrame>();
    let active_clients = Arc::new(RwLock::new(HashSet::<String>::new()));

    let remote_sink: Arc<dyn RpcSink> = Arc::new(RemoteHostSink {
        host_device_id: identity.device_id.clone(),
        active_clients: Arc::clone(&active_clients),
        relay_tx: tx.clone(),
    });
    state
        .broadcast_sink
        .set_remote_sink(REMOTE_HOST_SINK_KEY, remote_sink)
        .await;

    let writer_task = tokio::spawn(async move {
        while let Some(frame) = rx.recv().await {
            let Ok(text) = serde_json::to_string(&frame) else {
                continue;
            };
            if ws_write.send(Message::Text(text.into())).await.is_err() {
                break;
            }
        }
    });

    let mut ping_interval = tokio::time::interval(PING_INTERVAL);
    ping_interval.tick().await;
    let wake = state.remote_wake_notify();

    loop {
        tokio::select! {
            _ = wake.notified() => {
                // Re-evaluate config/auth (e.g. sign-out or remote_enabled toggled off).
                let cfg = state.config.load_app().await.unwrap_or_default();
                let signed_in = state.auth.status().await.map(|s| s.signed_in).unwrap_or(false);
                if !cfg.sync.remote_enabled || !signed_in || resolve_relay_url(&cfg).as_deref() != Some(relay_url) {
                    break;
                }
            }
            _ = ping_interval.tick() => {
                let ts = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
                if tx.send(RelayFrame::Ping { ts }).is_err() {
                    break;
                }
            }
            msg_opt = ws_read.next() => {
                let Some(Ok(msg)) = msg_opt else {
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
                    RelayFrame::Forward { request_id, from_device_id: Some(sender), payload, .. } => {
                        active_clients.write().await.insert(sender.clone());
                        let router_cloned = router.clone();
                        let tx_cloned = tx.clone();
                        let host_id = identity.device_id.clone();
                        tokio::spawn(async move {
                            let reply = execute_remote_rpc(&router_cloned, &payload).await;
                            if let Some(reply_str) = reply {
                                let _ = tx_cloned.send(RelayFrame::Forward {
                                    request_id,
                                    target_device_id: sender,
                                    from_device_id: Some(host_id),
                                    payload: reply_str,
                                });
                            }
                        });
                    }
                    RelayFrame::PeerOffline { target_device_id, .. } => {
                        active_clients.write().await.remove(&target_device_id);
                    }
                    RelayFrame::AuthError { message } => {
                        writer_task.abort();
                        return Err(format!("relay auth error: {message}"));
                    }
                    _ => {}
                }
            }
        }
    }

    writer_task.abort();
    Ok(())
}

async fn execute_remote_rpc(router: &RpcRouter, raw_payload: &str) -> Option<String> {
    if let Ok(parsed) = serde_json::from_str::<Value>(raw_payload)
        && let Some(method) = parsed.get("method").and_then(Value::as_str)
        && !is_allowed_remote_method(method)
    {
        let id = parsed.get("id")?.clone();
        return Some(
            RpcResponse::err(
                id,
                RpcError::new(
                    ERR_PERMISSION_DENIED,
                    format!("method '{method}' is not permitted over Remote Control"),
                ),
            )
            .to_json_string(),
        );
    }

    router.handle_local_json_str(raw_payload).await
}

async fn wait_or_notify(notify: &Arc<tokio::sync::Notify>, dur: Duration) {
    let _ = tokio::time::timeout(dur, notify.notified()).await;
}
