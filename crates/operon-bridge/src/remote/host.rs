//! Desktop / VS Code / Chrome P2P WebRTC Remote Control host (`remote/host.rs`).
//!
//! What this file does:
//! - Registers presence in Firebase RTDB at `/users/{uid}/devices/{peer_key}` using
//!   periodic REST `PATCH` heartbeats (`25s`) and ETag-cached REST offer polling
//!   (`2s` active / `5s` idle) — **0 persistent RTDB sockets while idle**.
//! - Accepts incoming Non-Trickle SDP Offers via `str0m` (`remote/webrtc.rs`) +
//!   optional Desktop UPnP (`remote/ice.rs`), publishing the SDP Answer back to RTDB.
//! - Once `"operon-rpc"` opens:
//!   - Pushes the host's cached `RemoteUiState` (`remote.ui_snapshot`) so Mobile lands
//!     on the exact same page immediately!
//!   - Registers a per-peer `RemoteHostSink` inside `BroadcastSink` so `session.event`,
//!     `storage.changed`, and host-origin `remote.ui_sync` stream over P2P.
//!   - Executes allowlisted JSON-RPC methods (full Work + Research + Settings + Cron + MCP;
//!     `viewer.*` stays blocked) via `RpcRouter::handle_local_json_str`.
//!   - Sends `Bye` and marks presence `online: false` on graceful shutdown.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use operon_rs::config::schema::HostKind;
use operon_rs::sync::device::load_or_init_device_identity;
use operon_rs::sync::oauth::resolve_firebase_config;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{Notify, RwLock};
use tokio::task::JoinHandle;

use crate::RpcRouter;
use crate::protocol::{ERR_PERMISSION_DENIED, RpcError, RpcResponse};
use crate::transport::{RpcSink, SinkFuture};

use super::protocol::{
    DevicePresenceRecord, RemoteHostInfo, RemoteUiState, SdpSignalPayload, now_epoch_ms,
};
use super::signaling::{FirebaseSignalingClient, OfferPollResult};
use super::webrtc::{IceGatherOptions, PeerEvent, WebRtcPeer, accept_offer_session};

const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(25);
const OFFER_POLL_ACTIVE_INTERVAL: Duration = Duration::from_secs(2);
const OFFER_POLL_IDLE_INTERVAL: Duration = Duration::from_secs(5);
const IDLE_BACKOFF_AFTER: Duration = Duration::from_secs(120);
const OFFER_MAX_AGE_MS: u64 = 30_000;
const REMOTE_HOST_SINK_PREFIX: &str = "remote_p2p:";
const HOST_SHELL_RPC_TIMEOUT: Duration = Duration::from_secs(30);
static NEXT_HOST_CONN_ID: AtomicU64 = AtomicU64::new(1);

type ActivePeerMap = Arc<RwLock<HashMap<String, (u64, WebRtcPeer)>>>;

/// Wire envelope carried over the P2P DataChannel distinguishing correlated RPC replies
/// from unsolicited push notifications (`session.event`, `remote.ui_snapshot`, etc.).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum P2pFrame {
    /// JSON-RPC 2.0 request initiated by Mobile.
    RpcRequest { request_id: String, payload: String },
    /// Correlated JSON-RPC 2.0 reply sent by Host.
    RpcResponse { request_id: String, payload: String },
    /// Unsolicited notification pushed by Host (`session.event`, `storage.changed`, `remote.ui_sync`, `remote.ui_snapshot`).
    Notification { payload: String },
    /// High-frequency fire-and-forget UI stroke (`draft_text`, `popover`, `click`, `sidebar_search`).
    LiveEvent { payload: String },
}

/// Handle returned by [`spawn_remote_host_loop`] enabling graceful `online: false` shutdown.
pub struct RemoteHostHandle {
    shutdown: Arc<Notify>,
    task: JoinHandle<()>,
}

impl RemoteHostHandle {
    /// Requests graceful shutdown (sends `Bye`, marks Firebase presence offline) within `timeout`.
    pub async fn shutdown(self, timeout: Duration) {
        self.shutdown.notify_waiters();
        let _ = tokio::time::timeout(timeout, self.task).await;
    }

    /// Aborts the background host loop immediately (used by tests).
    pub fn abort(&self) {
        self.task.abort();
    }
}

