//! Session lifecycle, turn execution, and Git workspace RPC handlers (`session.*`, `workspace.*`).
//!
//! What this file does:
//! - Handles `session.list`, `session.get`, `session.create`, `session.send`,
//!   `session.compact`, `session.cancel`, `session.rollback`, `session.fork`,
//!   `session.feedback`, `session.move`, `session.rename`, `session.pin`,
//!   `session.delete`, `workspace.branches`, `workspace.checkout`, `workspace.list_entries`,
//!   and `workspace.allow_directory`.
//! - Stores each active session's `mpsc::Sender<SessionCommand>` in `BridgeState.active_sessions`
//!   (keyed by `session_id`, zero global statics) so multiple concurrent sessions never collide.
//!
//! How it connects:
//! - Delegates all domain & storage logic to `operon_rs::session::{SessionStore, SessionRunner}`
//!   and pumps streaming `SessionEvent`s through `host::event_pump::spawn_session_event_pump`.

use operon_rs::config::schema::{HostKind, SessionMode};
use operon_rs::context::types::{MessageFeedbackValue, ReasoningEffort};
use operon_rs::events::{SessionCommand, SessionEvent};
use operon_rs::session::runner::TurnEdit;
use operon_rs::session::store::media::{delete_session_media, read_session_media};
use operon_rs::session::store::work::list_workspace_entries;
use operon_rs::session::workspace::{checkout_branch, list_branches};
use operon_rs::session::{
    CreateSessionRequest, SessionRunner, TurnAttachment, TurnRequest, fork_session,
    rollback_session, set_message_feedback,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::BridgeState;
use crate::host::event_pump::{emit_session_event, spawn_session_event_pump};
use crate::protocol::{ERR_INVALID_PARAMS, ERR_METHOD_NOT_FOUND, RpcError};

#[derive(Debug, Default, Deserialize)]
struct SessionListParams {
    #[serde(default)]
    mode: Option<SessionMode>,
    #[serde(default)]
    query: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SessionIdParams {
    session_id: String,
}

#[derive(Debug, Default, Deserialize)]
struct SessionCreateParams {
    #[serde(default)]
    mode: Option<SessionMode>,
    #[serde(default)]
    workspace_dir: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    host: Option<HostKind>,
}

#[derive(Debug, Deserialize)]
struct SessionSendParams {
    session_id: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    attachments: Vec<TurnAttachment>,
    edit: Option<TurnEdit>,
    #[serde(default)]
    provider: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    reasoning_effort: Option<ReasoningEffort>,
    #[serde(default)]
    auto_approve: Option<bool>,
    #[serde(default)]
    plan_mode: Option<bool>,
    #[serde(default)]
    grill_mode: Option<bool>,
    mcp_server_id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SessionCompactParams {
    session_id: String,
    #[serde(default)]
    instructions: Option<String>,
    #[serde(default)]
    provider: Option<String>,
    #[serde(default)]
    model: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SessionMediaParams {
    session_id: String,
    media_id: String,
}

#[derive(Debug, Deserialize)]
struct SessionRollbackParams {
    session_id: String,
    message_id: String,
    #[serde(default)]
    inclusive: bool,
}

#[derive(Debug, Deserialize)]
struct SessionForkParams {
    session_id: String,
    #[serde(default)]
    message_id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SessionFeedbackParams {
    session_id: String,
    message_id: String,
    feedback: Option<MessageFeedbackValue>,
}

#[derive(Debug, Deserialize)]
struct SessionMoveParams {
    session_id: String,
    #[serde(default)]
    workspace_dir: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SessionRenameParams {
    session_id: String,
    title: String,
}

#[derive(Debug, Deserialize)]
struct SessionPinParams {
    session_id: String,
    pinned: bool,
}

#[derive(Debug, Deserialize)]
struct WorkspaceBranchesParams {
    workspace_dir: String,
}

#[derive(Debug, Deserialize)]
struct WorkspaceCheckoutParams {
    workspace_dir: String,
    branch: String,
}

#[derive(Debug, Deserialize)]
struct WorkspaceListEntriesParams {
    #[serde(default)]
    workspace_dir: Option<String>,
    kind: String,
    #[serde(default)]
    query: Option<String>,
    #[serde(default)]
    limit: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct WorkspaceAllowDirectoryParams {
    workspace_dir: String,
}

/// Dispatches `session.*` and `workspace.*` JSON-RPC methods against `operon-rs`.
pub async fn handle(state: &BridgeState, method: &str, params: Value) -> Result<Value, RpcError> {
    match method {
        "session.list" => handle_list(state, params).await,
        "session.get" => handle_get(state, params).await,
        "session.create" => handle_create(state, params).await,
        "session.send" => handle_send(state, params).await,
        "session.compact" => handle_compact(state, params).await,
        "session.media_read" => handle_media(state, params, false).await,
        "session.media_delete" => handle_media(state, params, true).await,
        "session.cancel" => handle_cancel(state, params).await,
        "session.rollback" => handle_rollback(state, params).await,
        "session.fork" => handle_fork(state, params).await,
        "session.feedback" => handle_feedback(state, params).await,
        "session.move" => handle_move(state, params).await,
        "session.rename" => handle_rename(state, params).await,
        "session.pin" => handle_pin(state, params).await,
        "session.delete" => handle_delete(state, params).await,
        "workspace.branches" => handle_workspace_branches(state, params).await,
        "workspace.checkout" => handle_workspace_checkout(state, params).await,
        "workspace.list_entries" => handle_workspace_list_entries(state, params).await,
        "workspace.allow_directory" => handle_workspace_allow_directory(state, params).await,
        _ => Err(RpcError::new(
            ERR_METHOD_NOT_FOUND,
            format!("method not found: {method}"),
        )),
    }
}

async fn handle_list(state: &BridgeState, params: Value) -> Result<Value, RpcError> {
    let req: SessionListParams = parse_params("session.list", params)?;
    let sessions = state
        .session_store
        .list_sessions(req.mode, req.query.as_deref())
        .await
        .map_err(|e| RpcError::from_operon(&e))?;
    Ok(json!({ "sessions": sessions }))
}

async fn handle_get(state: &BridgeState, params: Value) -> Result<Value, RpcError> {
    let req: SessionIdParams = parse_params("session.get", params)?;
    let bundle = state
        .session_store
        .load_bundle(&req.session_id)
        .await
        .map_err(|e| RpcError::from_operon(&e))?;
    Ok(json!({ "session": bundle }))
}

async fn handle_create(state: &BridgeState, params: Value) -> Result<Value, RpcError> {
    let req: SessionCreateParams = parse_params("session.create", params)?;
    let mode = req.mode.unwrap_or(SessionMode::Work);
    let default_host = if cfg!(any(target_os = "android", target_os = "ios")) {
        HostKind::Mobile
    } else {
        HostKind::Desktop
    };
    let summary = state
        .session_store
        .create_session(CreateSessionRequest {
            mode,
            host: Some(req.host.unwrap_or(default_host)),
            workspace_dir: req.workspace_dir,
            title: req.title,
            connector_id: None,
        })
        .await
        .map_err(|e| RpcError::from_operon(&e))?;
    Ok(json!({ "session": summary }))
}

async fn handle_send(state: &BridgeState, params: Value) -> Result<Value, RpcError> {
    let req: SessionSendParams = parse_params("session.send", params)?;
    let session_id = req.session_id.trim().to_string();
    if session_id.is_empty() {
        return Err(RpcError::new(
            ERR_INVALID_PARAMS,
            "session.send requires a non-empty session_id",
        ));
    }
    if req.text.trim().is_empty()
        && req.attachments.is_empty()
        && req
            .edit
            .as_ref()
            .is_none_or(|edit| edit.retained_media_ids.is_empty())
    {
        return Err(RpcError::new(
            ERR_INVALID_PARAMS,
            "session.send requires non-empty text or attachments",
        ));
    }

    // Load the selected server before acknowledging the send. Network I/O stays
    // outside the active-session lock, and failures leave the draft unpersisted.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let mut mcp = operon_rs::tools::session_tools::mcp::TurnMcp::default();
    if let Some(server_id) = req.mcp_server_id.as_deref() {
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        {
            let bundle = state
                .session_store
                .load_bundle(&session_id)
                .await
                .map_err(|e| RpcError::from_operon(&e))?;
            if bundle.mode != operon_rs::config::schema::SessionMode::Work {
                return Err(RpcError::new(
                    ERR_INVALID_PARAMS,
                    "MCP slash commands require Work mode.",
                ));
            }
            if let Ok(cached) = state.session_store.session_mcp(&session_id).try_lock() {
                mcp = cached.selected(server_id);
            }
            mcp.load(state.session_store.config(), server_id)
                .await
                .map_err(|message| RpcError::new(ERR_INVALID_PARAMS, message))?;
        }
        #[cfg(any(target_os = "android", target_os = "ios"))]
        return Err(RpcError::new(
            ERR_INVALID_PARAMS,
            format!("MCP server '{server_id}' requires a Work host."),
        ));
    }

    // Serialize turn registration with media deletion. Editing an active turn
    // would let its runner save over the replacement, so wait for it to finish.
    let mut active = state.active_sessions.write().await;
    if req.edit.is_some() && active.contains_key(&session_id) {
        return Err(RpcError::new(
            ERR_INVALID_PARAMS,
            "Finish the active turn before editing",
        ));
    }
    let _bundle = state
        .session_store
        .load_bundle(&session_id)
        .await
        .map_err(|e| RpcError::from_operon(&e))?;
    if _bundle.connector_id.is_some() {
        return Err(RpcError::new(
            ERR_INVALID_PARAMS,
            "Connector sessions receive prompts from their inbound connector",
        ));
    }
    if let Some(prev_tx) = active.remove(&session_id) {
        let _ = prev_tx.send(SessionCommand::Cancel).await;
    }

    let runner = SessionRunner::new(state.session_store.clone(), state.provider_http.clone());
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let browser_cfg = state
        .config
        .load_app()
        .await
        .map(|app| app.browser)
        .unwrap_or_default();
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    state.desktop_cdp.set_headless(browser_cfg.headless_browser);
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let runner = runner.with_browser_host(
        state.browser_host_for_session_with_target(_bundle.host, browser_cfg.agent_browser_target),
    );
    let turn = TurnRequest {
        session_id: session_id.clone(),
        text: req.text,
        attachments: req.attachments,
        edit: req.edit,
        provider: req.provider,
        model: req.model,
        reasoning_effort: req.reasoning_effort,
        auto_approve: req.auto_approve,
        plan_mode: req.plan_mode,
        grill_mode: req.grill_mode,
    };
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let (mut ev_rx, cmd_tx, runner_handle) = runner.spawn_turn_with_mcp(turn, mcp);
    #[cfg(any(target_os = "android", target_os = "ios"))]
    let (mut ev_rx, cmd_tx, runner_handle) = runner.spawn_turn(turn);

    active.insert(session_id.clone(), cmd_tx.clone());
    drop(active);

    let sink_opt = state.sink();
    let pump_handle = if let Some(sink) = sink_opt {
        Some(spawn_session_event_pump(session_id.clone(), ev_rx, sink))
    } else {
        // Drain events cleanly when invoked from sink-less unit tests.
        Some(tokio::spawn(async move {
            while ev_rx.recv().await.is_some() {}
        }))
    };

    let active_map = state.active_sessions.clone();
    let drive_sync = state.drive_sync.clone();
    tokio::spawn(async move {
        let _ = runner_handle.await;
        if let Some(pump) = pump_handle {
            let _ = pump.await;
        }
        let mut guard = active_map.write().await;
        if let Some(current) = guard.get(&session_id)
            && current.same_channel(&cmd_tx)
        {
            guard.remove(&session_id);
        }
        drop(guard);
        let _ = drive_sync.sync_if_enabled().await;
    });

    Ok(json!({ "accepted": true }))
}

async fn handle_media(state: &BridgeState, params: Value, delete: bool) -> Result<Value, RpcError> {
    let req: SessionMediaParams = parse_params("session media", params)?;
    // Keep sends and deletes mutually exclusive until the modified history is saved.
    let active = if delete {
        Some(state.active_sessions.write().await)
    } else {
        None
    };
    if active
        .as_ref()
        .is_some_and(|sessions| sessions.contains_key(&req.session_id))
    {
        return Err(RpcError::new(
            ERR_INVALID_PARAMS,
            "Finish the active turn before removing media",
        ));
    }
    let bundle = state
        .session_store
        .load_bundle(&req.session_id)
        .await
        .map_err(|error| RpcError::from_operon(&error))?;
    if bundle.id != req.session_id
        || bundle.connector_id.is_some()
        || !(bundle.id.starts_with("wrk_") || bundle.id.starts_with("res_"))
    {
        return Err(RpcError::new(
            ERR_INVALID_PARAMS,
            "Expected a Work or Research session",
        ));
    }
    if delete {
        delete_session_media(&state.session_store, bundle, &req.media_id)
            .await
            .map_err(|error| RpcError::from_operon(&error))?;
        drop(active);
        Ok(json!({"ok":true}))
    } else {
        let (mime_type, data_base64) =
            read_session_media(&state.session_store, &bundle, &req.media_id)
                .await
                .map_err(|error| RpcError::from_operon(&error))?;
        Ok(json!({"mime_type":mime_type,"data_base64":data_base64}))
    }
}

async fn handle_compact(state: &BridgeState, params: Value) -> Result<Value, RpcError> {
    let req: SessionCompactParams = parse_params("session.compact", params)?;
    let session_id = req.session_id.trim().to_string();
    if session_id.is_empty() {
        return Err(RpcError::new(
            ERR_INVALID_PARAMS,
            "session.compact requires a non-empty session_id",
        ));
    }

    let mut active = state.active_sessions.write().await;
    if active.contains_key(&session_id) {
        return Err(RpcError::new(
            ERR_INVALID_PARAMS,
            "Finish the active turn before compacting",
        ));
    }

    let bundle = state
        .session_store
        .load_bundle(&session_id)
        .await
        .map_err(|e| RpcError::from_operon(&e))?;
    if bundle.connector_id.is_some() {
        return Err(RpcError::new(
            ERR_INVALID_PARAMS,
            "Connector sessions do not support manual compaction",
        ));
    }
    if operon_rs::context::compaction::prepare_manual_compaction(
        &bundle.messages,
        bundle.context.active_from_message_index,
        req.instructions.as_deref(),
    )
    .is_none()
    {
        return Err(RpcError::new(
            ERR_INVALID_PARAMS,
            "Nothing to compact in this conversation yet",
        ));
    }

    let runner = SessionRunner::new(state.session_store.clone(), state.provider_http.clone());
    let (mut ev_rx, cmd_tx, compact_handle) =
        runner.spawn_compact(operon_rs::session::runner::compaction::CompactRequest {
            session_id: session_id.clone(),
            instructions: req.instructions,
            provider: req.provider,
            model: req.model,
        });

    active.insert(session_id.clone(), cmd_tx.clone());
    drop(active);

    let sink_opt = state.sink();
    let pump_handle = if let Some(sink) = sink_opt {
        Some(spawn_session_event_pump(session_id.clone(), ev_rx, sink))
    } else {
        Some(tokio::spawn(async move {
            while ev_rx.recv().await.is_some() {}
        }))
    };

    let active_map = state.active_sessions.clone();
    let drive_sync = state.drive_sync.clone();
    tokio::spawn(async move {
        let _ = compact_handle.await;
        if let Some(pump) = pump_handle {
            let _ = pump.await;
        }
        let mut guard = active_map.write().await;
        if let Some(current) = guard.get(&session_id)
            && current.same_channel(&cmd_tx)
        {
            guard.remove(&session_id);
        }
        drop(guard);
        let _ = drive_sync.sync_if_enabled().await;
    });

    Ok(json!({ "accepted": true }))
}

async fn handle_cancel(state: &BridgeState, params: Value) -> Result<Value, RpcError> {
    let req: SessionIdParams = parse_params("session.cancel", params)?;
    let session_id = req.session_id.trim();
    if session_id.is_empty() {
        return Err(RpcError::new(
            ERR_INVALID_PARAMS,
            "session.cancel requires a non-empty session_id",
        ));
    }

    let maybe_tx = state.active_sessions.read().await.get(session_id).cloned();
    if let Some(tx) = maybe_tx {
        let _ = tx.send(SessionCommand::Cancel).await;
    } else if let Some(sink) = state.sink() {
        // Ensure UI state transitions cleanly if the turn already wound down.
        let _ = emit_session_event(sink.as_ref(), session_id, &SessionEvent::Cancelled).await;
        let _ = emit_session_event(sink.as_ref(), session_id, &SessionEvent::Done).await;
    }

    Ok(json!({ "ok": true }))
}

async fn handle_rollback(state: &BridgeState, params: Value) -> Result<Value, RpcError> {
    let req: SessionRollbackParams = parse_params("session.rollback", params)?;
    let mut active = state.active_sessions.write().await;
    if let Some(tx) = active.remove(req.session_id.trim()) {
        let _ = tx.send(SessionCommand::Cancel).await;
    }
    let bundle = rollback_session(
        &state.session_store,
        &req.session_id,
        &req.message_id,
        req.inclusive,
    )
    .await
    .map_err(|e| RpcError::from_operon(&e))?;
    Ok(json!({ "session": bundle }))
}

async fn handle_fork(state: &BridgeState, params: Value) -> Result<Value, RpcError> {
    let req: SessionForkParams = parse_params("session.fork", params)?;
    let _session_guard = state.active_sessions.write().await;
    let summary = fork_session(
        &state.session_store,
        &req.session_id,
        req.message_id.as_deref(),
    )
    .await
    .map_err(|e| RpcError::from_operon(&e))?;
    Ok(json!({ "session": summary }))
}

async fn handle_feedback(state: &BridgeState, params: Value) -> Result<Value, RpcError> {
    let req: SessionFeedbackParams = parse_params("session.feedback", params)?;
    let _session_guard = state.active_sessions.write().await;
    let res = set_message_feedback(
        &state.session_store,
        &req.session_id,
        &req.message_id,
        req.feedback,
    )
    .await
    .map_err(|e| RpcError::from_operon(&e))?;
    serde_json::to_value(res)
        .map_err(|e| RpcError::new(-32603, format!("failed to serialize feedback result: {e}")))
}

async fn handle_move(state: &BridgeState, params: Value) -> Result<Value, RpcError> {
    let req: SessionMoveParams = parse_params("session.move", params)?;
    let _session_guard = state.active_sessions.write().await;
    let summary = state
        .session_store
        .move_session(&req.session_id, req.workspace_dir)
        .await
        .map_err(|e| RpcError::from_operon(&e))?;
    Ok(json!({ "session": summary }))
}

async fn handle_rename(state: &BridgeState, params: Value) -> Result<Value, RpcError> {
    let req: SessionRenameParams = parse_params("session.rename", params)?;
    let _session_guard = state.active_sessions.write().await;
    let summary = state
        .session_store
        .rename_session(&req.session_id, &req.title)
        .await
        .map_err(|e| RpcError::from_operon(&e))?;
    Ok(json!({ "session": summary }))
}

async fn handle_pin(state: &BridgeState, params: Value) -> Result<Value, RpcError> {
    let req: SessionPinParams = parse_params("session.pin", params)?;
    let _session_guard = state.active_sessions.write().await;
    let summary = state
        .session_store
        .pin_session(&req.session_id, req.pinned)
        .await
        .map_err(|e| RpcError::from_operon(&e))?;
    Ok(json!({ "session": summary }))
}

async fn handle_delete(state: &BridgeState, params: Value) -> Result<Value, RpcError> {
    let req: SessionIdParams = parse_params("session.delete", params)?;
    let mut active = state.active_sessions.write().await;
    if let Some(tx) = active.remove(req.session_id.trim()) {
        let _ = tx.send(SessionCommand::Cancel).await;
    }
    state
        .session_store
        .delete_session(&req.session_id)
        .await
        .map_err(|e| RpcError::from_operon(&e))?;
    Ok(json!({ "ok": true }))
}

async fn handle_workspace_branches(state: &BridgeState, params: Value) -> Result<Value, RpcError> {
    let req: WorkspaceBranchesParams = parse_params("workspace.branches", params)?;
    let res = list_branches(state.config.paths(), &req.workspace_dir)
        .await
        .map_err(|e| RpcError::from_operon(&e))?;
    serde_json::to_value(res)
        .map_err(|e| RpcError::new(-32603, format!("failed to serialize branches result: {e}")))
}

async fn handle_workspace_checkout(state: &BridgeState, params: Value) -> Result<Value, RpcError> {
    let req: WorkspaceCheckoutParams = parse_params("workspace.checkout", params)?;
    let res = checkout_branch(state.config.paths(), &req.workspace_dir, &req.branch)
        .await
        .map_err(|e| RpcError::from_operon(&e))?;
    serde_json::to_value(res)
        .map_err(|e| RpcError::new(-32603, format!("failed to serialize checkout result: {e}")))
}

async fn handle_workspace_list_entries(
    state: &BridgeState,
    params: Value,
) -> Result<Value, RpcError> {
    let req: WorkspaceListEntriesParams = parse_params("workspace.list_entries", params)?;
    let paths = state.config.paths().clone();
    let entries = tokio::task::spawn_blocking(move || {
        list_workspace_entries(
            &paths,
            req.workspace_dir.as_deref(),
            &req.kind,
            req.query.as_deref().unwrap_or(""),
            req.limit.unwrap_or(100),
        )
    })
    .await
    .map_err(|e| RpcError::new(-32603, format!("workspace list task failed: {e}")))?
    .map_err(|e| RpcError::from_operon(&e))?;
    Ok(json!({ "entries": entries }))
}

/// Ensures an IDE-opened project folder is persisted in `permissions.json -> allowed_directories`.
async fn handle_workspace_allow_directory(
    state: &BridgeState,
    params: Value,
) -> Result<Value, RpcError> {
    let req: WorkspaceAllowDirectoryParams = parse_params("workspace.allow_directory", params)?;
    let trimmed = req.workspace_dir.trim();
    if trimmed.is_empty() {
        return Err(RpcError::new(
            ERR_INVALID_PARAMS,
            "workspace.allow_directory requires a non-empty workspace_dir",
        ));
    }

    let perms = state
        .session_store
        .config()
        .add_allowed_directory(trimmed)
        .await
        .map_err(|e| RpcError::from_operon(&e))?;

    Ok(json!({
        "ok": true,
        "allowed_directories": perms.allowed_directories,
    }))
}

fn parse_params<T: for<'de> Deserialize<'de>>(method: &str, params: Value) -> Result<T, RpcError> {
    serde_json::from_value(params).map_err(|err| {
        RpcError::new(
            ERR_INVALID_PARAMS,
            format!("invalid params for {method}: {err}"),
        )
    })
}
