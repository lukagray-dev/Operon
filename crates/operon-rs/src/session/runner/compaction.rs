//! Automatic threshold and manual `/compact` context-window compaction inside `SessionRunner`.
//!
//! What this file does:
//! - Evaluates whether the active slice has reached the configured `compaction_threshold_ratio`
//!   of `context_window_limit` (querying Gemini/Anthropic pre-flight token count endpoints when
//!   near threshold).
//! - Emits `CompactionStarted`, runs the fixed `=== COMPACTION INSTRUCTIONS ===`
//!   summarization request over either `messages[active_from..latest_user_turn_start]`
//!   (automatic) or `messages[active_from..messages.len()]` (manual `/compact`),
//!   inserts the `kind: "compaction"` checkpoint, advances `active_from_message_index`,
//!   persists the bundle, and emits `CompactionOccurred`.

use std::collections::HashMap;

use chrono::Utc;
use tokio::sync::mpsc;

use crate::context::compaction::{
    CompactionPlan, apply_compaction_checkpoint, prepare_compaction, prepare_manual_compaction,
};
use crate::context::normalize::{ChatRequestParams, StreamAssembler, build_chat_request};
use crate::context::token_tracker::{
    count_text_tokens, evaluate_budget, try_fetch_provider_input_tokens,
};
use crate::context::types::{
    ContentBlock, DEFAULT_COMPACTION_THRESHOLD_RATIO, MessageKind, MessageRole, ReasoningEffort,
    SessionBundle, SessionMessage,
};
use crate::error::{OperonError, Result};
use crate::events::{SessionCommand, SessionEvent};
use crate::providers::{ApiCredentials, ModelConfig, ProviderHttpClient};
use crate::session::store::SessionStore;
use crate::tools::dispatcher::ReadLedger;

use super::http::{StreamOutcome, stream_chat_request_with_http};
use super::loop_impl::resolve_turn_model;

/// Parameters for an explicit manual `/compact` invocation (`session.compact`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompactRequest {
    /// Target session ID (`res_`, `wrk_`).
    pub session_id: String,
    /// Optional user prompt guiding what the compaction summary should preserve.
    pub instructions: Option<String>,
    /// Optional provider override from UI footer.
    pub provider: Option<String>,
    /// Optional model override from UI footer.
    pub model: Option<String>,
}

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

/// Computes the pre-flight provider token-count ratio relative to the configured threshold.
#[must_use]
pub fn compute_preflight_ratio(threshold_ratio: f64) -> f64 {
    let safe_ratio = if threshold_ratio.is_finite() && (0.1..=1.0).contains(&threshold_ratio) {
        threshold_ratio
    } else {
        DEFAULT_COMPACTION_THRESHOLD_RATIO
    };
    (safe_ratio - 0.10).max(0.10)
}

async fn resolve_live_threshold_ratio(store: &SessionStore, fallback: f64) -> f64 {
    store
        .config()
        .load_app()
        .await
        .map(|app| app.behavior.compaction_threshold_ratio)
        .ok()
        .filter(|r| r.is_finite() && (0.1..=1.0).contains(r))
        .unwrap_or(if fallback.is_finite() && (0.1..=1.0).contains(&fallback) {
            fallback
        } else {
            DEFAULT_COMPACTION_THRESHOLD_RATIO
        })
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
        event_tx: _,
    } = *ctx;

    bundle.context.compaction_threshold_ratio =
        resolve_live_threshold_ratio(store, bundle.context.compaction_threshold_ratio).await;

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

    // If local estimate approaches the configured threshold (default 85% for 95%),
    // optionally confirm exact token count directly with Gemini or Anthropic endpoints.
    let mut effective_tokens = report.estimated_input_tokens;
    let preflight_ratio = compute_preflight_ratio(bundle.context.compaction_threshold_ratio);
    let near_threshold =
        effective_tokens >= ((report.context_window_limit as f64) * preflight_ratio).floor() as u64;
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
        }) && let Some(provider_tokens) =
            try_fetch_provider_input_tokens(http.client(), creds, &model.model_id, &req.body).await
        {
            effective_tokens = provider_tokens;
        }
    }

    if effective_tokens < report.compaction_threshold_tokens {
        return Ok(false);
    }

    let Some(plan) = prepare_compaction(&bundle.messages, bundle.context.active_from_message_index)
    else {
        return Ok(false);
    };

    run_compaction_plan(ctx, bundle, &plan, effective_tokens, cmd_rx, read_ledger).await
}

