//! Core agent turn loop: persist user turn -> compaction check -> sanitize -> normalize ->
//! stream SSE -> assemble work_spans & usage -> persist assistant reply.
//!
//! What this file does:
//! - Orchestrates a complete streaming `SessionRunner` turn across all 13 UI providers.
//! - Handles `.media` attachment saving/loading, per-turn `turn_timestamp` injection,
//!   deterministic auto-titling, `95%` sliding compaction, `WorkSpanTick`/`WorkSpanClosed`
//!   timing, cooperative `SessionCommand::Cancel`, and authoritative provider usage
//!   with `bpe-openai` fallback.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use chrono::{Local, Utc};
use tokio::sync::{mpsc, oneshot};
use ulid::Ulid;

use crate::config::schema::SessionMode;
use crate::context::normalize::{ChatRequestParams, StreamAssembler, build_chat_request};
use crate::context::sanitizer::sanitize_for_provider;
use crate::context::sanitizer::timestamp::build_turn_timestamp_message;
use crate::context::token_tracker::resolve_turn_usage_with_fallback;
use crate::context::types::{
    ContentBlock, MessageKind, MessageRole, ReasoningEffort, SessionBundle, SessionMessage,
};
use crate::error::{OperonError, Result};
use crate::events::{SessionCommand, SessionEvent};
use crate::providers::{ApiCredentials, ModelConfig, Provider, ProviderHttpClient};
use crate::session::lifecycle::LifecycleState;
use crate::session::store::SessionStore;
use crate::session::store::media::{load_media_base64_map, save_media_attachment};

use super::commands::poll_cancelled;
use super::compaction::{CompactionRunContext, maybe_compact_before_turn};
use super::http::{StreamOutcome, stream_chat_request};
use super::work_spans::WorkSpanTracker;
use super::{TurnAttachment, TurnRequest};

/// Executes a single user prompt turn end-to-end, emitting streaming [`SessionEvent`]s
/// onto `event_tx` and guaranteeing a terminal `Done`, `Cancelled`, or `Error` event.
pub async fn execute_turn(
    store: &SessionStore,
    http: &ProviderHttpClient,
    req: TurnRequest,
    event_tx: mpsc::Sender<SessionEvent>,
    mut cmd_rx: mpsc::Receiver<SessionCommand>,
) {
    if let Err(err) = execute_turn_inner(store, http, req, &event_tx, &mut cmd_rx).await {
        let _ = event_tx
            .send(SessionEvent::Error {
                message: err.to_string(),
            })
            .await;
    }
}