/// Returns `true` when `method` is permitted over direct encrypted P2P Remote Control.
/// Privileged native window/updater/settings-tab/picker RPCs remain blocked.
#[must_use]
pub fn is_allowed_remote_method(method: &str) -> bool {
    matches!(
        method,
        "system.ping"
            | "system.info"
            | "mcp.list"
            | "mcp.test"
            | "mcp.browse"
            | "mcp.marketplace"
            | "mcp.install_npm"
            | "mcp.install_marketplace"
            | "mcp.discover_skills"
            | "mcp.import_archive"
            | "mcp.signin"
            | "mcp.icon"
            | "provider.list"
            | "provider.discover"
            | "provider.model_metadata"
            | "approval.respond"
            | "ask.respond"
            | "remote.ui_sync"
            | "remote.live_event"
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
        || method.starts_with("cron.")
        || method.starts_with("side_chat.")
}

fn is_host_shell_method(method: &str) -> bool {
    method.starts_with("browser.")
        || method.starts_with("terminal.")
        || matches!(
            method,
            "shell.open_external"
                | "shell.open_browser"
                | "shell.open_in"
                | "shell.open_file"
                | "shell.open_diff"
        )
}

/// Secondary [`RpcSink`] forwarding local notifications (`session.event`, `storage.changed`,
/// `terminal.output`, host-origin `remote.ui_sync`) over an active P2P WebRTC DataChannel.
struct RemoteHostSink {
    peer: WebRtcPeer,
}

impl RpcSink for RemoteHostSink {
    fn send_frame<'a>(&'a self, json: &'a str) -> SinkFuture<'a> {
        let payload = json.to_string();
        Box::pin(async move {
            let frame = P2pFrame::Notification { payload };
            let encoded = serde_json::to_string(&frame)
                .map_err(|e| format!("failed to serialize P2P notification: {e}"))?;
            self.peer.send_text(encoded)
        })
    }

    fn send_latest_frame<'a>(&'a self, key: &'a str, json: &'a str) -> SinkFuture<'a> {
        let key = key.to_string();
        let payload = json.to_string();
        Box::pin(async move {
            let frame = P2pFrame::Notification { payload };
            let encoded = serde_json::to_string(&frame)
                .map_err(|e| format!("failed to serialize P2P preview notification: {e}"))?;
            self.peer.send_latest_frame(key, encoded)
        })
    }
}

/// Spawns the P2P Remote Control host loop for Desktop, VS Code, or Chrome daemons.
#[must_use]
pub fn spawn_remote_host_loop(router: RpcRouter, host_kind: HostKind) -> RemoteHostHandle {
    let shutdown = Arc::new(Notify::new());
    let shutdown_task = Arc::clone(&shutdown);
    let task = tokio::spawn(async move {
        router.state().set_host_kind(host_kind);
        run_host_supervisor(router, host_kind, shutdown_task).await;
    });
    RemoteHostHandle { shutdown, task }
}

