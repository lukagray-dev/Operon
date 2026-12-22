//! Core agent turn loop: persist user turn -> hydrate ReadLedger -> multi-iteration
//! tool loop -> compaction check -> sanitize -> normalize -> stream SSE -> PermissionEvaluator
//! + execute tools -> validate Research citations -> persist assistant reply.

use std::path::Path;
use std::sync::{Arc, Mutex};

use chrono::{Local, Utc};
use serde_json::Value;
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
use crate::session::store::history::{
    prune_rollback_sidecars, retained_prompt_media, truncate_bundle,
};
use crate::session::store::media::{
    load_media_base64_map, resolve_media_path, save_media_attachment,
};
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use crate::tools::browser::BrowserHost;
use crate::tools::dispatcher::{ToolDispatcher, build_turn_tools_with_host};

use super::citations::finalize_citations;
use super::commands::poll_cancelled;
use super::compaction::{CompactionRunContext, maybe_compact_before_turn_with_ledger};
use super::http::{StreamOutcome, stream_chat_request_with_http};
use super::prompt::GRILL_MODE_INSTRUCTIONS;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use super::prompt::build_turn_browser_context;
use super::tool_dispatch::{ToolBatchContext, ToolBatchOutcome, execute_tool_batch};
use super::work_spans::WorkSpanTracker;
use super::{TurnAttachment, TurnRequest};

/// Safety ceiling on tool-execution round trips within a single user turn.
const MAX_TOOL_ITERATIONS: usize = 25;

/// Executes a single user prompt turn end-to-end (including multi-step tool loops),
/// emitting streaming [`SessionEvent`]s onto `event_tx` and guaranteeing a terminal
/// `Done`, `Cancelled`, or `Error` event.
pub async fn execute_turn(
    store: &SessionStore,
    http: &ProviderHttpClient,
    req: TurnRequest,
    event_tx: mpsc::Sender<SessionEvent>,
    mut cmd_rx: mpsc::Receiver<SessionCommand>,
) {
    if let Err(err) = execute_turn_inner(
        store,
        http,
        req,
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        None,
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        Default::default(),
        &event_tx,
        &mut cmd_rx,
    )
    .await
    {
        let _ = event_tx
            .send(SessionEvent::Error {
                message: err.to_string(),
            })
            .await;
    }
}

/// Executes a single user prompt turn with an attached non-mobile [`BrowserHost`] backend.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub async fn execute_turn_with_browser(
    store: &SessionStore,
    http: &ProviderHttpClient,
    req: TurnRequest,
    browser_host: Option<Arc<dyn BrowserHost>>,
    event_tx: mpsc::Sender<SessionEvent>,
    cmd_rx: mpsc::Receiver<SessionCommand>,
) {
    execute_turn_with_host_tools(
        store,
        http,
        req,
        browser_host,
        Default::default(),
        event_tx,
        cmd_rx,
    )
    .await;
}

/// Accept user-selected MCP tools alongside the host browser.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(super) async fn execute_turn_with_host_tools(
    store: &SessionStore,
    http: &ProviderHttpClient,
    req: TurnRequest,
    browser_host: Option<Arc<dyn BrowserHost>>,
    mcp: crate::tools::session_tools::mcp::TurnMcp,
    event_tx: mpsc::Sender<SessionEvent>,
    mut cmd_rx: mpsc::Receiver<SessionCommand>,
) {
    if let Err(err) =
        execute_turn_inner(store, http, req, browser_host, mcp, &event_tx, &mut cmd_rx).await
    {
        let _ = event_tx
            .send(SessionEvent::Error {
                message: err.to_string(),
            })
            .await;
    }
}

/// Detects a leading `/plan` slash command (`"/plan"`, `"/plan ..."`, `"/plan\n..."`).
#[must_use]
pub fn is_plan_slash_command(text: &str) -> bool {
    let trimmed = text.trim_start();
    if let Some(rest) = trimmed.strip_prefix("/plan") {
        return rest.is_empty() || rest.starts_with(char::is_whitespace);
    }
    false
}