async fn execute_turn_inner(
    store: &SessionStore,
    http: &ProviderHttpClient,
    req: TurnRequest,
    event_tx: &mpsc::Sender<SessionEvent>,
    cmd_rx: &mut mpsc::Receiver<SessionCommand>,
) -> Result<()> {
    let mut lifecycle = LifecycleState::Idle;
    lifecycle.transition_to(LifecycleState::Running);

    let trimmed_text = req.text.trim().to_string();
    if trimmed_text.is_empty() && req.attachments.is_empty() {
        return Err(OperonError::Validation(
            "session.send requires non-empty text or attachments".to_string(),
        ));
    }

    let mut bundle = store.load_bundle(&req.session_id).await?;
    let (provider, model_id, creds, model_cfg) =
        resolve_turn_model(store, http, &bundle, req.provider.as_deref(), req.model.as_deref()).await?;

    // Save any uploaded base64 attachments into `<session-dir>/med_<ULID>.media`.
    let session_dir = store.session_dir_for_bundle(&bundle);
    let mut user_blocks: Vec<ContentBlock> = Vec::new();
    if !trimmed_text.is_empty() {
        user_blocks.push(ContentBlock::Text {
            text: trimmed_text.clone(),
        });
    }
    for att in &req.attachments {
        if let Some(media_block) = persist_turn_attachment(store, &session_dir, att).await? {
            user_blocks.push(media_block);
        }
    }

    // Auto-title on the first user turn when still using the default placeholder title.
    if SessionStore::count_visible_messages(&bundle.messages) == 0
        && (bundle.title == "New Conversation" || bundle.title == "New Research")
        && !trimmed_text.is_empty()
    {
        bundle.title = auto_title_from_prompt(&trimmed_text);
    }

    let now_local = Local::now();
    let ts_msg = build_turn_timestamp_message(now_local);
    let user_msg = SessionMessage {
        id: format!("msg_{}", Ulid::new()),
        role: MessageRole::User,
        kind: MessageKind::Message,
        timestamp: Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        provider: None,
        model: None,
        feedback: None,
        feedback_updated_at: None,
        usage: None,
        work_spans: None,
        cited_source_indices: None,
        compaction: None,
        content: user_blocks,
    };

    bundle.provider = Some(provider.id().to_string());
    bundle.model = Some(model_id.clone());
    bundle.context.context_window_limit = model_cfg.context_window;
    bundle.updated_at = user_msg.timestamp.clone();
    bundle.messages.push(ts_msg);
    bundle.messages.push(user_msg);
    store.save_bundle_and_sync_index(&bundle).await?;

    if poll_cancelled(cmd_rx) {
        lifecycle.transition_to(LifecycleState::Failed);
        emit_cancelled(event_tx).await;
        return Ok(());
    }

    // Load referenced `.media` payloads into base64 for multimodal wire adapters.
    let active_start = bundle
        .context
        .active_from_message_index
        .min(bundle.messages.len());
    let media_base64 = load_media_base64_map(&session_dir, &bundle.messages[active_start..]).await?;

    // Check `95%` context window limit and run sliding-bookmark compaction if triggered.
    let compaction_ctx = CompactionRunContext {
        store,
        http,
        creds: &creds,
        model: &model_cfg,
        media_base64: &media_base64,
        event_tx,
    };
    if maybe_compact_before_turn(&compaction_ctx, &mut bundle, cmd_rx).await? {
        lifecycle.transition_to(LifecycleState::Failed);
        emit_cancelled(event_tx).await;
        return Ok(());
    }

    // Sanitize active window `[active_from_message_index..]` and normalize for the active provider.
    let active_start = bundle
        .context
        .active_from_message_index
        .min(bundle.messages.len());
    let sanitized = sanitize_for_provider(&bundle.messages[active_start..], provider);
    let system_prompt = bundle
        .initial_snapshot
        .as_ref()
        .map(|s| s.system_prompt.as_str())
        .unwrap_or("");
    let loaded_tools = bundle
        .initial_snapshot
        .as_ref()
        .map(|s| s.loaded_tools.as_slice())
        .unwrap_or(&[]);

    let chat_req = build_chat_request(&ChatRequestParams {
        creds: &creds,
        model: &model_cfg,
        system_prompt,
        tools: loaded_tools,
        messages: &sanitized,
        media_base64: &media_base64,
        reasoning_effort: req.reasoning_effort.unwrap_or(ReasoningEffort::Medium),
    })?;

    // Open initial `WorkSpan` pill (`Working... 1s`) + 1s background ticker.
    let tracker = Arc::new(Mutex::new(WorkSpanTracker::new()));
    let span_id = tracker.lock().expect("tracker lock").ensure_open();
    let _ = event_tx
        .send(SessionEvent::WorkSpanTick {
            span_id: span_id.clone(),
            duration_ms: 0,
        })
        .await;

    let (stop_tick_tx, mut stop_tick_rx) = oneshot::channel::<()>();
    let stop_tick_cell = Arc::new(Mutex::new(Some(stop_tick_tx)));
    let ticker_tx = event_tx.clone();
    let ticker_span_id = span_id;
    let ticker_handle = tokio::spawn(async move {
        let start = Instant::now();
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(1));
        interval.tick().await;
        loop {
            tokio::select! {
                _ = &mut stop_tick_rx => break,
                _ = interval.tick() => {
                    if ticker_tx.send(SessionEvent::WorkSpanTick {
                        span_id: ticker_span_id.clone(),
                        duration_ms: start.elapsed().as_millis() as u64,
                    }).await.is_err() {
                        break;
                    }
                }
            }
        }
    });

    let mut assembler = StreamAssembler::new();
    let stream_res = stream_chat_request(
        http.client(),
        provider,
        &chat_req,
        cmd_rx,
        |delta| {
            let events = assembler.push_delta(delta);
            for ev in events {
                if matches!(ev, SessionEvent::TextDelta { .. }) {
                    // Stop the live ticker and close the active WorkSpan right as visible text begins.
                    if let Some(tx) = stop_tick_cell.lock().expect("stop cell").take() {
                        let _ = tx.send(());
                    }
                    if let Some(closed_ev) = tracker
                        .lock()
                        .expect("tracker lock")
                        .close_if_open(assembler.before_content_index())
                    {
                        let _ = event_tx.try_send(closed_ev);
                    }
                }
                let _ = event_tx.try_send(ev);
            }
            Ok(())
        },
    )
    .await;

    if let Some(tx) = stop_tick_cell.lock().expect("stop cell").take() {
        let _ = tx.send(());
    }
    let _ = ticker_handle.await;

    let outcome = stream_res?;
    if outcome == StreamOutcome::Cancelled {
        lifecycle.transition_to(LifecycleState::Failed);
        emit_cancelled(event_tx).await;
        return Ok(());
    }

    // Close any remaining span if the model returned only thinking/empty text.
    let remaining_closed = {
        tracker
            .lock()
            .expect("tracker lock")
            .close_if_open(assembler.before_content_index())
    };
    if let Some(closed_ev) = remaining_closed {
        let _ = event_tx.send(closed_ev).await;
    }

    let tracker_owned = Arc::try_unwrap(tracker)
        .map(|m| m.into_inner().expect("tracker lock"))
        .unwrap_or_default();
    let work_spans = tracker_owned.into_completed_opt();

    let assistant_text = assembler.visible_text().to_string();
    let (content_blocks, provider_usage) = assembler.into_content_blocks();
    let final_usage = resolve_turn_usage_with_fallback(
        &creds,
        &model_id,
        provider_usage,
        system_prompt,
        loaded_tools,
        &sanitized,
        &assistant_text,
    );

    let now_iso = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let assistant_msg = SessionMessage {
        id: format!("msg_{}", Ulid::new()),
        role: MessageRole::Assistant,
        kind: MessageKind::Message,
        timestamp: now_iso.clone(),
        provider: Some(provider.id().to_string()),
        model: Some(model_id),
        feedback: None,
        feedback_updated_at: None,
        usage: Some(final_usage),
        work_spans,
        cited_source_indices: None,
        compaction: None,
        content: content_blocks,
    };

    bundle.context.last_input_tokens = final_usage.input_tokens;
    bundle.updated_at = now_iso;
    bundle.messages.push(assistant_msg);
    store.save_bundle_and_sync_index(&bundle).await?;

    lifecycle.transition_to(LifecycleState::Done);
    let _ = event_tx
        .send(SessionEvent::TokenUsageUpdated {
            input_tokens: final_usage.input_tokens,
            output_tokens: final_usage.output_tokens,
            context_window_limit: model_cfg.context_window,
        })
        .await;
    let _ = event_tx.send(SessionEvent::TurnComplete).await;
    let _ = event_tx.send(SessionEvent::Done).await;

    Ok(())
}

