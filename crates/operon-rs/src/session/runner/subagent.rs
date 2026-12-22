//! Isolated child `SessionRunner` loop (`sub_<ULID>.json`) inheriting parent
//! `initial_snapshot`, `workspace_dir`, and `PermissionEvaluator` rules (with `subagent` stripped).

use std::collections::HashMap;
use std::path::Path;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use std::sync::Arc;

use chrono::{Local, Utc};
use serde_json::Value;
use tokio::sync::mpsc;
use ulid::Ulid;

use crate::config::atomic::write_json_locked;
use crate::context::normalize::{ChatRequestParams, StreamAssembler, build_chat_request};
use crate::context::sanitizer::sanitize_for_provider;
use crate::context::sanitizer::timestamp::build_turn_timestamp_message;
use crate::context::token_tracker::resolve_turn_usage_with_fallback;
use crate::context::types::{
    ContentBlock, MessageKind, MessageRole, ReasoningEffort, SESSION_BUNDLE_SCHEMA_VERSION,
    SessionBundle, SessionContextState, SessionMessage,
};
use crate::events::{SessionCommand, SessionEvent};
use crate::providers::{ApiCredentials, ModelConfig, Provider, ProviderHttpClient};
use crate::session::store::SessionStore;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use crate::tools::browser::BrowserHost;
use crate::tools::dispatcher::{ToolDispatcher, build_turn_tools_with_host};
use crate::tools::session_tools::subagent;

use super::commands::poll_cancelled;
use super::http::{StreamOutcome, stream_chat_request_with_http};
use super::tool_dispatch::{ToolBatchContext, ToolBatchOutcome, execute_tool_batch};

const MAX_SUBAGENT_ITERATIONS: usize = 25;

/// Input parameters for running an isolated child subagent turn.
pub struct SubagentRunParams<'a> {
    /// Parent session store (provides `ConfigStore`, `OperonPaths`, and locks).
    pub store: &'a SessionStore,
    /// Shared HTTP client.
    pub http: &'a ProviderHttpClient,
    /// Parent session bundle (source of `initial_snapshot`, `workspace_dir`, `mode`).
    pub parent_bundle: &'a SessionBundle,
    /// Parent session directory (`<parent-session-id>/`) where `sub_<ULID>.json` lives.
    pub parent_session_dir: &'a Path,
    /// Parent `tool_use` call ID.
    pub call_id: &'a str,
    /// Validated `subagent` tool arguments (`task`, `title`).
    pub args: &'a subagent::args::SubagentArgs,
    /// Active provider inherited from parent turn.
    pub provider: Provider,
    /// Active model ID inherited from parent turn.
    pub model_id: &'a str,
    /// Active credentials inherited from parent turn.
    pub creds: &'a ApiCredentials,
    /// Active model configuration inherited from parent turn.
    pub model_cfg: &'a ModelConfig,
    /// Reasoning effort inherited from parent turn.
    pub reasoning_effort: ReasoningEffort,
    /// Auto-approve setting inherited from parent turn.
    pub auto_approve: bool,
    /// Parent event stream (`SubagentSpawned`, `SubagentProgress`, forwarded `AskQuestion`/`Approval*`, `SubagentCompleted`).
    pub event_tx: &'a mpsc::Sender<SessionEvent>,
    /// Parent command receiver (cooperative `Cancel` and forwarded user responses).
    pub cmd_rx: &'a mut mpsc::Receiver<SessionCommand>,
    /// Optional inherited browser automation backend.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pub browser_host: Option<&'a Arc<dyn BrowserHost>>,
}

/// Outcome returned from [`run_subagent_turn`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubagentRunOutcome {
    /// Subagent finished (either succeeded or failed gracefully with diagnostic text).
    Finished {
        /// Generated `sub_<ULID>` identifier.
        subagent_session_id: String,
        /// Formatted `=== Subagent Completed (...) ===` or error banner.
        content: String,
        /// Whether the subagent failed.
        is_error: bool,
    },
    /// Parent turn was cancelled while the subagent was running.
    Cancelled {
        /// Generated `sub_<ULID>` identifier persisted so far.
        subagent_session_id: String,
    },
}

