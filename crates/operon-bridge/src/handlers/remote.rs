//! Cross-device P2P WebRTC Remote Control JSON-RPC handlers (`remote.*`).

use serde::Deserialize;
use serde_json::{Value, json};

use crate::BridgeState;
use crate::protocol::{ERR_INVALID_PARAMS, ERR_METHOD_NOT_FOUND, RpcError};
use crate::remote::host::build_host_info;
use crate::remote::protocol::{RemoteLiveEvent, RemoteUiState};

#[derive(Debug, Deserialize)]
struct RemoteConnectParams {
    device_id: String,
}

/// Dispatches `remote.*` JSON-RPC methods against [`RemoteClientManager`] & host state.
pub async fn handle(state: &BridgeState, method: &str, params: Value) -> Result<Value, RpcError> {
    match method {
        "remote.devices" => {
            let devices = state
                .remote_client
                .list_devices(&state.config, &state.auth, &state.provider_http)
                .await
                .map_err(|e| RpcError::from_operon(&e))?;
            Ok(json!({ "devices": devices }))
        }

        "remote.connect" => {
            let req: RemoteConnectParams = serde_json::from_value(params).map_err(|err| {
                RpcError::new(
                    ERR_INVALID_PARAMS,
                    format!("invalid params for remote.connect: {err}"),
                )
            })?;
            let device = state
                .remote_client
                .connect(
                    &state.config,
                    &state.auth,
                    &state.provider_http,
                    state.sink(),
                    &req.device_id,
                )
                .await
                .map_err(|e| RpcError::from_operon(&e))?;
            Ok(json!({
                "connected": true,
                "device_id": device.device_id,
                "device": device,
            }))
        }

        "remote.disconnect" => {
            let status = state.remote_client.disconnect().await;
            Ok(json!({
                "connected": status.connected,
                "device_id": status.device_id,
            }))
        }

        "remote.status" => {
            let status = state.remote_client.status(&state.config).await;
            serde_json::to_value(status).map_err(|e| {
                RpcError::new(-32603, format!("failed to serialize RemoteStatus: {e}"))
            })
        }

        "remote.host_info" => {
            let info = build_host_info(state)
                .await
                .map_err(|e| RpcError::new(-32603, e))?;
            serde_json::to_value(info).map_err(|e| {
                RpcError::new(-32603, format!("failed to serialize RemoteHostInfo: {e}"))
            })
        }

        "remote.request_ui_snapshot" => {
            let snap = state.get_cached_ui_state().await;
            Ok(json!({ "state": snap }))
        }

        "remote.ui_sync" => {
            let ui_state: RemoteUiState = serde_json::from_value(params).map_err(|err| {
                RpcError::new(
                    ERR_INVALID_PARAMS,
                    format!("invalid params for remote.ui_sync: {err}"),
                )
            })?;
            state.set_cached_ui_state(ui_state.clone()).await;

            // Host-origin UI navigation pushes directly to connected remote peer sinks
            // (without looping back into the host's own primary sink).
            if ui_state.origin == "host" {
                let notif = json!({
                    "jsonrpc": "2.0",
                    "method": "remote.ui_sync",
                    "params": ui_state,
                })
                .to_string();
                let _ = state.broadcast_sink.send_to_remotes_only(&notif).await;
            } else if let Some(primary) = state.broadcast_sink.primary() {
                let notif = json!({
                    "jsonrpc": "2.0",
                    "method": "remote.ui_sync",
                    "params": ui_state,
                })
                .to_string();
                let _ = primary.send_frame(&notif).await;
            }
            Ok(json!({ "ok": true }))
        }

        "remote.live_event" => {
            let ev: RemoteLiveEvent = serde_json::from_value(params).map_err(|err| {
                RpcError::new(
                    ERR_INVALID_PARAMS,
                    format!("invalid params for remote.live_event: {err}"),
                )
            })?;
            let encoded = serde_json::to_string(&ev)
                .map_err(|e| RpcError::new(-32603, format!("serialize live_event failed: {e}")))?;
            if ev.origin == "host" {
                let notif = json!({
                    "jsonrpc": "2.0",
                    "method": "remote.live_event",
                    "params": ev,
                })
                .to_string();
                if ev.kind == "browser_frame" {
                    let frame_key = format!(
                        "browser_frame:{}",
                        ev.target.as_deref().unwrap_or("default")
                    );
                    state
                        .broadcast_sink
                        .send_latest_to_remotes_only(&frame_key, &notif)
                        .await;
                } else {
                    state.broadcast_sink.send_to_remotes_only(&notif).await;
                }
            } else {
                let send_res = if ev.kind == "browser_frame" {
                    let frame_key = format!(
                        "browser_frame:{}",
                        ev.target.as_deref().unwrap_or("default")
                    );
                    state
                        .remote_client
                        .send_latest_live_event(&frame_key, &encoded)
                        .await
                } else {
                    state.remote_client.send_live_event(&encoded).await
                };
                if send_res.is_err()
                    && let Some(primary) = state.broadcast_sink.primary()
                {
                    let notif = json!({
                        "jsonrpc": "2.0",
                        "method": "remote.live_event",
                        "params": ev,
                    })
                    .to_string();
                    let _ = primary.send_frame(&notif).await;
                }
            }
            Ok(json!({ "ok": true }))
        }

        _ => Err(RpcError::new(
            ERR_METHOD_NOT_FOUND,
            format!("method not found: {method}"),
        )),
    }
}