/// Detects a leading `/grill` slash command (`"/grill"`, `"/grill ..."`, `"/grill\n..."`).
#[must_use]
pub fn is_grill_slash_command(text: &str) -> bool {
    let trimmed = text.trim_start();
    if let Some(rest) = trimmed.strip_prefix("/grill") {
        return rest.is_empty() || rest.starts_with(char::is_whitespace);
    }
    false
}

async fn execute_turn_inner(
    store: &SessionStore,
    http: &ProviderHttpClient,
    req: TurnRequest,
    #[cfg(not(any(target_os = "android", target_os = "ios")))] browser_host: Option<
        Arc<dyn BrowserHost>,
    >,
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    preselected_mcp: crate::tools::session_tools::mcp::TurnMcp,
    event_tx: &mpsc::Sender<SessionEvent>,
    cmd_rx: &mut mpsc::Receiver<SessionCommand>,
) -> Result<()> {
    let mut lifecycle = LifecycleState::Idle;
    lifecycle.transition_to(LifecycleState::Running);

    let trimmed_text = req.text.trim().to_string();
    if trimmed_text.is_empty() && req.attachments.is_empty() && req.edit.is_none() {
        return Err(OperonError::Validation(
            "session.send requires non-empty text or attachments".to_string(),
        ));
    }

    let effective_plan_mode =
        req.plan_mode.unwrap_or(false) || is_plan_slash_command(&trimmed_text);
    let effective_grill_mode =
        req.grill_mode.unwrap_or(false) || is_grill_slash_command(&trimmed_text);
    let reasoning_effort = req.reasoning_effort.unwrap_or(ReasoningEffort::Medium);
    let auto_approve = req.auto_approve.unwrap_or(false);

    let mut bundle = store.load_bundle(&req.session_id).await?;
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let session_tasks = store.session_tasks(&bundle.id);
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let runtime = store.session_mcp(&bundle.id);
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let mut mcp = runtime.lock().await;
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        // The preceding turn may have finished saving while we waited.
        bundle = store.load_bundle(&req.session_id).await?;
        mcp.retain_selected(&bundle.mcp_server_ids);
        if bundle.mode == SessionMode::Work {
            mcp.extend(preselected_mcp);
            mcp.remember_in(&mut bundle.mcp_server_ids);
        }
    }
    let (provider, model_id, creds, model_cfg) = resolve_turn_model(
        store,
        http,
        Some(&bundle),
        bundle.mode,
        req.provider.as_deref(),
        req.model.as_deref(),
    )
    .await?;

    // Save any uploaded base64 attachments into `<session-dir>/med_<ULID>.media`.
    let session_dir = store.session_dir_for_bundle(&bundle);
    let mut user_blocks: Vec<ContentBlock> = Vec::new();
    if !trimmed_text.is_empty() {
        user_blocks.push(ContentBlock::Text {
            text: trimmed_text.clone(),
        });
    }
    if let Some(edit) = &req.edit {
        let retained = retained_prompt_media(&bundle, &edit.message_id, &edit.retained_media_ids)?;
        for block in &retained {
            if let ContentBlock::MediaRef { media_id, .. } = block {
                let path = resolve_media_path(&session_dir, media_id)?;
                if !tokio::fs::symlink_metadata(&path)
                    .await
                    .map_err(|e| OperonError::io(&path, e))?
                    .is_file()
                {
                    return Err(OperonError::Validation(
                        "Retained attachment is unavailable".into(),
                    ));
                }
            }
        }
        truncate_bundle(&mut bundle, &edit.message_id, false)?;
        user_blocks.extend(retained);
    }
    for att in &req.attachments {
        if let Some(media_block) = persist_turn_attachment(store, &session_dir, att).await? {
            user_blocks.push(media_block);
        }
    }

    if user_blocks.is_empty() {
        return Err(OperonError::Validation(
            "Prompt needs text or an attachment".into(),
        ));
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
    if req.edit.is_some() {
        // A cleanup failure must not undo an already committed prompt replacement.
        if let Err(error) = prune_rollback_sidecars(&session_dir, &bundle).await {
            tracing::warn!(%error, "Edited prompt sidecar cleanup failed");
        }
    }

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    if bundle.mode == SessionMode::Work {
        mcp.restore(store.config(), &bundle.mcp_server_ids).await;
    }

    // Sync the resolved model's context window limit to the UI immediately when a turn
    // starts (important when switching models mid-session before the first LLM delta returns).
    let _ = event_tx
        .send(SessionEvent::TokenUsageUpdated {
            input_tokens: bundle.context.last_input_tokens,
            output_tokens: 0,
            context_window_limit: model_cfg.context_window,
        })
        .await;

    if poll_cancelled(cmd_rx) {
        lifecycle.transition_to(LifecycleState::Failed);
        emit_cancelled(event_tx).await;
        return Ok(());
    }

    let mut dispatcher = ToolDispatcher::new(http.clone());
    // Hydrate ReadLedger across the current uncompacted window so `edit_file` recognizes
    // files inspected in earlier turns of this session.
    let init_active_start = bundle
        .context
        .active_from_message_index
        .min(bundle.messages.len());
    dispatcher.ledger_mut().hydrate_from_messages(
        store.paths(),
        bundle.workspace_dir.as_deref(),
        &bundle.messages[init_active_start..],
    );

    let tracker = Arc::new(Mutex::new(WorkSpanTracker::new()));

    for _iter in 0..MAX_TOOL_ITERATIONS {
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
        let media_base64 =
            load_media_base64_map(&session_dir, &bundle.messages[active_start..]).await?;

        // Check `95%` context window limit and run sliding-bookmark compaction if triggered.
        let compaction_ctx = CompactionRunContext {
            store,
            http,
            creds: &creds,
            model: &model_cfg,
            media_base64: &media_base64,
            event_tx,
        };
        if maybe_compact_before_turn_with_ledger(
            &compaction_ctx,
            &mut bundle,
            cmd_rx,
            Some(dispatcher.ledger_mut()),
        )
        .await?
        {
            lifecycle.transition_to(LifecycleState::Failed);
            emit_cancelled(event_tx).await;
            return Ok(());
        }

        // Sanitize active window `[active_from_message_index..]` and normalize for active provider.
        let active_start = bundle
            .context
            .active_from_message_index
            .min(bundle.messages.len());
        let sanitized = sanitize_for_provider(&bundle.messages[active_start..], provider);
        let base_system_prompt = bundle
            .initial_snapshot
            .as_ref()
            .map(|s| s.system_prompt.as_str())
            .unwrap_or("");
        let base_tools = bundle
            .initial_snapshot
            .as_ref()
            .map(|s| s.loaded_tools.as_slice())
            .unwrap_or(&[]);
        let perms = store.config().load_permissions().await?;
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        let browser_host_available = browser_host.is_some();
        #[cfg(any(target_os = "android", target_os = "ios"))]
        let browser_host_available = false;

        #[allow(unused_mut)]
        let mut turn_tools = build_turn_tools_with_host(
            base_tools,
            bundle.mode,
            &perms,
            effective_plan_mode,
            browser_host_available,
        );
        if !model_cfg.supports_vision && !model_cfg.supports_video {
            turn_tools.retain(|tool| tool.name != "view_media");
        }
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        if bundle.mode == SessionMode::Work {
            turn_tools.extend(mcp.definitions(&perms));
            if bundle.host != Some(crate::config::schema::HostKind::Desktop)
                || bundle.connector_id.is_some()
            {
                turn_tools.retain(|tool| !crate::tools::cron::NAMES.contains(&tool.name.as_str()));
            }
        }

        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        let dynamic_browser_ctx = build_turn_browser_context(
            store,
            bundle.mode,
            bundle.host,
            &perms,
            browser_host.as_ref(),
        )
        .await;
        #[cfg(any(target_os = "android", target_os = "ios"))]
        let dynamic_browser_ctx: Option<String> = None;

        let mut effective_system_prompt = match dynamic_browser_ctx {
            Some(ctx) if !base_system_prompt.is_empty() => format!("{base_system_prompt}\n\n{ctx}"),
            Some(ctx) => ctx,
            None => base_system_prompt.to_string(),
        };
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        if bundle.mode == SessionMode::Work
            && let Ok(mcp_cfg) = store.config().load_mcp().await
            && let Some(skills_ctx) =
                super::prompt::build_turn_skills_context(store.paths(), &mcp_cfg)
        {
            if !effective_system_prompt.is_empty() {
                effective_system_prompt.push_str("\n\n");
            }
            effective_system_prompt.push_str(&skills_ctx);
        }
        if effective_grill_mode {
            if !effective_system_prompt.is_empty() {
                effective_system_prompt.push_str("\n\n");
            }
            effective_system_prompt.push_str(GRILL_MODE_INSTRUCTIONS);
        }
        let system_prompt = effective_system_prompt.as_str();

        let chat_req = build_chat_request(&ChatRequestParams {
            creds: &creds,
            model: &model_cfg,
            system_prompt,
            tools: &turn_tools,
            messages: &sanitized,
            media_base64: &media_base64,
            reasoning_effort,
        })?;

        // Ensure an active `WorkSpan` is open across thinking/tool iterations + 1s ticker.
        let initial_tick = {
            let mut guard = tracker.lock().expect("tracker lock");
            guard.ensure_open();
            guard.current_tick_event()
        };
        if let Some(tick_ev) = initial_tick {
            let _ = event_tx.send(tick_ev).await;
        }

        let (stop_tick_tx, mut stop_tick_rx) = oneshot::channel::<()>();
        let stop_tick_cell = Arc::new(Mutex::new(Some(stop_tick_tx)));
        let ticker_tx = event_tx.clone();
        let ticker_tracker = Arc::clone(&tracker);
        let ticker_handle = tokio::spawn(async move {
            let mut interval = tokio::time::interval(std::time::Duration::from_secs(1));
            interval.tick().await;
            loop {
                tokio::select! {
                    _ = &mut stop_tick_rx => break,
                    _ = interval.tick() => {
                        let tick_opt = ticker_tracker
                            .lock()
                            .expect("tracker lock")
                            .current_tick_event();
                        if let Some(tick) = tick_opt
                            && ticker_tx.send(tick).await.is_err()
                        {
                            break;
                        }
                    }
                }
            }
        });

        let mut assembler = StreamAssembler::new();
        let stream_res =
            stream_chat_request_with_http(http, provider, &chat_req, cmd_rx, |delta| {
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
            })
            .await;

        let outcome = match stream_res {
            Ok(o) => o,
            Err(err) => {
                if let Some(tx) = stop_tick_cell.lock().expect("stop cell").take() {
                    let _ = tx.send(());
                }
                let _ = ticker_handle.await;
                return Err(err);
            }
        };

        if outcome == StreamOutcome::Cancelled {
            if let Some(tx) = stop_tick_cell.lock().expect("stop cell").take() {
                let _ = tx.send(());
            }
            let _ = ticker_handle.await;
            lifecycle.transition_to(LifecycleState::Failed);
            emit_cancelled(event_tx).await;
            return Ok(());
        }

        // Emit `ToolCallArgsReady` for all non-`ask_question` tool invocations so UI cards
        // display query/URL/file titles immediately while tools execute.
        for ready_ev in assembler.ready_tool_call_events() {
            let _ = event_tx.send(ready_ev).await;
        }

        let assistant_text = assembler.visible_text().to_string();
        let (mut content_blocks, provider_usage) = assembler.into_content_blocks();
        let final_usage = resolve_turn_usage_with_fallback(
            &creds,
            &model_id,
            provider_usage,
            system_prompt,
            &turn_tools,
            &sanitized,
            &assistant_text,
        );
        bundle.context.last_input_tokens = final_usage.input_tokens;

        let tool_uses: Vec<(String, String, Value)> = content_blocks
            .iter()
            .filter_map(|block| match block {
                ContentBlock::ToolUse {
                    id, name, input, ..
                } => Some((id.clone(), name.clone(), input.clone())),
                _ => None,
            })
            .collect();

        if tool_uses.is_empty() {
            // Final assistant response (no more tools): stop ticker and close any open span.
            if let Some(tx) = stop_tick_cell.lock().expect("stop cell").take() {
                let _ = tx.send(());
            }
            let _ = ticker_handle.await;

            let remaining_closed = {
                let before_idx = usize::from(matches!(
                    content_blocks.first(),
                    Some(ContentBlock::Thinking { .. })
                ));
                tracker
                    .lock()
                    .expect("tracker lock")
                    .close_if_open(before_idx)
            };
            if let Some(closed_ev) = remaining_closed {
                let _ = event_tx.send(closed_ev).await;
            }

            let work_spans = tracker.lock().expect("tracker lock").take_completed_opt();

            // Validate `[[n]]` citations & strip out-of-range markers in AI Research mode.
            let cited_source_indices = if bundle.mode == SessionMode::Research {
                let sources_slice = bundle.sources.as_deref().unwrap_or(&[]);
                let cited = apply_research_citations(&mut content_blocks, sources_slice);
                (!cited.is_empty()).then_some(cited)
            } else {
                None
            };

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
                cited_source_indices,
                compaction: None,
                content: content_blocks,
            };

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
            return Ok(());
        }

        // Intermediate assistant message with tool calls: persist `Assistant(ToolUse)`
        // before running tools so reload mid-`ask_question` or approval still shows the card.
        let intermediate_spans = tracker.lock().expect("tracker lock").take_completed_opt();
        let now_iso = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        let intermediate_asst_idx = bundle.messages.len();
        bundle.updated_at = now_iso.clone();
        bundle.messages.push(SessionMessage {
            id: format!("msg_{}", Ulid::new()),
            role: MessageRole::Assistant,
            kind: MessageKind::Message,
            timestamp: now_iso,
            provider: Some(provider.id().to_string()),
            model: Some(model_id.clone()),
            feedback: None,
            feedback_updated_at: None,
            usage: Some(final_usage),
            work_spans: intermediate_spans,
            cited_source_indices: None,
            compaction: None,
            content: content_blocks,
        });
        store.save_bundle_and_sync_index(&bundle).await?;

        // Emit updated usage after the model call before running tools.
        let _ = event_tx
            .send(SessionEvent::TokenUsageUpdated {
                input_tokens: final_usage.input_tokens,
                output_tokens: final_usage.output_tokens,
                context_window_limit: model_cfg.context_window,
            })
            .await;

        let batch_outcome = execute_tool_batch(
            &mut dispatcher,
            &mut bundle,
            &tool_uses,
            ToolBatchContext {
                #[cfg(not(any(target_os = "android", target_os = "ios")))]
                mcp: &mut mcp,
                store,
                http,
                session_dir: &session_dir,
                asst_msg_idx: intermediate_asst_idx,
                provider,
                model_id: &model_id,
                creds: &creds,
                model_cfg: &model_cfg,
                reasoning_effort,
                auto_approve,
                plan_mode: effective_plan_mode,
                subagent_id: None,
                #[cfg(not(any(target_os = "android", target_os = "ios")))]
                browser_host: browser_host.as_ref(),
                #[cfg(not(any(target_os = "android", target_os = "ios")))]
                session_tasks: Some(&session_tasks),
            },
            event_tx,
            cmd_rx,
            |bundle_ref| {
                // Pause the live ticker and close the active span before waiting on user input.
                if let Some(tx) = stop_tick_cell.lock().expect("stop cell").take() {
                    let _ = tx.send(());
                }
                let before_idx = bundle_ref.messages[intermediate_asst_idx].content.len();
                if let Some(closed_ev) = tracker
                    .lock()
                    .expect("tracker lock")
                    .close_if_open(before_idx)
                {
                    let _ = event_tx.try_send(closed_ev);
                }
                if let Some(spans) = tracker.lock().expect("tracker lock").take_completed_opt() {
                    let target = &mut bundle_ref.messages[intermediate_asst_idx].work_spans;
                    let list = target.get_or_insert_with(Vec::new);
                    list.extend(spans);
                }
            },
        )
        .await;

        if let Some(tx) = stop_tick_cell.lock().expect("stop cell").take() {
            let _ = tx.send(());
        }
        let _ = ticker_handle.await;

        let cancelled = matches!(batch_outcome, ToolBatchOutcome::Cancelled(_));
        let (ToolBatchOutcome::Completed(completed) | ToolBatchOutcome::Cancelled(completed)) =
            batch_outcome;
        completed.append_to(&mut bundle);
        store.save_bundle_and_sync_index(&bundle).await?;
        if cancelled {
            lifecycle.transition_to(LifecycleState::Failed);
            emit_cancelled(event_tx).await;
            return Ok(());
        }
    }

    Err(OperonError::Session(format!(
        "turn exceeded maximum tool execution iterations ({MAX_TOOL_ITERATIONS})"
    )))
}

