//! Automatic `95%` context-window compaction execution inside `SessionRunner`.
//!
//! What this file does:
//! - Evaluates whether the active slice has reached `95%` of `context_window_limit`
//!   (querying Gemini/Anthropic pre-flight token count endpoints when near threshold).
//! - Emits `CompactionStarted`, runs the fixed `=== COMPACTION INSTRUCTIONS ===`
//!   summarization request over `messages[active_from..latest_user_turn_start]`,
//!   inserts the `kind: "compaction"` checkpoint, advances `active_from_message_index`,
//!   persists the bundle, and emits `CompactionOccurred`.

use std::collections::HashMap;

use chrono::Utc;
use tokio::sync::mpsc;

use crate::context::compaction::{apply_compaction_checkpoint, prepare_compaction};
use crate::context::normalize::{ChatRequestParams, StreamAssembler, build_chat_request};
use crate::context::token_tracker::{
    count_text_tokens, evaluate_budget, try_fetch_provider_input_tokens,
};
use crate::context::types::{
    ContentBlock, MessageKind, MessageRole, ReasoningEffort, SessionBundle, SessionMessage,
};
use crate::error::{OperonError, Result};
use crate::events::{SessionCommand, SessionEvent};
use crate::providers::{ApiCredentials, ModelConfig, ProviderHttpClient};
use crate::session::store::SessionStore;
use crate::tools::dispatcher::ReadLedger;

use super::http::{StreamOutcome, stream_chat_request_with_http};

/// Shared context passed into [`maybe_compact_before_turn`].
pub struct CompactionRunContext<'a> {
    /// Session persistence store.
    pub store: &'a SessionStore,
    /// Pooled HTTP client wrapper.
    pub http: &'a ProviderHttpClient,
    /// Active provider credentials.
    pub creds: &'a ApiCredentials,
    /// Active model configuration.
    pub model: &'a ModelConfig,
    /// Pre-loaded base64 media payloads.
    pub media_base64: &'a HashMap<String, String>,
    /// Outbound streaming event channel.
    pub event_tx: &'a mpsc::Sender<SessionEvent>,
}

/// Checks if `bundle` needs compaction before dispatching the latest user turn,
/// running compaction transparently if triggered and clearing `read_ledger` if provided.
///
/// Returns `Ok(true)` if cancelled mid-compaction, `Ok(false)` otherwise.
pub async fn maybe_compact_before_turn(
    ctx: &CompactionRunContext<'_>,
    bundle: &mut SessionBundle,
    cmd_rx: &mut mpsc::Receiver<SessionCommand>,
) -> Result<bool> {
    maybe_compact_before_turn_with_ledger(ctx, bundle, cmd_rx, None).await
}

/// Variant of [`maybe_compact_before_turn`] that also resets `read_ledger` upon compaction.
pub async fn maybe_compact_before_turn_with_ledger(
    ctx: &CompactionRunContext<'_>,
    bundle: &mut SessionBundle,
    cmd_rx: &mut mpsc::Receiver<SessionCommand>,
    read_ledger: Option<&mut ReadLedger>,
) -> Result<bool> {
    let CompactionRunContext {
        store,
        http,
        creds,
        model,
        media_base64,
        event_tx,
    } = *ctx;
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

    let report = evaluate_budget(
        creds.provider,
        &model.model_id,
        system_prompt,
        loaded_tools,
        &bundle.messages,
        &bundle.context,
    );

    // If local estimate is >= 85% of context limit, optionally confirm exact token count
    // directly with Gemini `:countTokens` or Anthropic `/v1/messages/count_tokens`.
    let mut effective_tokens = report.estimated_input_tokens;
    let near_threshold =
        effective_tokens >= ((report.context_window_limit as f64) * 0.85).floor() as u64;
    if near_threshold {
        let start = bundle
            .context
            .active_from_message_index
            .min(bundle.messages.len());
        if let Ok(req) = build_chat_request(&ChatRequestParams {
            creds,
            model,
            system_prompt,
            tools: loaded_tools,
            messages: &bundle.messages[start..],
            media_base64,
            reasoning_effort: ReasoningEffort::Off,
        }) && let Some(provider_tokens) = try_fetch_provider_input_tokens(
            http.client(),
            creds,
            &model.model_id,
            &req.body,
        )
        .await
        {
            effective_tokens = provider_tokens;
        }
    }

    if effective_tokens < report.compaction_threshold_tokens {
        return Ok(false);
    }

    let Some(plan) =
        prepare_compaction(&bundle.messages, bundle.context.active_from_message_index)
    else {
        return Ok(false);
    };

    let _ = event_tx
        .send(SessionEvent::CompactionStarted {
            tokens_before: effective_tokens,
        })
        .await;

    let compaction_prompt_msg = SessionMessage {
        id: "msg_compaction_req".to_string(),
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
        content: vec![ContentBlock::Text {
            text: plan.summarization_prompt.clone(),
        }],
    };

    let req = build_chat_request(&ChatRequestParams {
        creds,
        model,
        system_prompt: "You are a precise technical context-compaction assistant.",
        tools: &[],
        messages: &[compaction_prompt_msg],
        media_base64: &HashMap::new(),
        reasoning_effort: ReasoningEffort::Off,
    })?;

    let mut assembler = StreamAssembler::new();
    let outcome = stream_chat_request_with_http(
        http,
        creds.provider,
        &req,
        cmd_rx,
        |delta| {
            let _ = assembler.push_delta(delta);
            Ok(())
        },
    )
    .await?;

    if outcome == StreamOutcome::Cancelled {
        return Ok(true);
    }

    let summary = assembler.visible_text().trim().to_string();
    if summary.is_empty() {
        return Err(OperonError::Session(
            "compaction call returned an empty summary".to_string(),
        ));
    }

    let tokens_after = count_text_tokens(creds.provider, &model.model_id, &summary)
        .saturating_add(count_text_tokens(creds.provider, &model.model_id, system_prompt));

    let active_idx = apply_compaction_checkpoint(
        bundle,
        &plan,
        summary.clone(),
        effective_tokens,
        tokens_after,
    );
    if let Some(ledger) = read_ledger {
        ledger.clear();
    }
    bundle.context.last_input_tokens = tokens_after;
    bundle.updated_at = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    store.save_bundle_and_sync_index(bundle).await?;

    let _ = event_tx
        .send(SessionEvent::CompactionOccurred {
            tokens_before: effective_tokens,
            tokens_after,
            active_from_message_index: active_idx,
            summary,
        })
        .await;

    Ok(false)
}