async fn persist_turn_attachment(
    store: &SessionStore,
    session_dir: &std::path::Path,
    att: &TurnAttachment,
) -> Result<Option<ContentBlock>> {
    let Some(b64) = att.data_base64.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let media_ref = save_media_attachment(
        store.locks(),
        session_dir,
        &att.filename,
        &att.mime_type,
        b64,
    )
    .await?;
    Ok(Some(media_ref))
}

async fn resolve_turn_model(
    store: &SessionStore,
    http: &ProviderHttpClient,
    bundle: &SessionBundle,
    override_provider: Option<&str>,
    override_model: Option<&str>,
) -> Result<(Provider, String, ApiCredentials, ModelConfig)> {
    let profile = store.config().load_profile_raw().await?;

    let (default_provider, default_model) = match bundle.mode {
        SessionMode::Research => (
            profile.defaults.research_provider.as_str(),
            profile.defaults.research_model.as_str(),
        ),
        SessionMode::Work => (
            profile.defaults.work_provider.as_str(),
            profile.defaults.work_model.as_str(),
        ),
    };

    let raw_provider = override_provider
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| bundle.provider.as_deref().map(str::trim).filter(|s| !s.is_empty()))
        .or_else(|| (!default_provider.trim().is_empty()).then_some(default_provider.trim()))
        .ok_or_else(|| {
            OperonError::Validation(
                "no LLM provider configured; configure a provider in Settings -> Models".to_string(),
            )
        })?;

    let raw_model = override_model
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| bundle.model.as_deref().map(str::trim).filter(|s| !s.is_empty()))
        .or_else(|| (!default_model.trim().is_empty()).then_some(default_model.trim()))
        .ok_or_else(|| {
            OperonError::Validation(
                "no model selected; choose a model before sending a prompt".to_string(),
            )
        })?;

    let provider = Provider::from_id(raw_provider).ok_or_else(|| {
        OperonError::Validation(format!("unsupported provider '{raw_provider}'"))
    })?;

    let creds = store
        .config()
        .resolve_provider_credentials(provider.id(), None, None)
        .await?;

    let model_cfg = http.fetch_model_metadata(&creds, raw_model).await?;
    Ok((provider, raw_model.to_string(), creds, model_cfg))
}

fn auto_title_from_prompt(text: &str) -> String {
    let first_line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or(text.trim());
    first_line.chars().take(48).collect()
}

async fn emit_cancelled(event_tx: &mpsc::Sender<SessionEvent>) {
    let _ = event_tx.send(SessionEvent::Cancelled).await;
    let _ = event_tx.send(SessionEvent::Done).await;
}
