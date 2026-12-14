//! Streaming `SessionEvent` and `storage.changed` notification pump.
//!
//! What this file does:
//! - Subscribes to `mpsc::Receiver<StorageChangedEvent>` from `operon_rs::config::watcher`
//!   and `mpsc::Receiver<SessionEvent>` from `session::runner`.
//! - Serializes each event into a JSON-RPC 2.0 notification (`storage.changed`,
//!   `session.event`) and dispatches it through `transport::RpcSink`.
//!
//! How it connects:
//! - Consumes `operon_rs::events::{SessionEvent, StorageChangedEvent}`.
//! - Pushes frames to stdio, Chrome Native Messaging, Tauri Mobile events, or `remote::host`.

use std::sync::Arc;
use std::time::Duration;

use operon_rs::events::{SessionEvent, StorageChangedEvent, StorageScope};
use serde_json::json;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::BridgeState;
use crate::protocol::RpcNotification;
use crate::transport::{RpcSink, send_json};

const REMOTE_DOWNLOAD_WATCHER_COOLDOWN: Duration = Duration::from_secs(2);

/// Serializes and emits a single `storage.changed` JSON-RPC notification over `sink`.
pub async fn emit_storage_changed(
    sink: &dyn RpcSink,
    event: &StorageChangedEvent,
) -> Result<(), String> {
    let params = serde_json::to_value(event)
        .map_err(|err| format!("failed to serialize StorageChangedEvent: {err}"))?;
    let notif = RpcNotification::new("storage.changed", params);
    send_json(sink, &notif).await
}

/// Serializes and emits a single `session.event` JSON-RPC notification over `sink`.
pub async fn emit_session_event(
    sink: &dyn RpcSink,
    session_id: &str,
    event: &SessionEvent,
) -> Result<(), String> {
    let notif = RpcNotification::new(
        "session.event",
        json!({
            "session_id": session_id,
            "event": event,
        }),
    );
    send_json(sink, &notif).await
}

/// Emits a broad `storage.changed` notification after Drive sync pulls remote updates/deletions.
pub async fn emit_drive_sync_storage_changed(sink: &dyn RpcSink) -> Result<(), String> {
    emit_storage_changed(
        sink,
        &StorageChangedEvent {
            paths: vec!["~/.operon/index.json".to_string()],
            scopes: vec![
                StorageScope::Index,
                StorageScope::Config,
                StorageScope::Memory,
                StorageScope::Session,
            ],
        },
    )
    .await
}

/// Spawns a background task forwarding debounced `StorageChangedEvent`s from
/// `operon_rs::config::OperonWatcher` to `sink`.
#[must_use]
pub fn spawn_storage_event_pump(
    mut rx: mpsc::Receiver<StorageChangedEvent>,
    sink: Arc<dyn RpcSink>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        while let Some(ev) = rx.recv().await {
            if let Err(err) = emit_storage_changed(sink.as_ref(), &ev).await {
                tracing::debug!("storage event pump stopping on sink error: {err}");
                break;
            }
        }
    })
}

/// Spawns the `OperonWatcher` (`notify`) pump forwarding `storage.changed` to the UI
/// AND triggering debounced real-time Google Drive sync when local files change.
#[must_use]
pub fn spawn_storage_event_pump_with_sync(
    mut rx: mpsc::Receiver<StorageChangedEvent>,
    sink: Arc<dyn RpcSink>,
    state: Arc<BridgeState>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        while let Some(ev) = rx.recv().await {
            if !state
                .drive_sync
                .is_within_remote_apply_cooldown(REMOTE_DOWNLOAD_WATCHER_COOLDOWN)
            {
                state.request_drive_sync();
            }
            if let Err(err) = emit_storage_changed(sink.as_ref(), &ev).await {
                tracing::debug!("storage event pump stopping on sink error: {err}");
                break;
            }
        }
    })
}

/// Spawns a background task forwarding streaming `SessionEvent`s for `session_id` to `sink`.
#[must_use]
pub fn spawn_session_event_pump(
    session_id: String,
    mut rx: mpsc::Receiver<SessionEvent>,
    sink: Arc<dyn RpcSink>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        while let Some(ev) = rx.recv().await {
            if let Err(err) = emit_session_event(sink.as_ref(), &session_id, &ev).await {
                tracing::debug!("session event pump stopping on sink error: {err}");
                break;
            }
        }
    })
}
