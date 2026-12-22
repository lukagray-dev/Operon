//! Mobile P2P WebRTC Remote Control client (`remote/client.rs`).
//!
//! What this file does:
//! - Lists Desktop, VS Code, and Chrome hosts via stateless Firebase RTDB REST `GET`
//!   (`remote.devices`, zero persistent connections).
//! - Connects to a chosen host using Fast Non-Trickle ICE (`str0m` Offer) + short-lived
//!   Firebase SSE on `/answer.json`, closing the SSE immediately and deleting signaling
//!   nodes once the `"operon-rpc"` DataChannel opens.
//! - Implements **full AnyDesk-style thin-controller routing**: when connected, ALL
//!   application RPCs (`session.*` for both Work & Research, `workspace.*`, `viewer.*`,
//!   `browser.*`, `terminal.*`, `settings.*`, `provider.*`, `mcp.*`, `cron.*`,
//!   `side_chat.*`, `approval.respond`, `ask.respond`, `shell.{open_external,open_browser,open_in,open_file,open_diff}`,
//!   `remote.ui_sync`, `remote.request_ui_snapshot`, `remote.host_info`) execute on the
//!   remote host while `remote.{devices,connect,disconnect,status}`, `auth.*`, `sync.*`,
//!   `voice.*`, `system.ping`, `system.info`, and local-only `shell.*` calls stay on Mobile.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use operon_rs::config::ConfigStore;
use operon_rs::config::schema::HostKind;
use operon_rs::error::{OperonError, Result as EngineResult};
use operon_rs::providers::ProviderHttpClient;
use operon_rs::sync::device::load_or_init_device_identity;
use operon_rs::sync::oauth::{GoogleAuthManager, resolve_firebase_config};
use serde_json::{Value, json};
use tokio::sync::{Mutex as AsyncMutex, RwLock, oneshot};
use ulid::Ulid;

use crate::protocol::{ERR_REMOTE_OFFLINE, RpcError};
use crate::transport::RpcSink;

use super::RemoteStatusResult;
use super::host::P2pFrame;
use super::protocol::{RemoteDeviceInfo, SdpSignalPayload, now_epoch_ms};
use super::signaling::FirebaseSignalingClient;
use super::webrtc::{IceGatherOptions, PeerEvent, WebRtcPeer, create_offer_session};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const DEFAULT_RPC_TIMEOUT: Duration = Duration::from_secs(30);
const LONG_RPC_TIMEOUT: Duration = Duration::from_secs(120);

fn rpc_timeout_for(raw_json: &str) -> Duration {
    let method = serde_json::from_str::<Value>(raw_json)
        .ok()
        .and_then(|v| v.get("method").and_then(Value::as_str).map(str::to_string));
    match method.as_deref() {
        Some(
            "viewer.git_commit"
            | "mcp.install_npm"
            | "mcp.install_marketplace"
            | "mcp.discover_skills"
            | "mcp.import_archive"
            | "mcp.signin"
            | "provider.discover",
        ) => LONG_RPC_TIMEOUT,
        _ => DEFAULT_RPC_TIMEOUT,
    }
}

type PendingRpcMap = Arc<AsyncMutex<HashMap<String, oneshot::Sender<Result<String, RpcError>>>>>;