async fn run_host_supervisor(router: RpcRouter, host_kind: HostKind, shutdown: Arc<Notify>) {
    let state = router.state();
    let active_peers: ActivePeerMap = Arc::new(RwLock::new(HashMap::new()));
    let mut last_seen_offer_id: Option<String> = None;
    let mut offer_etag: Option<String> = None;
    let mut was_online = false;
    let mut presence_attempted = false;
    let mut registered_peer_key: Option<String> = None;
    let mut last_fb_client: Option<FirebaseSignalingClient> = None;
    let mut last_activity = tokio::time::Instant::now();
    let mut last_heartbeat = tokio::time::Instant::now() - HEARTBEAT_INTERVAL;

    loop {
        let app_cfg = state.config.load_app().await.unwrap_or_default();
        let fb_cfg = resolve_firebase_config(&app_cfg);
        let signed_in = state
            .auth
            .status()
            .await
            .map(|s| s.signed_in)
            .unwrap_or(false);

        if !app_cfg.sync.remote_enabled || !signed_in || fb_cfg.is_none() {
            if was_online {
                close_all_peers(state, &active_peers).await;
                if let (Some(sig), Some(pk)) = (&last_fb_client, &registered_peer_key)
                    && let Ok(fb_sess) = state.auth.get_valid_firebase_session().await
                {
                    let _ = sig.mark_offline(&fb_sess, pk).await;
                }
                was_online = false;
                offer_etag = None;
            }
            tokio::select! {
                _ = shutdown.notified() => break,
                _ = state.remote_wake_notify().notified() => {}
                _ = tokio::time::sleep(Duration::from_secs(5)) => {}
            }
            continue;
        }

        let fb_cfg = fb_cfg.expect("checked Some");
        let fb_session = match state.auth.get_valid_firebase_session().await {
            Ok(s) => s,
            Err(err) => {
                tracing::debug!("remote host firebase auth unavailable: {err}");
                tokio::select! {
                    _ = shutdown.notified() => break,
                    _ = state.remote_wake_notify().notified() => {}
                    _ = tokio::time::sleep(Duration::from_secs(10)) => {}
                }
                continue;
            }
        };

        let identity =
            match load_or_init_device_identity(state.config.paths(), state.config.locks()).await {
                Ok(id) => id,
                Err(err) => {
                    tracing::debug!("remote host device identity unavailable: {err}");
                    tokio::select! {
                        _ = shutdown.notified() => break,
                        _ = tokio::time::sleep(Duration::from_secs(10)) => {}
                    }
                    continue;
                }
            };

        let peer_key = identity.peer_key(host_kind);
        let signaling =
            FirebaseSignalingClient::new(state.provider_http.clone(), &fb_cfg.database_url);
        registered_peer_key = Some(peer_key.clone());
        last_fb_client = Some(signaling.clone());

        // Publish presence heartbeat every `HEARTBEAT_INTERVAL` (or immediately on boot/wake).
        if !was_online || last_heartbeat.elapsed() >= HEARTBEAT_INTERVAL {
            let record = DevicePresenceRecord {
                device_id: identity.device_id.clone(),
                peer_key: peer_key.clone(),
                name: identity.device_name.clone(),
                host: host_kind,
                online: true,
                last_seen_ms: now_epoch_ms(),
            };
            presence_attempted = true;
            if let Err(err) = signaling.put_presence(&fb_session, &record).await {
                tracing::debug!("remote host presence PATCH failed: {err}");
            } else {
                was_online = true;
                last_heartbeat = tokio::time::Instant::now();
            }
        }

        // Poll `/signaling/{peer_key}/offer.json` with ETag caching.
        match signaling
            .poll_offer(&fb_session, &peer_key, offer_etag.as_deref())
            .await
        {
            Ok(OfferPollResult::NotModified) => {}
            Ok(OfferPollResult::Updated { offer, etag }) => {
                offer_etag = etag;
                if let Some(offer_payload) = offer {
                    let age_ms = now_epoch_ms().saturating_sub(offer_payload.created_at_ms);
                    let is_fresh = offer_payload.sdp_type == "offer"
                        && !offer_payload.sdp.trim().is_empty()
                        && age_ms <= OFFER_MAX_AGE_MS
                        && last_seen_offer_id.as_deref() != Some(offer_payload.session_id.as_str());

                    if is_fresh {
                        last_seen_offer_id = Some(offer_payload.session_id.clone());
                        last_activity = tokio::time::Instant::now();
                        spawn_offer_handler(
                            router.clone(),
                            host_kind,
                            peer_key.clone(),
                            signaling.clone(),
                            fb_session.clone(),
                            offer_payload,
                            Arc::clone(&active_peers),
                        );
                    }
                }
            }
            Err(err) => {
                tracing::debug!("remote host offer poll failed: {err}");
            }
        }

        let poll_wait = if last_activity.elapsed() > IDLE_BACKOFF_AFTER
            && active_peers.read().await.is_empty()
        {
            OFFER_POLL_IDLE_INTERVAL
        } else {
            OFFER_POLL_ACTIVE_INTERVAL
        };

        tokio::select! {
            _ = shutdown.notified() => break,
            _ = state.remote_wake_notify().notified() => {
                last_heartbeat = tokio::time::Instant::now() - HEARTBEAT_INTERVAL;
            }
            _ = tokio::time::sleep(poll_wait) => {}
        }
    }

    // Graceful teardown: notify active peers with Bye and flip presence offline in Firebase.
    // Run whenever we attempted a presence write so even a fast exit during boot cleans up RTDB.
    close_all_peers(state, &active_peers).await;
    if presence_attempted
        && let (Some(sig), Some(pk)) = (last_fb_client, registered_peer_key)
        && let Ok(fb_sess) = state.auth.get_valid_firebase_session().await
    {
        let _ = sig.mark_offline(&fb_sess, &pk).await;
    }
}

async fn close_all_peers(state: &crate::BridgeState, active_peers: &ActivePeerMap) {
    let drained: Vec<(String, (u64, WebRtcPeer))> = active_peers.write().await.drain().collect();
    let had_peers = !drained.is_empty();
    for (from_peer, (_, peer)) in drained {
        peer.close();
        state
            .broadcast_sink
            .remove_remote_sink(&format!("{REMOTE_HOST_SINK_PREFIX}{from_peer}"))
            .await;
    }
    if had_peers {
        emit_host_connection_state(state, false, None).await;
    }
}

