//! Mobile Remote Cockpit JSON-RPC handlers (`remote.devices`, `remote.connect`,
//! `remote.disconnect`, `remote.status`).

use serde::Deserialize;
use serde_json::{Value, json};

use crate::BridgeState;
use crate::protocol::{ERR_INVALID_PARAMS, ERR_METHOD_NOT_FOUND, RpcError};

#[derive(Debug, Deserialize)]
struct RemoteConnectParams {
    device_id: String,
}

/// Dispatches `remote.*` JSON-RPC methods through [`RemoteClientManager`].
pub async fn handle(
    state: &BridgeState,
    method: &str,
    params: Value,
) -> Result<Value, RpcError> {
    match method {
        "remote.devices" => {
            let devices = state
                .remote_client
                .list_devices(&state.config, &state.auth, state.sink())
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
                .connect(&state.config, &state.auth, state.sink(), &req.device_id)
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

        _ => Err(RpcError::new(
            ERR_METHOD_NOT_FOUND,
            format!("method not found: {method}"),
        )),
    }
}
