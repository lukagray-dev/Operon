//! Interactive permission & clarification response handlers (`approval.respond`, `ask.respond`).
//!
//! What this file does:
//! - Handles `ask.respond` (selected option or free-text `"Other"` answer).
//! - Handles `approval.respond` (`allow`, `deny`, `allow_once`, `allow_and_add`).
//! - Looks up the active session's `cmd_tx` in `BridgeState.active_sessions` and delivers
//!   the matching `SessionCommand` to resume the suspended `operon-rs` turn.

use operon_rs::events::SessionCommand;
use operon_rs::policy::ApprovalDecision;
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

#[derive(Debug, Deserialize)]
struct ApprovalRespondParams {
    session_id: String,
    request_id: String,
    decision: ApprovalDecision,
}

/// Dispatches `ask.respond` and `approval.respond` against `BridgeState.active_sessions`.
pub async fn handle(
    state: &BridgeState,
    method: &str,
    params: Value,
) -> Result<Value, RpcError> {
    match method {
        "ask.respond" => handle_ask_respond(state, params).await,
        "approval.respond" => handle_approval_respond(state, params).await,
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

async fn handle_approval_respond(state: &BridgeState, params: Value) -> Result<Value, RpcError> {
    let req: ApprovalRespondParams = serde_json::from_value(params).map_err(|err| {
        RpcError::new(
            ERR_INVALID_PARAMS,
            format!("invalid params for approval.respond: {err}"),
        )
    })?;

    let session_id = req.session_id.trim();
    let request_id = req.request_id.trim();
    if session_id.is_empty() || request_id.is_empty() {
        return Err(RpcError::new(
            ERR_INVALID_PARAMS,
            "approval.respond requires non-empty session_id and request_id",
        ));
    }

    let maybe_tx = state.active_sessions.read().await.get(session_id).cloned();
    let Some(cmd_tx) = maybe_tx else {
        return Err(RpcError::new(
            ERR_INVALID_PARAMS,
            format!("session '{session_id}' has no active turn awaiting approval.respond"),
        ));
    };

    let cmd = match req.decision {
        ApprovalDecision::Allow => SessionCommand::Approve {
            request_id: request_id.to_string(),
        },
        ApprovalDecision::Deny => SessionCommand::Deny {
            request_id: request_id.to_string(),
        },
        ApprovalDecision::AllowOnce => SessionCommand::AllowDirectoryOnce {
            request_id: request_id.to_string(),
        },
        ApprovalDecision::AllowAndAdd => SessionCommand::AllowAndAddDirectory {
            request_id: request_id.to_string(),
        },
    };

    cmd_tx.send(cmd).await.map_err(|_| {
        RpcError::new(
            ERR_INVALID_PARAMS,
            format!("session '{session_id}' turn ended before approval.respond arrived"),
        )
    })?;

    Ok(json!({ "ok": true, "decision": req.decision }))
}