/// Executes an explicit manual `/compact` request end-to-end, emitting streaming
/// [`SessionEvent`]s and guaranteeing a terminal `Done`, `Cancelled`, or `Error` event.
pub async fn execute_manual_compaction(
    store: &SessionStore,
    http: &ProviderHttpClient,
    req: CompactRequest,
    event_tx: mpsc::Sender<SessionEvent>,
    mut cmd_rx: mpsc::Receiver<SessionCommand>,
) {
    if let Err(err) =
        execute_manual_compaction_inner(store, http, req, &event_tx, &mut cmd_rx).await
    {
        let _ = event_tx
            .send(SessionEvent::Error {
                message: err.to_string(),
            })
            .await;
    }
}

async fn execute_manual_compaction_inner(
    store: &SessionStore,
    http: &ProviderHttpClient,
    req: CompactRequest,
    event_tx: &mpsc::Sender<SessionEvent>,
    cmd_rx: &mut mpsc::Receiver<SessionCommand>,
) -> Result<()> {
    let mut bundle = store.load_bundle(&req.session_id).await?;
    if bundle.connector_id.is_some() {
        return Err(OperonError::Validation(
            "Connector sessions do not support manual compaction.".to_string(),
        ));
    }

    let (_provider, _model_id, creds, model_cfg) = resolve_turn_model(
        store,
        http,
        Some(&bundle),
        bundle.mode,
        req.provider.as_deref(),
        req.model.as_deref(),
    )
    .await?;

    bundle.context.context_window_limit = model_cfg.context_window;
    bundle.context.compaction_threshold_ratio =
        resolve_live_threshold_ratio(store, bundle.context.compaction_threshold_ratio).await;

    let Some(plan) = prepare_manual_compaction(
        &bundle.messages,
        bundle.context.active_from_message_index,
        req.instructions.as_deref(),
    ) else {
        return Err(OperonError::Validation(
            "Nothing to compact in this conversation yet.".to_string(),
        ));
    };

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
        &model_cfg.model_id,
        system_prompt,
        loaded_tools,
        &bundle.messages,
        &bundle.context,
    );

    let media_base64 = HashMap::new();
    let ctx = CompactionRunContext {
        store,
        http,
        creds: &creds,
        model: &model_cfg,
        media_base64: &media_base64,
        event_tx,
    };

    let cancelled = run_compaction_plan(
        &ctx,
        &mut bundle,
        &plan,
        report.estimated_input_tokens,
        cmd_rx,
        None,
    )
    .await?;
    if cancelled {
        let _ = event_tx.send(SessionEvent::Cancelled).await;
        let _ = event_tx.send(SessionEvent::Done).await;
        return Ok(());
    }

    let _ = event_tx
        .send(SessionEvent::TokenUsageUpdated {
            input_tokens: bundle.context.last_input_tokens,
            output_tokens: 0,
            context_window_limit: model_cfg.context_window,
        })
        .await;
    let _ = event_tx.send(SessionEvent::Done).await;
    Ok(())
}

async fn run_compaction_plan(
    ctx: &CompactionRunContext<'_>,
    bundle: &mut SessionBundle,
    plan: &CompactionPlan,
    tokens_before: u64,
    cmd_rx: &mut mpsc::Receiver<SessionCommand>,
    read_ledger: Option<&mut ReadLedger>,
) -> Result<bool> {
    let CompactionRunContext {
        store,
        http,
        creds,
        model,
        event_tx,
        ..
    } = *ctx;

    let system_prompt = bundle
        .initial_snapshot
        .as_ref()
        .map(|s| s.system_prompt.as_str())
        .unwrap_or("");

    let _ = event_tx
        .send(SessionEvent::CompactionStarted { tokens_before })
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
    let outcome = stream_chat_request_with_http(http, creds.provider, &req, cmd_rx, |delta| {
        let _ = assembler.push_delta(delta);
        Ok(())
    })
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

    let tokens_after = count_text_tokens(creds.provider, &model.model_id, &summary).saturating_add(
        count_text_tokens(creds.provider, &model.model_id, system_prompt),
    );

    let active_idx =
        apply_compaction_checkpoint(bundle, plan, summary.clone(), tokens_before, tokens_after);
    if let Some(ledger) = read_ledger {
        ledger.clear();
    }
    bundle.context.last_input_tokens = tokens_after;
    bundle.updated_at = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    store.save_bundle_and_sync_index(bundle).await?;

    let _ = event_tx
        .send(SessionEvent::CompactionOccurred {
            tokens_before,
            tokens_after,
            active_from_message_index: active_idx,
            summary,
        })
        .await;

    Ok(false)
}