async fn emit_host_connection_state(
    state: &crate::BridgeState,
    controlled: bool,
    peer_name: Option<&str>,
) {
    if let Some(primary) = state.broadcast_sink.primary() {
        let notif = json!({
            "jsonrpc": "2.0",
            "method": "remote.host_connection_changed",
            "params": {
                "controlled": controlled,
                "peer_name": peer_name,
            }
        })
        .to_string();
        let _ = primary.send_frame(&notif).await;
    }
}

fn spawn_offer_handler(
    router: RpcRouter,
    host_kind: HostKind,
    host_peer_key: String,
    signaling: FirebaseSignalingClient,
    fb_session: operon_rs::sync::oauth::FirebaseSession,
    offer: SdpSignalPayload,
    active_peers: ActivePeerMap,
) {
    tokio::spawn(async move {
        let Ok((peer, answer_sdp, mut ev_rx, _peer_task)) =
            accept_offer_session(&offer.sdp, IceGatherOptions::default()).await
        else {
            tracing::debug!("failed accepting WebRTC offer session {}", offer.session_id);
            return;
        };

        let answer_payload = SdpSignalPayload {
            sdp_type: "answer".to_string(),
            sdp: answer_sdp,
            session_id: offer.session_id.clone(),
            from_peer: host_peer_key,
            created_at_ms: now_epoch_ms(),
        };
        if let Err(err) = signaling
            .put_answer(&fb_session, &answer_payload.from_peer, &answer_payload)
            .await
        {
            tracing::debug!("failed publishing WebRTC answer SDP: {err}");
            peer.close();
            return;
        }

        let from_peer = offer.from_peer;
        let sink_key = format!("{REMOTE_HOST_SINK_PREFIX}{from_peer}");
        let state = router.state();

        // Replace any stale peer from the same Mobile device using a unique connection ID so
        // the old peer's teardown task can never evict the newly registered peer.
        let conn_id = NEXT_HOST_CONN_ID.fetch_add(1, Ordering::SeqCst);
        if let Some((_, prev)) = active_peers
            .write()
            .await
            .insert(from_peer.clone(), (conn_id, peer.clone()))
        {
            prev.close();
        }

        let mut registered = false;
        while let Some(ev) = ev_rx.recv().await {
            match ev {
                PeerEvent::Open => {
                    registered = true;
                    let remote_sink: Arc<dyn RpcSink> =
                        Arc::new(RemoteHostSink { peer: peer.clone() });
                    state
                        .broadcast_sink
                        .set_remote_sink(sink_key.clone(), remote_sink)
                        .await;

                    // Notify local host UI so it displays the green controlled border outline.
                    emit_host_connection_state(state, true, Some(&from_peer)).await;

                    // Immediately push host's current UI state snapshot so Mobile lands on the exact same page.
                    let snapshot = state.get_cached_ui_state().await;
                    if let Some(ui_state) = snapshot {
                        push_ui_snapshot(&peer, &ui_state);
                    } else if let Ok(app_cfg) = state.config.load_app().await {
                        let fallback = RemoteUiState {
                            active_mode: operon_rs::config::schema::SessionMode::Research,
                            active_session_id: None,
                            workspace_dir: Some(app_cfg.workspace.default_dir)
                                .filter(|s| !s.is_empty()),
                            active_branch_name: None,
                            settings_open: false,
                            active_settings_tab: None,
                            overview_open: false,
                            right_sidebar_open: false,
                            right_sidebar_tab: None,
                            right_sidebar_tabs: None,
                            right_sidebar_active_tab_id: None,
                            review_scope: None,
                            review_selected_file: None,
                            remote_browser_url: None,
                            auto_approve: false,
                            selected_model_by_mode: None,
                            origin: "host".to_string(),
                            seq: 0,
                        };
                        push_ui_snapshot(&peer, &fallback);
                    }
                    let _ = host_kind;
                }
                PeerEvent::Message(raw) => {
                    let Ok(frame) = serde_json::from_str::<P2pFrame>(&raw) else {
                        continue;
                    };
                    match frame {
                        P2pFrame::RpcRequest {
                            request_id,
                            payload,
                        } => {
                            let router_cloned = router.clone();
                            let peer_cloned = peer.clone();
                            tokio::spawn(async move {
                                if let Some(reply_str) =
                                    execute_remote_rpc(&router_cloned, &payload).await
                                    && let Ok(enc) = serde_json::to_string(&P2pFrame::RpcResponse {
                                        request_id,
                                        payload: reply_str,
                                    })
                                {
                                    let _ = peer_cloned.send_text(enc);
                                }
                            });
                        }
                        P2pFrame::LiveEvent { payload } => {
                            if let Some(primary) = router.state().broadcast_sink.primary() {
                                let notif = json!({
                                    "jsonrpc": "2.0",
                                    "method": "remote.live_event",
                                    "params": serde_json::from_str::<Value>(&payload).unwrap_or(Value::Null),
                                })
                                .to_string();
                                let _ = primary.send_frame(&notif).await;
                            }
                        }
                        _ => {}
                    }
                }
                PeerEvent::Closed(reason) => {
                    tracing::debug!("remote peer {from_peer} closed: {reason}");
                    break;
                }
            }
        }

        let mut guard = active_peers.write().await;
        let is_current_owner = guard
            .get(&from_peer)
            .is_some_and(|(active_id, _)| *active_id == conn_id);
        if is_current_owner {
            guard.remove(&from_peer);
        }
        let still_controlled = !guard.is_empty();
        drop(guard);

        if registered && is_current_owner {
            state.broadcast_sink.remove_remote_sink(&sink_key).await;
        }
        if !still_controlled {
            emit_host_connection_state(state, false, None).await;
        }
    });
}

