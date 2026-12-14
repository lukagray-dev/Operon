//! JSON-RPC 2.0 handlers for native desktop voice dictation (`voice.start`, `voice.stop`).

use serde::Deserialize;
use serde_json::{Value, json};

use crate::BridgeState;
use crate::protocol::{ERR_INTERNAL, ERR_INVALID_PARAMS, ERR_METHOD_NOT_FOUND, RpcError};

#[derive(Debug, Default, Deserialize)]
struct VoiceStartParams {
    #[serde(default)]
    lang: Option<String>,
}

/// Dispatches `voice.*` JSON-RPC methods (`voice.start`, `voice.stop`).
pub async fn handle(
    state: &BridgeState,
    method: &str,
    params: Value,
) -> Result<Value, RpcError> {
    match method {
        "voice.start" => {
            let req: VoiceStartParams = serde_json::from_value(params).map_err(|err| {
                RpcError::new(
                    ERR_INVALID_PARAMS,
                    format!("invalid params for voice.start: {err}"),
                )
            })?;

            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            {
                let res = state
                    .voice
                    .start(req.lang, state.sink())
                    .await
                    .map_err(|err| RpcError::new(ERR_INTERNAL, err))?;
                serde_json::to_value(res).map_err(|err| {
                    RpcError::new(
                        ERR_INTERNAL,
                        format!("failed to serialize VoiceStartResult: {err}"),
                    )
                })
            }

            #[cfg(any(target_os = "android", target_os = "ios"))]
            {
                let _ = (state, req);
                Ok(json!({
                    "supported": false,
                    "reason": "Native desktop voice recognition is not used on mobile.",
                }))
            }
        }

        "voice.stop" => {
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            {
                let stopped = state.voice.stop().await;
                Ok(json!({ "stopped": stopped }))
            }

            #[cfg(any(target_os = "android", target_os = "ios"))]
            {
                let _ = state;
                Ok(json!({ "stopped": false }))
            }
        }

        _ => Err(RpcError::new(
            ERR_METHOD_NOT_FOUND,
            format!("method not found: {method}"),
        )),
    }
}
