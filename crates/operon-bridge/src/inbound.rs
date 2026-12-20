//! Desktop-owned connector listeners and their integration with Work turn events.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use operon_rs::config::schema::McpServerConfig;
use operon_rs::context::types::{ContentBlock, MessageKind, MessageRole};
use operon_rs::events::{SessionCommand, SessionEvent};
use operon_rs::mcp::inbound::{
    InboundConnection, InboundMessage, claim_message, valid_connector_id,
};
use operon_rs::session::{SessionRunner, TurnRequest};
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::{BridgeState, host::event_pump::emit_session_event};

struct Worker {
    config: McpServerConfig,
    stop: watch::Sender<bool>,
    task: JoinHandle<()>,
}

/// Start listeners only on the Desktop daemon. The OS lock protects one
/// Operon home from duplicate listeners in simultaneously running instances.
pub async fn run(state: Arc<BridgeState>) {
    let path = state.config.paths().root().join(".mcp-inbound.lock");
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path);
    let Ok(lock) = lock else {
        tracing::warn!("Could not open the inbound MCP listener lock");
        return;
    };
    if lock.try_lock().is_err() {
        tracing::info!("Inbound MCP listeners already have a host for this Operon home");
        return;
    }

    let mut workers: BTreeMap<String, Worker> = BTreeMap::new();
    let mut interval = tokio::time::interval(Duration::from_secs(3));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        interval.tick().await;
        // A failed config read is fail-closed. The next tick can recover after a save.
        let servers = state
            .config
            .load_mcp()
            .await
            .map(|cfg| cfg.servers)
            .unwrap_or_default();
        let enabled = servers
            .into_iter()
            .filter(|(id, config)| {
                valid_connector_id(id)
                    && config.enabled
                    && config.inbound.as_ref().is_some_and(|inbound| {
                        inbound.enabled && inbound.allowlist.iter().any(|id| !id.trim().is_empty())
                    })
            })
            .collect::<BTreeMap<_, _>>();
        workers.retain(|id, worker| {
            if worker.task.is_finished() {
                return false;
            }
            if enabled.get(id) != Some(&worker.config) {
                // Keep the old worker in the map until its turn has stopped,
                // so a replacement never overlaps the old connection.
                let _ = worker.stop.send(true);
            }
            true
        });
        for (id, config) in enabled {
            workers.entry(id.clone()).or_insert_with(|| {
                let (stop, cancelled) = watch::channel(false);
                let task = tokio::spawn(listen(state.clone(), id, config.clone(), cancelled));
                Worker { config, stop, task }
            });
        }
    }
}

async fn listen(
    state: Arc<BridgeState>,
    id: String,
    config: McpServerConfig,
    mut cancelled: watch::Receiver<bool>,
) {
    let mut connection = tokio::select! {
        _ = cancelled.changed() => return,
        connection = InboundConnection::connect(&state.config, &id, &config) => match connection {
            Ok(connection) => connection,
            Err(error) => {
                tracing::warn!(connector = %id, %error, "Inbound MCP connection failed");
                return;
            }
        },
    };
    loop {
        let message = tokio::select! {
            _ = cancelled.changed() => return,
            message = connection.recv() => match message {
                Some(message) => message,
                None => return,
            },
        };
        if !current_policy(&state, &id, &config, &message).await {
            continue;
        }
        match run_turn(&state, &id, &config, &message, &mut cancelled).await {
            Ok(Some(text)) if current_policy(&state, &id, &config, &message).await => {
                tokio::select! {
                    _ = cancelled.changed() => return,
                    result = connection.reply(&message, text) => if let Err(error) = result {
                        tracing::warn!(connector = %id, %error, "Inbound MCP reply failed");
                    },
                }
            }
            Ok(_) => {}
            Err(error) => tracing::warn!(connector = %id, %error, "Inbound MCP turn failed"),
        }
        if *cancelled.borrow() {
            return;
        }
    }
}

async fn current_policy(
    state: &BridgeState,
    id: &str,
    original: &McpServerConfig,
    message: &InboundMessage,
) -> bool {
    state.config.load_mcp().await.is_ok_and(|cfg| {
        cfg.servers
            .get(id)
            .is_some_and(|config| config == original && message.allowed(config))
    })
}

async fn run_turn(
    state: &BridgeState,
    id: &str,
    config: &McpServerConfig,
    message: &InboundMessage,
    cancelled: &mut watch::Receiver<bool>,
) -> operon_rs::error::Result<Option<String>> {
    let mut active = state.active_sessions.write().await;
    if *cancelled.borrow() || !current_policy(state, id, config, message).await {
        return Ok(None);
    }
    let Some(session_id) = claim_message(&state.session_store, id, config, message).await? else {
        return Ok(None);
    };
    let runner = SessionRunner::new(state.session_store.clone(), state.provider_http.clone());
    let (mut events, commands, handle) = runner.spawn_turn(TurnRequest {
        session_id: session_id.clone(),
        text: message.text.clone(),
        attachments: Vec::new(),
        edit: None,
        provider: None,
        model: None,
        reasoning_effort: None,
        auto_approve: Some(false),
        plan_mode: None,
        grill_mode: None,
    });
    active.insert(session_id.clone(), commands.clone());
    drop(active);

    let mut complete = false;
    let mut stop_requested = false;
    loop {
        tokio::select! {
            _ = cancelled.changed(), if !stop_requested => {
                stop_requested = true;
                let _ = commands.try_send(SessionCommand::Cancel);
            }
            event = events.recv() => {
                let Some(event) = event else { break };
                complete |= matches!(event, SessionEvent::TurnComplete);
                if let Some(sink) = state.sink() {
                    let _ = tokio::time::timeout(
                        Duration::from_secs(2), emit_session_event(sink.as_ref(), &session_id, &event)
                    ).await;
                }
                match event {
                    SessionEvent::Done => break,
                    SessionEvent::Cancelled | SessionEvent::Error { .. } => {
                        complete = false;
                        break;
                    }
                    _ => {}
                }
            }
        }
    }
    let finished = handle.await.is_ok();
    let mut active = state.active_sessions.write().await;
    let still_active = active
        .get(&session_id)
        .is_some_and(|tx| tx.same_channel(&commands));
    if still_active {
        active.remove(&session_id);
    }
    if !still_active || !complete || stop_requested || !finished {
        return Ok(None);
    }
    drop(active);

    // Done is emitted after the final transcript is persisted. Read only its
    // final assistant text, not thought deltas or text from earlier tool rounds.
    let bundle = state.session_store.load_bundle(&session_id).await?;
    Ok(bundle
        .messages
        .last()
        .filter(|message| {
            message.role == MessageRole::Assistant && message.kind == MessageKind::Message
        })
        .map(|message| {
            message
                .content
                .iter()
                .filter_map(|block| match block {
                    ContentBlock::Text { text } => Some(text.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\n")
        })
        .filter(|text| !text.trim().is_empty()))
}
