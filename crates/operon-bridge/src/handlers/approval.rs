//! Interactive permission & clarification response handlers (`approval.*`, `ask.*`).
//!
//! What this file does:
//! - Handles `ask.respond` (selected option or free-text `"Other"` answer) in Phase 4,
//!   and will handle `approval.respond` (`Allow`, `Deny`, `AllowOnce`, `AllowAndAdd`) in Phase 5.
//! - Looks up the active session's `cmd_tx` in `BridgeState.active_sessions` and delivers
//!   the matching `SessionCommand` to resume the suspended `operon-rs` turn.

use operon_rs::events::SessionCommand;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::BridgeState;
use crate::protocol::{ERR_INVALID_PARAMS, ERR_METHOD_NOT_FOUND, RpcError};

#[derive(Debug, Deserialize)]
struct AskRespondParams {
    session_id: String,
    request_id: String,
    answer: String,
}

/// Dispatches `ask.respond` (and Phase 5 `approval.respond`) against `BridgeState.active_sessions`.
pub async fn handle(
    state: &BridgeState,
    method: &str,
    params: Value,
) -> Result<Value, RpcError> {
    match method {
        "ask.respond" => handle_ask_respond(state, params).await,
        _ => Err(RpcError::new(
            ERR_METHOD_NOT_FOUND,
            format!("method not found: {method}"),
        )),
    }
}

async fn handle_ask_respond(state: &BridgeState, params: Value) -> Result<Value, RpcError> {
    let req: AskRespondParams = serde_json::from_value(params).map_err(|err| {
        RpcError::new(
            ERR_INVALID_PARAMS,
            format!("invalid params for ask.respond: {err}"),
        )
    })?;

    let session_id = req.session_id.trim();
    let request_id = req.request_id.trim();
    let answer = req.answer.trim();

    if session_id.is_empty() || request_id.is_empty() || answer.is_empty() {
        return Err(RpcError::new(
            ERR_INVALID_PARAMS,
            "ask.respond requires non-empty session_id, request_id, and answer",
        ));
    }

    let maybe_tx = state.active_sessions.read().await.get(session_id).cloned();
    let Some(cmd_tx) = maybe_tx else {
        return Err(RpcError::new(
            ERR_INVALID_PARAMS,
            format!("session '{session_id}' has no active turn awaiting ask.respond"),
        ));
    };

    cmd_tx
        .send(SessionCommand::AskResponse {
            request_id: request_id.to_string(),
            answer: answer.to_string(),
        })
        .await
        .map_err(|_| {
            RpcError::new(
                ERR_INVALID_PARAMS,
                format!("session '{session_id}' turn ended before ask.respond arrived"),
            )
        })?;

    Ok(json!({ "ok": true }))
}