fn apply_research_citations(
    content_blocks: &mut [ContentBlock],
    sources: &[crate::context::types::SourceEntry],
) -> Vec<u32> {
    let mut all_cited: Vec<u32> = Vec::new();
    for block in content_blocks {
        if let ContentBlock::Text { text } = block {
            let (cleaned, cited) = finalize_citations(text, sources);
            *text = cleaned;
            for idx in cited {
                if !all_cited.contains(&idx) {
                    all_cited.push(idx);
                }
            }
        }
    }
    all_cited
}

async fn persist_turn_attachment(
    store: &SessionStore,
    session_dir: &Path,
    att: &TurnAttachment,
) -> Result<Option<ContentBlock>> {
    let Some(b64) = att
        .data_base64
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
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

pub(in crate::session) async fn resolve_turn_model(
    store: &SessionStore,
    http: &ProviderHttpClient,
    bundle: Option<&SessionBundle>,
    mode: SessionMode,
    override_provider: Option<&str>,
    override_model: Option<&str>,
) -> Result<(Provider, String, ApiCredentials, ModelConfig)> {
    let profile = store.config().load_profile_raw().await?;

    let (default_provider, default_model) = match mode {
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
        .or_else(|| {
            bundle
                .and_then(|bundle| bundle.provider.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .or_else(|| (!default_provider.trim().is_empty()).then_some(default_provider.trim()))
        .ok_or_else(|| {
            OperonError::Validation(
                "no LLM provider configured; configure a provider in Settings -> Models"
                    .to_string(),
            )
        })?;

    let raw_model = override_model
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            bundle
                .and_then(|bundle| bundle.model.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .or_else(|| (!default_model.trim().is_empty()).then_some(default_model.trim()))
        .ok_or_else(|| {
            OperonError::Validation(
                "no model selected; choose a model before sending a prompt".to_string(),
            )
        })?;

    let provider = Provider::from_id(raw_provider)
        .ok_or_else(|| OperonError::Validation(format!("unsupported provider '{raw_provider}'")))?;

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