/// Executes an isolated child agent turn persisted at `<parent_session_dir>/sub_<ULID>.json`.
pub async fn run_subagent_turn(params: SubagentRunParams<'_>) -> SubagentRunOutcome {
    let sub_id = format!("sub_{}", Ulid::new());
    let sub_path = params.parent_session_dir.join(format!("{sub_id}.json"));

    let mut child_snapshot = params.parent_bundle.initial_snapshot.clone();
    if let Some(snap) = &mut child_snapshot {
        // Strip `subagent` to prevent recursive child spawning.
        snap.loaded_tools.retain(|t| t.name != "subagent");
    }

    let now_iso = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let ts_msg = build_turn_timestamp_message(Local::now());
    let task_msg = SessionMessage {
        id: format!("msg_{}", Ulid::new()),
        role: MessageRole::User,
        kind: MessageKind::Message,
        timestamp: now_iso.clone(),
        provider: None,
        model: None,
        feedback: None,
        feedback_updated_at: None,
        usage: None,
        work_spans: None,
        cited_source_indices: None,
        compaction: None,
        content: vec![ContentBlock::Text {
            text: params.args.task.clone(),
        }],
    };

    let mut sub_bundle = SessionBundle {
        version: SESSION_BUNDLE_SCHEMA_VERSION,
        id: sub_id.clone(),
        title: params.args.title.clone(),
        mode: params.parent_bundle.mode,
        host: params.parent_bundle.host,
        connector_id: params.parent_bundle.connector_id.clone(),
        connector_peer_id: params.parent_bundle.connector_peer_id.clone(),
        mcp_server_ids: Default::default(),
        parent_session_id: Some(params.parent_bundle.id.clone()),
        forked_from: None,
        workspace_dir: params.parent_bundle.workspace_dir.clone(),
        provider: Some(params.provider.id().to_string()),
        model: Some(params.model_id.to_string()),
        created_at: now_iso.clone(),
        updated_at: now_iso,
        todos: Some(Vec::new()),
        context: SessionContextState {
            context_window_limit: params.model_cfg.context_window,
            ..SessionContextState::default()
        },
        initial_snapshot: child_snapshot,
        sources: None,
        messages: vec![ts_msg, task_msg],
    };

    if let Err(err) = write_json_locked(params.store.locks(), &sub_path, &sub_bundle).await {
        let msg = subagent::error::format_subagent_error(
            &format!("Failed to persist subagent session '{sub_id}': {err}"),
            &format!("Target path: '{}'", sub_path.display()),
            "Check ~/.operon/sessions/ directory permissions.",
        );
        let _ = params
            .event_tx
            .send(SessionEvent::SubagentFailed {
                call_id: params.call_id.to_string(),
                subagent_session_id: sub_id.clone(),
                error: msg.clone(),
            })
            .await;
        return SubagentRunOutcome::Finished {
            subagent_session_id: sub_id,
            content: msg,
            is_error: true,
        };
    }

    let _ = params
        .event_tx
        .send(SessionEvent::SubagentSpawned {
            call_id: params.call_id.to_string(),
            subagent_session_id: sub_id.clone(),
            title: params.args.title.clone(),
        })
        .await;

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let mut mcp = crate::tools::session_tools::mcp::TurnMcp::default();
    let mut dispatcher = ToolDispatcher::new(params.http.clone());
    let empty_media = HashMap::new();

    for _iter in 0..MAX_SUBAGENT_ITERATIONS {
        if poll_cancelled(params.cmd_rx) {
            return SubagentRunOutcome::Cancelled {
                subagent_session_id: sub_id,
            };
        }

        let perms = match params.store.config().load_permissions().await {
            Ok(p) => p,
            Err(err) => {
                return fail_subagent(
                    params.store,
                    &sub_path,
                    &mut sub_bundle,
                    params.call_id,
                    &sub_id,
                    params.event_tx,
                    &format!("Failed to load permissions: {err}"),
                )
                .await;
            }
        };

        let base_system_prompt = sub_bundle
            .initial_snapshot
            .as_ref()
            .map(|s| s.system_prompt.as_str())
            .unwrap_or("");
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        let effective_system_prompt = if sub_bundle.mode == crate::config::schema::SessionMode::Work
            && let Ok(mcp_cfg) = params.store.config().load_mcp().await
            && let Some(skills_ctx) =
                super::prompt::build_turn_skills_context(params.store.paths(), &mcp_cfg)
        {
            if base_system_prompt.is_empty() {
                skills_ctx
            } else {
                format!("{base_system_prompt}\n\n{skills_ctx}")
            }
        } else {
            base_system_prompt.to_string()
        };
        #[cfg(any(target_os = "android", target_os = "ios"))]
        let effective_system_prompt = base_system_prompt.to_string();
        let system_prompt = effective_system_prompt.as_str();
        let base_tools = sub_bundle
            .initial_snapshot
            .as_ref()
            .map(|s| s.loaded_tools.as_slice())
            .unwrap_or(&[]);
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        let browser_host_available = params.browser_host.is_some();
        #[cfg(any(target_os = "android", target_os = "ios"))]
        let browser_host_available = false;

        #[allow(unused_mut)]
        let mut turn_tools = build_turn_tools_with_host(
            base_tools,
            sub_bundle.mode,
            &perms,
            false,
            browser_host_available,
        );
        if !params.model_cfg.supports_vision && !params.model_cfg.supports_video {
            turn_tools.retain(|tool| tool.name != "view_media");
        }
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        turn_tools.retain(|tool| !crate::tools::cron::NAMES.contains(&tool.name.as_str()));
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        turn_tools.extend(mcp.definitions(&perms));

        let sanitized = sanitize_for_provider(&sub_bundle.messages, params.provider);
        let chat_req = match build_chat_request(&ChatRequestParams {
            creds: params.creds,
            model: params.model_cfg,
            system_prompt,
            tools: &turn_tools,
            messages: &sanitized,
            media_base64: &empty_media,
            reasoning_effort: params.reasoning_effort,
        }) {
            Ok(req) => req,
            Err(err) => {
                return fail_subagent(
                    params.store,
                    &sub_path,
                    &mut sub_bundle,
                    params.call_id,
                    &sub_id,
                    params.event_tx,
                    &err.to_string(),
                )
                .await;
            }
        };

        let mut assembler = StreamAssembler::new();
        let stream_res = stream_chat_request_with_http(
            params.http,
            params.provider,
            &chat_req,
            params.cmd_rx,
            |delta| {
                let _ = assembler.push_delta(delta);
                Ok(())
            },
        )
        .await;

        let outcome = match stream_res {
            Ok(o) => o,
            Err(err) => {
                return fail_subagent(
                    params.store,
                    &sub_path,
                    &mut sub_bundle,
                    params.call_id,
                    &sub_id,
                    params.event_tx,
                    &err.to_string(),
                )
                .await;
            }
        };

        if outcome == StreamOutcome::Cancelled {
            return SubagentRunOutcome::Cancelled {
                subagent_session_id: sub_id,
            };
        }

        let assistant_text = assembler.visible_text().to_string();
        let (content_blocks, provider_usage) = assembler.into_content_blocks();
        let final_usage = resolve_turn_usage_with_fallback(
            params.creds,
            params.model_id,
            provider_usage,
            system_prompt,
            &turn_tools,
            &sanitized,
            &assistant_text,
        );
        sub_bundle.context.last_input_tokens = final_usage.input_tokens;

        let tool_uses: Vec<(String, String, Value)> = content_blocks
            .iter()
            .filter_map(|block| match block {
                ContentBlock::ToolUse {
                    id, name, input, ..
                } => Some((id.clone(), name.clone(), input.clone())),
                _ => None,
            })
            .collect();

        let step_iso = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        let asst_idx = sub_bundle.messages.len();
        sub_bundle.updated_at = step_iso.clone();
        sub_bundle.messages.push(SessionMessage {
            id: format!("msg_{}", Ulid::new()),
            role: MessageRole::Assistant,
            kind: MessageKind::Message,
            timestamp: step_iso,
            provider: Some(params.provider.id().to_string()),
            model: Some(params.model_id.to_string()),
            feedback: None,
            feedback_updated_at: None,
            usage: Some(final_usage),
            work_spans: None,
            cited_source_indices: None,
            compaction: None,
            content: content_blocks,
        });
        let _ = write_json_locked(params.store.locks(), &sub_path, &sub_bundle).await;

        if tool_uses.is_empty() {
            let formatted = subagent::output::format_subagent_completed(&sub_id, &assistant_text);
            let _ = params
                .event_tx
                .send(SessionEvent::SubagentCompleted {
                    call_id: params.call_id.to_string(),
                    subagent_session_id: sub_id.clone(),
                    summary: formatted.clone(),
                })
                .await;
            return SubagentRunOutcome::Finished {
                subagent_session_id: sub_id,
                content: formatted,
                is_error: false,
            };
        }

        let tool_names: Vec<&str> = tool_uses.iter().map(|(_, n, _)| n.as_str()).collect();
        let _ = params
            .event_tx
            .send(SessionEvent::SubagentProgress {
                subagent_session_id: sub_id.clone(),
                message: format!("Running {}", tool_names.join(", ")),
            })
            .await;

        let batch_res = execute_tool_batch(
            &mut dispatcher,
            &mut sub_bundle,
            &tool_uses,
            ToolBatchContext {
                #[cfg(not(any(target_os = "android", target_os = "ios")))]
                mcp: &mut mcp,
                store: params.store,
                http: params.http,
                session_dir: params.parent_session_dir,
                asst_msg_idx: asst_idx,
                provider: params.provider,
                model_id: params.model_id,
                creds: params.creds,
                model_cfg: params.model_cfg,
                reasoning_effort: params.reasoning_effort,
                auto_approve: params.auto_approve,
                plan_mode: false,
                subagent_id: Some(&sub_id),
                #[cfg(not(any(target_os = "android", target_os = "ios")))]
                browser_host: params.browser_host,
                #[cfg(not(any(target_os = "android", target_os = "ios")))]
                session_tasks: None,
            },
            params.event_tx,
            params.cmd_rx,
            |_| {},
        )
        .await;

        let cancelled = matches!(batch_res, ToolBatchOutcome::Cancelled(_));
        let (ToolBatchOutcome::Completed(completed) | ToolBatchOutcome::Cancelled(completed)) =
            batch_res;
        completed.append_to(&mut sub_bundle);
        let _ = write_json_locked(params.store.locks(), &sub_path, &sub_bundle).await;
        if cancelled {
            return SubagentRunOutcome::Cancelled {
                subagent_session_id: sub_id,
            };
        }
    }

    fail_subagent(
        params.store,
        &sub_path,
        &mut sub_bundle,
        params.call_id,
        &sub_id,
        params.event_tx,
        &format!("Subagent exceeded maximum tool iterations ({MAX_SUBAGENT_ITERATIONS})."),
    )
    .await
}

async fn fail_subagent(
    store: &SessionStore,
    sub_path: &Path,
    sub_bundle: &mut SessionBundle,
    call_id: &str,
    sub_id: &str,
    event_tx: &mpsc::Sender<SessionEvent>,
    reason: &str,
) -> SubagentRunOutcome {
    let banner = subagent::error::format_subagent_error(
        reason,
        &format!("Subagent session '{sub_id}' aborted before completion."),
        "Narrow the delegated task scope or inspect the subagent trace.",
    );
    sub_bundle.updated_at = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let _ = write_json_locked(store.locks(), sub_path, sub_bundle).await;
    let _ = event_tx
        .send(SessionEvent::SubagentFailed {
            call_id: call_id.to_string(),
            subagent_session_id: sub_id.to_string(),
            error: banner.clone(),
        })
        .await;
    SubagentRunOutcome::Finished {
        subagent_session_id: sub_id.to_string(),
        content: banner,
        is_error: true,
    }
}