fn push_ui_snapshot(peer: &WebRtcPeer, ui_state: &RemoteUiState) {
    let notif = json!({
        "jsonrpc": "2.0",
        "method": "remote.ui_snapshot",
        "params": ui_state,
    })
    .to_string();
    if let Ok(enc) = serde_json::to_string(&P2pFrame::Notification { payload: notif }) {
        let _ = peer.send_text(enc);
    }
}

/// Builds the host info payload served to Mobile via `remote.host_info`.
pub async fn build_host_info(state: &crate::BridgeState) -> Result<RemoteHostInfo, String> {
    let host_kind = state.host_kind();
    let identity = load_or_init_device_identity(state.config.paths(), state.config.locks())
        .await
        .map_err(|e| e.to_string())?;
    let app_cfg = state.config.load_app().await.unwrap_or_default();
    Ok(RemoteHostInfo {
        device_id: identity.device_id.clone(),
        peer_key: identity.peer_key(host_kind),
        name: identity.device_name,
        host: host_kind,
        os: std::env::consts::OS.to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        workspace_dir: Some(app_cfg.workspace.default_dir).filter(|s| !s.is_empty()),
        allow_terminal_and_apps: app_cfg.sync.remote_allow_terminal_and_apps,
    })
}

async fn execute_remote_rpc(router: &RpcRouter, raw_payload: &str) -> Option<String> {
    if let Ok(parsed) = serde_json::from_str::<Value>(raw_payload)
        && let Some(method) = parsed.get("method").and_then(Value::as_str)
    {
        if !is_allowed_remote_method(method) {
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

        // Enforce Settings -> General -> "Allow remote terminal & external app launch".
        if matches!(method, "terminal.spawn" | "shell.open_in") {
            let app_cfg = router.state().config.load_app().await.unwrap_or_default();
            if !app_cfg.sync.remote_allow_terminal_and_apps {
                let id = parsed.get("id")?.clone();
                return Some(
                    RpcResponse::err(
                        id,
                        RpcError::new(
                            ERR_PERMISSION_DENIED,
                            "Remote terminal and external app launch are disabled on this host.",
                        ),
                    )
                    .to_json_string(),
                );
            }
        }

        // Client-origin `remote.ui_sync` updates host UI directly via primary sink (no echo back).
        if method == "remote.ui_sync"
            && let Some(params) = parsed.get("params")
            && let Ok(ui_state) = serde_json::from_value::<RemoteUiState>(params.clone())
        {
            router.state().set_cached_ui_state(ui_state.clone()).await;
            if let Some(primary) = router.state().broadcast_sink.primary() {
                let notif = json!({
                    "jsonrpc": "2.0",
                    "method": "remote.ui_sync",
                    "params": ui_state,
                })
                .to_string();
                let _ = primary.send_frame(&notif).await;
            }
            let id = parsed.get("id")?;
            return Some(RpcResponse::ok(id.clone(), json!({ "ok": true })).to_json_string());
        }

        // Forward host-shell methods (`browser.*`, `terminal.*`, `shell.*`) to parent Tauri / VS Code / Chrome.
        if is_host_shell_method(method) {
            let id = parsed.get("id")?.clone();
            let params = parsed.get("params").cloned().unwrap_or(Value::Null);
            let outcome = router
                .state()
                .forward_to_host_shell(method, params, HOST_SHELL_RPC_TIMEOUT)
                .await;
            return Some(match outcome {
                Ok(result) => RpcResponse::ok(id, result).to_json_string(),
                Err(err) => RpcResponse::err(id, err).to_json_string(),
            });
        }
    }

    router.handle_local_json_str(raw_payload).await
}