/// Manages Mobile's active `str0m` P2P WebRTC DataChannel and transparent full-host RPC proxying.
pub struct RemoteClientManager {
    active_target: Arc<RwLock<Option<RemoteDeviceInfo>>>,
    active_peer: Arc<RwLock<Option<WebRtcPeer>>>,
    active_conn_id: Arc<AtomicU64>,
    pending_rpcs: PendingRpcMap,
    connect_lock: AsyncMutex<()>,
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
            active_target: Arc::new(RwLock::new(None)),
            active_peer: Arc::new(RwLock::new(None)),
            active_conn_id: Arc::new(AtomicU64::new(0)),
            pending_rpcs: Arc::new(AsyncMutex::new(HashMap::new())),
            connect_lock: AsyncMutex::new(()),
        }
    }

    /// Returns the current P2P Remote Control connection status.
    pub async fn status(&self, config: &ConfigStore) -> RemoteStatusResult {
        let app_cfg = config.load_app().await.unwrap_or_default();
        let p2p_configured = resolve_firebase_config(&app_cfg).is_some();
        let target = self.active_target.read().await.clone();
        let peer_alive = self
            .active_peer
            .read()
            .await
            .as_ref()
            .is_some_and(|p| !p.is_closed());
        let connected = target.is_some() && peer_alive;
        RemoteStatusResult {
            connected,
            device_id: connected
                .then(|| target.as_ref().map(|d| d.device_id.clone()))
                .flatten(),
            device: connected.then_some(target).flatten(),
            transport: "webrtc",
            p2p_configured,
        }
    }

    /// Lists Desktop / VS Code / Chrome hosts sharing the user's Google account via Firebase REST `GET`.
    pub async fn list_devices(
        &self,
        config: &ConfigStore,
        auth: &GoogleAuthManager,
        http: &ProviderHttpClient,
    ) -> EngineResult<Vec<RemoteDeviceInfo>> {
        let app_cfg = config.load_app().await?;
        let fb_cfg = resolve_firebase_config(&app_cfg).ok_or_else(|| {
            OperonError::Validation(
                "Firebase P2P signaling is not configured in this build.".to_string(),
            )
        })?;
        let fb_session = auth.get_valid_firebase_session().await?;
        let signaling = FirebaseSignalingClient::new(http.clone(), fb_cfg.database_url);
        signaling.list_devices(&fb_session).await
    }

    /// Establishes a direct `str0m` P2P WebRTC DataChannel to `target_id` (`peer_key` preferred,
    /// falling back to `device_id` match).
    pub async fn connect(
        &self,
        config: &ConfigStore,
        auth: &GoogleAuthManager,
        http: &ProviderHttpClient,
        local_sink: Option<Arc<dyn RpcSink>>,
        target_id: &str,
    ) -> EngineResult<RemoteDeviceInfo> {
        let clean_target = target_id.trim();
        if clean_target.is_empty() {
            return Err(OperonError::Validation(
                "remote.connect requires a non-empty device_id".to_string(),
            ));
        }

        let _guard = self.connect_lock.lock().await;
        // Close any previous peer cleanly before starting a fresh handshake.
        let _ = self.disconnect().await;

        let app_cfg = config.load_app().await?;
        let fb_cfg = resolve_firebase_config(&app_cfg).ok_or_else(|| {
            OperonError::Validation(
                "Firebase P2P signaling is not configured in this build.".to_string(),
            )
        })?;
        let fb_session = auth.get_valid_firebase_session().await?;
        let signaling = FirebaseSignalingClient::new(http.clone(), fb_cfg.database_url);

        let devices = signaling.list_devices(&fb_session).await?;
        let matched = devices
            .into_iter()
            .find(|d| {
                (d.peer_key.as_deref() == Some(clean_target) || d.device_id == clean_target)
                    && d.online
            })
            .ok_or_else(|| {
                OperonError::RemoteOffline(format!(
                    "remote host '{clean_target}' is offline or unreachable"
                ))
            })?;

        let peer_key = matched
            .peer_key
            .clone()
            .unwrap_or_else(|| matched.device_id.clone());
        let identity = load_or_init_device_identity(config.paths(), config.locks()).await?;
        let from_peer = identity.peer_key(if cfg!(any(target_os = "android", target_os = "ios")) {
            HostKind::Mobile
        } else {
            HostKind::Desktop
        });

        let (peer, offer_sdp, mut ev_rx, _task) = create_offer_session(IceGatherOptions::default())
            .await
            .map_err(OperonError::RemoteOffline)?;

        let sig_session_id = format!("sig_{}", Ulid::new());
        let offer_payload = SdpSignalPayload {
            sdp_type: "offer".to_string(),
            sdp: offer_sdp,
            session_id: sig_session_id.clone(),
            from_peer,
            created_at_ms: now_epoch_ms(),
        };

        // Clear any stale answer, then open short-lived SSE + publish Offer.
        let _ = signaling.clear_answer(&fb_session, &peer_key).await;
        let sse_fut =
            signaling.await_answer_sse(&fb_session, &peer_key, &sig_session_id, CONNECT_TIMEOUT);
        signaling
            .put_offer(&fb_session, &peer_key, &offer_payload)
            .await?;

        // Dropping `sse_fut` as soon as the Answer returns closes the Spark SSE socket immediately.
        let answer_res = sse_fut.await;
        let answer = match answer_res {
            Ok(a) => a,
            Err(err) => {
                peer.close();
                let _ = signaling.clear_signaling(&fb_session, &peer_key).await;
                return Err(err);
            }
        };

        if let Err(err) = peer.accept_answer(answer.sdp).await {
            peer.close();
            let _ = signaling.clear_signaling(&fb_session, &peer_key).await;
            return Err(OperonError::RemoteOffline(err));
        }

        // Await `PeerEvent::Open` on the DataChannel.
        let opened = tokio::time::timeout(CONNECT_TIMEOUT, async {
            loop {
                match ev_rx.recv().await {
                    Some(PeerEvent::Open) => return Ok(()),
                    Some(PeerEvent::Closed(reason)) => return Err(reason),
                    None => return Err("WebRTC peer closed during connect".to_string()),
                    _ => {}
                }
            }
        })
        .await;

        // Clean signaling nodes right after handshake finishes (Nexus clean-slate rule).
        let _ = signaling.clear_signaling(&fb_session, &peer_key).await;

        match opened {
            Ok(Ok(())) => {}
            Ok(Err(reason)) => {
                peer.close();
                return Err(OperonError::RemoteOffline(reason));
            }
            Err(_) => {
                peer.close();
                return Err(OperonError::RemoteOffline(format!(
                    "timed out establishing direct P2P DataChannel to '{}'",
                    matched.name
                )));
            }
        }

        let conn_id = self.active_conn_id.fetch_add(1, Ordering::SeqCst) + 1;
        *self.active_target.write().await = Some(matched.clone());
        *self.active_peer.write().await = Some(peer.clone());

        // Spawn reader pumping replies & unsolicited host notifications onto Mobile's `RpcSink`.
        let pending_rpcs = Arc::clone(&self.pending_rpcs);
        let active_target_state = Arc::clone(&self.active_target);
        let active_peer_state = Arc::clone(&self.active_peer);
        let active_conn_id_state = Arc::clone(&self.active_conn_id);
        let active_target_ref = Arc::new(matched.device_id.clone());
        tokio::spawn(async move {
            let mut close_reason = "disconnected".to_string();
            while let Some(ev) = ev_rx.recv().await {
                match ev {
                    PeerEvent::Message(raw) => {
                        let Ok(frame) = serde_json::from_str::<P2pFrame>(&raw) else {
                            continue;
                        };
                        match frame {
                            P2pFrame::RpcResponse {
                                request_id,
                                payload,
                            } => {
                                if let Some(tx) = pending_rpcs.lock().await.remove(&request_id) {
                                    let _ = tx.send(Ok(payload));
                                }
                            }
                            P2pFrame::Notification { payload } => {
                                if let Some(sink) = local_sink.as_ref() {
                                    let _ = sink.send_frame(&payload).await;
                                }
                            }
                            P2pFrame::LiveEvent { payload } => {
                                if let Some(sink) = local_sink.as_ref() {
                                    let notif = json!({
                                        "jsonrpc": "2.0",
                                        "method": "remote.live_event",
                                        "params": serde_json::from_str::<Value>(&payload).unwrap_or(Value::Null),
                                    })
                                    .to_string();
                                    let _ = sink.send_frame(&notif).await;
                                }
                            }
                            P2pFrame::RpcRequest { .. } => {}
                        }
                    }
                    PeerEvent::Closed(reason) => {
                        close_reason = reason;
                        break;
                    }
                    PeerEvent::Open => {}
                }
            }

            // Only tear down shared state if this reader still owns the active connection ID.
            if active_conn_id_state.load(Ordering::SeqCst) == conn_id {
                *active_target_state.write().await = None;
                *active_peer_state.write().await = None;

                let mut pending = pending_rpcs.lock().await;
                for (_, tx) in pending.drain() {
                    let _ = tx.send(Err(RpcError::new(
                        ERR_REMOTE_OFFLINE,
                        format!("remote connection lost: {close_reason}"),
                    )));
                }
                drop(pending);

                if let Some(sink) = local_sink.as_ref() {
                    let notif = json!({
                        "jsonrpc": "2.0",
                        "method": "remote.disconnected",
                        "params": {
                            "device_id": active_target_ref.as_str(),
                            "reason": close_reason,
                        }
                    })
                    .to_string();
                    let _ = sink.send_frame(&notif).await;
                }
            }
        });

        Ok(matched)
    }

    /// Disconnects cleanly (`Bye`), fails pending RPCs, and clears local target state.
    pub async fn disconnect(&self) -> RemoteStatusResult {
        self.active_conn_id.fetch_add(1, Ordering::SeqCst);
        *self.active_target.write().await = None;
        if let Some(peer) = self.active_peer.write().await.take() {
            peer.close();
        }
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
            transport: "webrtc",
            p2p_configured: false,
        }
    }

    /// Returns `true` when `method` should proxy over the active P2P DataChannel to the host.
    ///
    /// Full AnyDesk-style control: when connected, **both Work and Research**, file viewing
    /// (`viewer.*`), Desktop built-in browser (`browser.*`), terminal (`terminal.*`), remote
    /// host links/apps (`shell.{open_external,open_browser,open_in,open_file,open_diff}`),
    /// Settings, Providers, MCP, Cron, Side Chat, Approvals, and UI sync run on the host.
    /// Connection/auth/local-sync/system-health and explicit `local_only: true` links stay local.
    pub async fn should_proxy_to_remote(&self, method: &str, params: &Value) -> bool {
        let alive = self
            .active_peer
            .read()
            .await
            .as_ref()
            .is_some_and(|p| !p.is_closed());
        if !alive {
            if self.active_target.read().await.is_some() {
                *self.active_target.write().await = None;
            }
            return false;
        }

        if matches!(
            method,
            "remote.devices"
                | "remote.connect"
                | "remote.disconnect"
                | "remote.status"
                | "remote.live_event"
                | "system.ping"
                | "system.info"
                | "shell.open_settings"
                | "shell.pick_directory"
                | "shell.save_file"
                | "shell.share_file"
                | "shell.notify"
                | "shell.fetch_avatar"
        ) || method.starts_with("auth.")
            || method.starts_with("sync.")
            || method.starts_with("voice.")
        {
            return false;
        }

        if method == "shell.open_external"
            && params.get("local_only").and_then(Value::as_bool) == Some(true)
        {
            return false;
        }

        matches!(
            method,
            "approval.respond"
                | "ask.respond"
                | "remote.ui_sync"
                | "remote.request_ui_snapshot"
                | "remote.host_info"
                | "shell.open_external"
                | "shell.open_browser"
                | "shell.open_in"
                | "shell.open_file"
                | "shell.open_diff"
        ) || method.starts_with("session.")
            || method.starts_with("workspace.")
            || method.starts_with("viewer.")
            || method.starts_with("browser.")
            || method.starts_with("terminal.")
            || method.starts_with("settings.")
            || method.starts_with("provider.")
            || method.starts_with("mcp.")
            || method.starts_with("cron.")
            || method.starts_with("side_chat.")
    }

    /// Sends a high-frequency fire-and-forget UI stroke (`draft_text`, `popover`, `click`)
    /// directly across the DataChannel with zero RPC response wait.
    pub async fn send_live_event(&self, event_json: &str) -> Result<(), RpcError> {
        let peer = self
            .active_peer
            .read()
            .await
            .clone()
            .filter(|p| !p.is_closed())
            .ok_or_else(|| RpcError::new(ERR_REMOTE_OFFLINE, "no remote host connected"))?;
        let encoded = serde_json::to_string(&P2pFrame::LiveEvent {
            payload: event_json.to_string(),
        })
        .map_err(|e| RpcError::new(-32603, format!("serialize live_event failed: {e}")))?;
        peer.send_text(encoded)
            .map_err(|e| RpcError::new(ERR_REMOTE_OFFLINE, e))
    }

    /// Sends a coalesced latest-frame-wins live event (e.g. `browser_frame` preview).
    pub async fn send_latest_live_event(
        &self,
        key: &str,
        event_json: &str,
    ) -> Result<(), RpcError> {
        let peer = self
            .active_peer
            .read()
            .await
            .clone()
            .filter(|p| !p.is_closed())
            .ok_or_else(|| RpcError::new(ERR_REMOTE_OFFLINE, "no remote host connected"))?;
        let encoded = serde_json::to_string(&P2pFrame::LiveEvent {
            payload: event_json.to_string(),
        })
        .map_err(|e| RpcError::new(-32603, format!("serialize live_event failed: {e}")))?;
        peer.send_latest_frame(key, encoded)
            .map_err(|e| RpcError::new(ERR_REMOTE_OFFLINE, e))
    }

    /// Forwards a raw JSON-RPC 2.0 request over the active `str0m` DataChannel and awaits reply.
    pub async fn forward_rpc(&self, raw_json: &str) -> Result<String, RpcError> {
        let peer = self
            .active_peer
            .read()
            .await
            .clone()
            .filter(|p| !p.is_closed())
            .ok_or_else(|| RpcError::new(ERR_REMOTE_OFFLINE, "no remote host connected"))?;

        let target_name = self
            .active_target
            .read()
            .await
            .as_ref()
            .map_or_else(|| "host".to_string(), |d| d.name.clone());

        let timeout = rpc_timeout_for(raw_json);
        let request_id = format!("rem_{}", Ulid::new());
        let (reply_tx, reply_rx) = oneshot::channel();
        self.pending_rpcs
            .lock()
            .await
            .insert(request_id.clone(), reply_tx);

        let frame = P2pFrame::RpcRequest {
            request_id: request_id.clone(),
            payload: raw_json.to_string(),
        };
        let encoded = serde_json::to_string(&frame)
            .map_err(|e| RpcError::new(-32603, format!("serialize P2P RPC failed: {e}")))?;

        if let Err(err) = peer.send_text(encoded) {
            self.pending_rpcs.lock().await.remove(&request_id);
            return Err(RpcError::new(ERR_REMOTE_OFFLINE, err));
        }

        match tokio::time::timeout(timeout, reply_rx).await {
            Ok(Ok(outcome)) => outcome,
            Ok(Err(_)) => Err(RpcError::new(
                ERR_REMOTE_OFFLINE,
                format!("remote host '{target_name}' disconnected"),
            )),
            Err(_) => {
                self.pending_rpcs.lock().await.remove(&request_id);
                Err(RpcError::new(
                    ERR_REMOTE_OFFLINE,
                    format!("timed out waiting for remote host '{target_name}'"),
                ))
            }
        }
    }
}
