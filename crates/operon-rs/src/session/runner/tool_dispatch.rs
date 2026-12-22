//! Bridges `SessionRunner` tool calls to `PermissionEvaluator`, `ToolDispatcher`,
//! `session::runner::citations`, `session::runner::subagent`, and interactive
//! `ask_question` / `approval.respond` turn suspension.

use std::path::Path;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use std::sync::Arc;
use std::time::Instant;

use serde_json::Value;
use tokio::sync::mpsc;

use crate::config::schema::{PermissionPolicyDecision, SessionMode};
use crate::context::types::{ContentBlock, PermissionRecord, ReasoningEffort, SessionBundle};
use crate::events::{SessionCommand, SessionEvent};
use crate::policy::{
    PolicyEvaluation, evaluate_step_3_and_4, format_policy_denied,
    format_user_declined, persist_allowed_root,
};
use crate::providers::{ApiCredentials, ModelConfig, Provider, ProviderHttpClient};
use crate::session::store::SessionStore;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use crate::tools::browser::BrowserHost;
use crate::tools::dispatcher::{ToolDispatchContext, ToolDispatcher, format_tool_error};
use crate::tools::session_tools::{ask_question, subagent};
use crate::tools::shared::check_malformed_tool_args;
use crate::tools::web::{web_fetch, web_search};

use super::citations;
use super::commands::{
    ApprovalWaitOutcome, AskWaitOutcome, poll_cancelled, wait_for_approval_response,
    wait_for_ask_response,
};
use super::subagent::{SubagentRunOutcome, SubagentRunParams, run_subagent_turn};

/// Runtime context shared across all tool calls in a single assistant turn batch.
pub struct ToolBatchContext<'a> {
    /// MCP connections and tool definitions shared between batches of this turn.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pub mcp: &'a mut crate::tools::session_tools::mcp::TurnMcp,
    /// Persistence store (`ConfigStore`, `OperonPaths`, locks).
    pub store: &'a SessionStore,
    /// Shared HTTP client.
    pub http: &'a ProviderHttpClient,
    /// Active session directory (`<session-id>/`).
    pub session_dir: &'a Path,
    /// Index of the persisted `Assistant(ToolUse)` message in `bundle.messages`.
    pub asst_msg_idx: usize,
    /// Active provider for the turn.
    pub provider: Provider,
    /// Active model ID.
    pub model_id: &'a str,
    /// Active credentials.
    pub creds: &'a ApiCredentials,
    /// Active model capabilities.
    pub model_cfg: &'a ModelConfig,
    /// Reasoning effort inherited by child subagents.
    pub reasoning_effort: ReasoningEffort,
    /// Whether `auto_approve` is enabled for Step 4 `"ask"` prompts.
    pub auto_approve: bool,
    /// Whether `/plan` mode (`create_plan`) is active for this turn.
    pub plan_mode: bool,
    /// Present (`Some(sub_<ULID>)`) when running inside a child subagent turn.
    pub subagent_id: Option<&'a str>,
    /// Optional browser automation backend (`ReverseRpcBrowserHost` or `DesktopCdpBrowserHost`).
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pub browser_host: Option<&'a Arc<dyn BrowserHost>>,
    /// Optional per-session background shell task registry.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pub session_tasks: Option<&'a crate::tools::shell::tasks::SharedTaskRegistry>,
}

/// Completed outputs produced by a batch of `ToolUse` blocks.
#[derive(Debug, Clone)]
pub struct ToolBatchCompleted {
    /// `ContentBlock::ToolResult` entries matching each `ToolUse`.
    pub tool_results: Vec<ContentBlock>,
    /// Any `ContentBlock::MediaRef` attachments produced by `view_media`.
    pub media_refs: Vec<ContentBlock>,
}

impl ToolBatchCompleted {
    /// Live checkpoints and final history share one shape. Include only operations
    /// that finished so cancellation cannot invent successes for pending calls.
    pub fn append_to(self, bundle: &mut SessionBundle) {
        if self.tool_results.is_empty() && self.media_refs.is_empty() {
            return;
        }
        let mut content = self.tool_results;
        content.extend(self.media_refs);
        let timestamp = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        bundle.updated_at = timestamp.clone();
        bundle.messages.push(crate::context::types::SessionMessage {
            id: format!("msg_{}", ulid::Ulid::new()),
            role: crate::context::types::MessageRole::Tool,
            kind: crate::context::types::MessageKind::ToolResult,
            timestamp,
            provider: None,
            model: None,
            feedback: None,
            feedback_updated_at: None,
            usage: None,
            work_spans: None,
            cited_source_indices: None,
            compaction: None,
            content,
        });
    }
}

/// Result of executing all `ToolUse` blocks for one assistant turn.
#[derive(Debug, Clone)]
pub enum ToolBatchOutcome {
    /// All tool calls completed (including any interactive pauses) with results ready.
    Completed(ToolBatchCompleted),
    /// User cancelled the session turn during or between tool executions.
    Cancelled(ToolBatchCompleted),
}

/// Executes `tool_uses` sequentially, running the 5-step `PermissionEvaluator` gate in
/// Work mode, emitting streaming `SessionEvent`s, and updating `bundle.sources` / `bundle.todos`.
pub async fn execute_tool_batch<F>(
    dispatcher: &mut ToolDispatcher,
    bundle: &mut SessionBundle,
    tool_uses: &[(String, String, Value)],
    ctx: ToolBatchContext<'_>,
    event_tx: &mpsc::Sender<SessionEvent>,
    cmd_rx: &mut mpsc::Receiver<SessionCommand>,
    mut before_suspend: F,
) -> ToolBatchOutcome
where
    F: FnMut(&mut SessionBundle),
{
    let asst_msg_idx = ctx.asst_msg_idx;
    let mut results = Vec::with_capacity(tool_uses.len());
    let mut media_refs = Vec::new();
    let emit_parent_tool_events = ctx.subagent_id.is_none();

    for (call_id, name, input) in tool_uses {
        if poll_cancelled(cmd_rx) {
            return ToolBatchOutcome::Cancelled(ToolBatchCompleted {
                tool_results: results,
                media_refs,
            });
        }

        let validation_error = check_malformed_tool_args(name, input);
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        let validation_error = validation_error.or_else(|| {
            if crate::tools::cron::NAMES.contains(&name.as_str())
                && (bundle.host != Some(crate::config::schema::HostKind::Desktop)
                    || bundle.connector_id.is_some() || ctx.subagent_id.is_some())
            {
                return Some(format_policy_denied(name, "Schedule tools require an interactive Desktop Work session."));
            }
            if bundle.mode == SessionMode::Work
                && name.starts_with("mcp__")
                && ctx.mcp.route(name).is_none()
            {
                // An old tool name can still appear in the transcript after a
                // reconnect fails. Report the missing route before evaluating permissions.
                Some(format_tool_error(
                    "MCP Tool Unavailable",
                    name,
                    "This MCP tool is not loaded in this Work session.",
                    "No action ran.",
                    "Use list_mcp and load_mcp_tools to load its server, then use a tool name returned by the load.",
                ))
            } else {
                None
            }
        });
        if let Some(banner) = validation_error {
            if emit_parent_tool_events {
                let _ = event_tx
                    .send(SessionEvent::ToolCallResult {
                        call_id: call_id.clone(),
                        name: name.clone(),
                        is_error: true,
                        content: banner.clone(),
                        duration_ms: Some(0),
                        file_outcomes: Vec::new(),
                        assigned_source_indices: None,
                    })
                    .await;
            }
            results.push(ContentBlock::ToolResult {
                tool_use_id: call_id.clone(),
                name: name.clone(),
                content: banner,
                is_error: true,
                duration_ms: Some(0),
                file_outcomes: Vec::new(),
                assigned_source_indices: None,
            });
            continue;
        }

        if name == "ask_question" {
            let started = Instant::now();
            match ask_question::executor::validate_request(input) {
                Err(banner) => {
                    results.push(ContentBlock::ToolResult {
                        tool_use_id: call_id.clone(),
                        name: name.clone(),
                        content: banner,
                        is_error: true,
                        duration_ms: Some(started.elapsed().as_millis() as u64),
                        file_outcomes: Vec::new(),
                        assigned_source_indices: None,
                    });
                }
                Ok(args) => {
                    before_suspend(bundle);
                    let _ = event_tx
                        .send(SessionEvent::AskQuestion {
                            request_id: call_id.clone(),
                            question: args.question.clone(),
                            options: args.options.clone(),
                            subagent_session_id: ctx.subagent_id.map(str::to_string),
                        })
                        .await;

                    match wait_for_ask_response(cmd_rx, call_id).await {
                        AskWaitOutcome::Cancelled => {
                            return ToolBatchOutcome::Cancelled(ToolBatchCompleted {
                                tool_results: results,
                                media_refs,
                            });
                        }
                        AskWaitOutcome::Answered(answer) => {
                            let content =
                                ask_question::executor::format_resumed_answer(&args, &answer);
                            results.push(ContentBlock::ToolResult {
                                tool_use_id: call_id.clone(),
                                name: name.clone(),
                                content,
                                is_error: false,
                                duration_ms: Some(started.elapsed().as_millis() as u64),
                                file_outcomes: Vec::new(),
                                assigned_source_indices: None,
                            });
                        }
                    }
                }
            }
            continue;
        }

        // Prevent nested subagent recursion even if a child model hallucinates a `subagent` call.
        if ctx.subagent_id.is_some() && name == "subagent" {
            let banner = format_policy_denied(
                "subagent",
                "Nested subagent calls inside an active subagent are prohibited.",
            );
            results.push(ContentBlock::ToolResult {
                tool_use_id: call_id.clone(),
                name: name.clone(),
                content: banner,
                is_error: true,
                duration_ms: Some(0),
                file_outcomes: Vec::new(),
                assigned_source_indices: None,
            });
            continue;
        }

        // Enforce 5-step `PermissionEvaluator` gate in Work mode (AI Research stays isolated).
        let mut permission_record: Option<PermissionRecord> = None;
        if bundle.mode == SessionMode::Work {
            match check_and_resolve_work_permission(
                bundle,
                &ctx,
                call_id,
                name,
                input,
                event_tx,
                cmd_rx,
                &mut before_suspend,
            )
            .await
            {
                PermissionGateOutcome::Cancelled => {
                    return ToolBatchOutcome::Cancelled(ToolBatchCompleted {
                        tool_results: results,
                        media_refs,
                    });
                }
                PermissionGateOutcome::Proceed(rec) => {
                    permission_record = Some(rec);
                }
                PermissionGateOutcome::Denied { rec, banner } => {
                    update_tool_use_metadata(bundle, asst_msg_idx, call_id, Some(rec), None);
                    if emit_parent_tool_events {
                        let _ = event_tx
                            .send(SessionEvent::ToolCallResult {
                                call_id: call_id.clone(),
                                name: name.clone(),
                                is_error: true,
                                content: banner.clone(),
                                duration_ms: Some(0),
                                file_outcomes: Vec::new(),
                                assigned_source_indices: None,
                            })
                            .await;
                    }
                    results.push(ContentBlock::ToolResult {
                        tool_use_id: call_id.clone(),
                        name: name.clone(),
                        content: banner,
                        is_error: true,
                        duration_ms: Some(0),
                        file_outcomes: Vec::new(),
                        assigned_source_indices: None,
                    });
                    continue;
                }
            }
        }

        // Handle `subagent` tool via isolated `sub_<ULID>.json` child SessionRunner.
        if bundle.mode == SessionMode::Work && name == "subagent" {
            let started = Instant::now();
            let sub_outcome = match subagent::executor::validate_request(input) {
                Err(banner) => {
                    update_tool_use_metadata(
                        bundle,
                        asst_msg_idx,
                        call_id,
                        permission_record,
                        None,
                    );
                    (banner, true, None)
                }
                Ok(sub_args) => {
                    let run_res = Box::pin(run_subagent_turn(SubagentRunParams {
                        store: ctx.store,
                        http: ctx.http,
                        parent_bundle: bundle,
                        parent_session_dir: ctx.session_dir,
                        call_id,
                        args: &sub_args,
                        provider: ctx.provider,
                        model_id: ctx.model_id,
                        creds: ctx.creds,
                        model_cfg: ctx.model_cfg,
                        reasoning_effort: ctx.reasoning_effort,
                        auto_approve: ctx.auto_approve,
                        event_tx,
                        cmd_rx,
                        #[cfg(not(any(target_os = "android", target_os = "ios")))]
                        browser_host: ctx.browser_host,
                    }))
                    .await;
                    match run_res {
                        SubagentRunOutcome::Cancelled {
                            subagent_session_id,
                        } => {
                            // The child may have finished writes before cancellation.
                            update_tool_use_metadata(
                                bundle,
                                asst_msg_idx,
                                call_id,
                                permission_record,
                                Some(subagent_session_id),
                            );
                            return ToolBatchOutcome::Cancelled(ToolBatchCompleted {
                                tool_results: results,
                                media_refs,
                            });
                        }
                        SubagentRunOutcome::Finished {
                            subagent_session_id,
                            content,
                            is_error,
                        } => {
                            update_tool_use_metadata(
                                bundle,
                                asst_msg_idx,
                                call_id,
                                permission_record,
                                Some(subagent_session_id),
                            );
                            (content, is_error, None)
                        }
                    }
                }
            };

            let duration_ms = started.elapsed().as_millis() as u64;
            if emit_parent_tool_events {
                let _ = event_tx
                    .send(SessionEvent::ToolCallResult {
                        call_id: call_id.clone(),
                        name: name.clone(),
                        is_error: sub_outcome.1,
                        content: sub_outcome.0.clone(),
                        duration_ms: Some(duration_ms),
                        file_outcomes: Vec::new(),
                        assigned_source_indices: sub_outcome.2.clone(),
                    })
                    .await;
            }
            results.push(ContentBlock::ToolResult {
                tool_use_id: call_id.clone(),
                name: name.clone(),
                content: sub_outcome.0,
                is_error: sub_outcome.1,
                duration_ms: Some(duration_ms),
                file_outcomes: Vec::new(),
                assigned_source_indices: sub_outcome.2,
            });
            continue;
        }

        if permission_record.is_some() {
            update_tool_use_metadata(bundle, asst_msg_idx, call_id, permission_record, None);
        }

        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        let mcp_outcome = if bundle.mode == SessionMode::Work
            && crate::tools::dispatcher::mcp::handles(name)
        {
            Some(
                crate::tools::dispatcher::mcp::execute(ctx.mcp, ctx.store.config(), name, input)
                    .await,
            )
        } else {
            None
        };
        #[cfg(any(target_os = "android", target_os = "ios"))]
        let mcp_outcome = None;
        let outcome = match mcp_outcome {
            Some(outcome) => outcome,
            None => execute_single_non_interactive(dispatcher, bundle, &ctx, name, input).await,
        };

        if !outcome.media_refs.is_empty() {
            media_refs.extend(outcome.media_refs);
        }

        let event = emit_parent_tool_events.then(|| SessionEvent::ToolCallResult {
            call_id: call_id.clone(),
            name: name.clone(),
            is_error: outcome.is_error,
            content: outcome.content.clone(),
            duration_ms: Some(outcome.duration_ms),
            file_outcomes: outcome.file_outcomes.clone(),
            assigned_source_indices: outcome.assigned_source_indices.clone(),
        });

        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        let loaded_mcp = emit_parent_tool_events
            && bundle.mode == SessionMode::Work
            && name == "load_mcp_tools"
            && !outcome.is_error;
        #[cfg(any(target_os = "android", target_os = "ios"))]
        let loaded_mcp = false;
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        if loaded_mcp {
            ctx.mcp.remember_in(&mut bundle.mcp_server_ids);
        }
        let checkpoint =
            loaded_mcp || (emit_parent_tool_events && !outcome.file_outcomes.is_empty());
        results.push(ContentBlock::ToolResult {
            tool_use_id: call_id.clone(),
            name: name.clone(),
            content: outcome.content,
            is_error: outcome.is_error,
            duration_ms: Some(outcome.duration_ms),
            file_outcomes: outcome.file_outcomes,
            assigned_source_indices: outcome.assigned_source_indices,
        });
        if checkpoint {
            // Save MCP selections and file activity before publishing. A later
            // call in this batch may wait for approval or be cancelled.
            ToolBatchCompleted {
                tool_results: results.clone(),
                media_refs: media_refs.clone(),
            }
            .append_to(bundle);
            if let Err(error) = ctx.store.save_bundle_and_sync_index(bundle).await {
                tracing::warn!(%error, "Unable to checkpoint tool activity before the batch completes");
            }
            bundle.messages.pop();
        }
        if let Some(event) = event {
            let _ = event_tx.send(event).await;
        }
        if emit_parent_tool_events
            && !outcome.is_error
            && matches!(name.as_str(), "todo_create" | "todo_update")
        {
            let _ = event_tx
                .send(SessionEvent::TodosUpdated {
                    todos: bundle.todos.clone().unwrap_or_default(),
                })
                .await;
        }
    }

    ToolBatchOutcome::Completed(ToolBatchCompleted {
        tool_results: results,
        media_refs,
    })
}

enum PermissionGateOutcome {
    Proceed(PermissionRecord),
    Denied {
        rec: PermissionRecord,
        banner: String,
    },
    Cancelled,
}

#[allow(clippy::too_many_arguments)]
async fn check_and_resolve_work_permission<F>(
    bundle: &mut SessionBundle,
    ctx: &ToolBatchContext<'_>,
    call_id: &str,
    tool_name: &str,
    input: &Value,
    event_tx: &mpsc::Sender<SessionEvent>,
    cmd_rx: &mut mpsc::Receiver<SessionCommand>,
    before_suspend: &mut F,
) -> PermissionGateOutcome
where
    F: FnMut(&mut SessionBundle),
{
    let perms = match ctx.store.config().load_permissions().await {
        Ok(p) => p,
        Err(err) => {
            return PermissionGateOutcome::Denied {
                rec: PermissionRecord {
                    decision: PermissionPolicyDecision::Deny,
                    scope: Some("policy_load_error".to_string()),
                },
                banner: format_policy_denied(
                    tool_name,
                    &format!("Unable to load permissions.json: {err}"),
                ),
            };
        }
    };

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let browser_host_available = ctx.browser_host.is_some();
    #[cfg(any(target_os = "android", target_os = "ios"))]
    let browser_host_available = false;

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let readonly_skill_dirs = if bundle.mode == SessionMode::Work
        && crate::policy::evaluator::is_read_only_fs_tool(tool_name)
    {
        match ctx.store.config().load_mcp().await {
            Ok(mcp) => crate::mcp::skills::enabled_skill_dirs(ctx.store.paths(), &mcp),
            Err(_) => Vec::new(),
        }
    } else {
        Vec::new()
    };
    #[cfg(any(target_os = "android", target_os = "ios"))]
    let readonly_skill_dirs: Vec<std::path::PathBuf> = Vec::new();

    let eval = crate::policy::evaluator::evaluate_tool_call_with_skills(
        ctx.store.paths(),
        &perms,
        bundle.workspace_dir.as_deref(),
        ctx.plan_mode,
        browser_host_available,
        &readonly_skill_dirs,
        tool_name,
        input,
    );

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let eval = if tool_name.starts_with("mcp__") {
        crate::policy::evaluator::evaluate_mcp_call(&perms, tool_name, ctx.mcp.route(tool_name))
    } else {
        eval
    };

    let after_oob = match eval {
        PolicyEvaluation::Allow { scope } => {
            return PermissionGateOutcome::Proceed(PermissionRecord {
                decision: PermissionPolicyDecision::Allow,
                scope: Some(scope.to_string()),
            });
        }
        PolicyEvaluation::Deny { reason } => {
            return PermissionGateOutcome::Denied {
                rec: PermissionRecord {
                    decision: PermissionPolicyDecision::Deny,
                    scope: Some("policy_deny".to_string()),
                },
                banner: format_policy_denied(tool_name, &reason),
            };
        }
        PolicyEvaluation::OutOfBounds {
            tool,
            path,
            suggested_root,
            reason,
        } => {
            before_suspend(bundle);
            let req_id = format!("perm_{call_id}");
            let args_json = serde_json::to_string(input).unwrap_or_else(|_| "{}".to_string());
            let _ = event_tx
                .send(SessionEvent::OutOfBoundsDirPrompt {
                    request_id: req_id.clone(),
                    tool: tool.clone(),
                    path: path.clone(),
                    reason,
                    args_json,
                })
                .await;

            match wait_for_approval_response(cmd_rx, &req_id).await {
                ApprovalWaitOutcome::Cancelled => return PermissionGateOutcome::Cancelled,
                ApprovalWaitOutcome::Denied => {
                    return PermissionGateOutcome::Denied {
                        rec: PermissionRecord {
                            decision: PermissionPolicyDecision::Deny,
                            scope: Some("user_declined_oob".to_string()),
                        },
                        banner: format_user_declined(&tool, Some(&path)),
                    };
                }
                ApprovalWaitOutcome::AllowOnce => evaluate_step_3_and_4(&perms, &tool, Some(path)),
                ApprovalWaitOutcome::AllowAndAdd => {
                    let updated_perms =
                        match persist_allowed_root(ctx.store.config(), &suggested_root).await {
                            Ok(next) => next,
                            Err(err) => {
                                return PermissionGateOutcome::Denied {
                                    rec: PermissionRecord {
                                        decision: PermissionPolicyDecision::Deny,
                                        scope: Some("allowlist_save_failed".to_string()),
                                    },
                                    banner: format_policy_denied(
                                        &tool,
                                        &format!("Failed to persist allowed directory: {err}"),
                                    ),
                                };
                            }
                        };
                    evaluate_step_3_and_4(&updated_perms, &tool, Some(path))
                }
                ApprovalWaitOutcome::Approved => {
                    // Fallback if a client sends "allow" on OOB; treat conservatively as AllowOnce.
                    evaluate_step_3_and_4(&perms, &tool, Some(path))
                }
            }
        }
        other => other,
    };

    match after_oob {
        PolicyEvaluation::Allow { scope } => PermissionGateOutcome::Proceed(PermissionRecord {
            decision: PermissionPolicyDecision::Allow,
            scope: Some(scope.to_string()),
        }),
        PolicyEvaluation::Deny { reason } => PermissionGateOutcome::Denied {
            rec: PermissionRecord {
                decision: PermissionPolicyDecision::Deny,
                scope: Some("policy_deny".to_string()),
            },
            banner: format_policy_denied(tool_name, &reason),
        },
        PolicyEvaluation::Ask { tool, path, reason } => {
            if ctx.auto_approve {
                return PermissionGateOutcome::Proceed(PermissionRecord {
                    decision: PermissionPolicyDecision::Allow,
                    scope: Some("auto_approve".to_string()),
                });
            }

            before_suspend(bundle);
            let req_id = format!("perm_{call_id}");
            let args_json = serde_json::to_string(input).unwrap_or_else(|_| "{}".to_string());
            let _ = event_tx
                .send(SessionEvent::ApprovalRequired {
                    request_id: req_id.clone(),
                    tool: tool.clone(),
                    path: path.clone(),
                    reason,
                    args_json,
                })
                .await;

            match wait_for_approval_response(cmd_rx, &req_id).await {
                ApprovalWaitOutcome::Cancelled => PermissionGateOutcome::Cancelled,
                ApprovalWaitOutcome::Approved | ApprovalWaitOutcome::AllowOnce => {
                    PermissionGateOutcome::Proceed(PermissionRecord {
                        decision: PermissionPolicyDecision::Allow,
                        scope: Some("user_approved".to_string()),
                    })
                }
                ApprovalWaitOutcome::Denied | ApprovalWaitOutcome::AllowAndAdd => {
                    PermissionGateOutcome::Denied {
                        rec: PermissionRecord {
                            decision: PermissionPolicyDecision::Deny,
                            scope: Some("user_declined".to_string()),
                        },
                        banner: format_user_declined(&tool, path.as_deref()),
                    }
                }
            }
        }
        PolicyEvaluation::OutOfBounds { .. } => {
            unreachable!("OutOfBounds already handled in Step 2")
        }
    }
}

fn update_tool_use_metadata(
    bundle: &mut SessionBundle,
    asst_msg_idx: usize,
    call_id: &str,
    permission: Option<PermissionRecord>,
    subagent_session_id: Option<String>,
) {
    let Some(msg) = bundle.messages.get_mut(asst_msg_idx) else {
        return;
    };
    for block in &mut msg.content {
        if let ContentBlock::ToolUse {
            id,
            permission: perm_slot,
            subagent_session_id: sub_slot,
            ..
        } = block
            && id == call_id
        {
            if let Some(rec) = permission {
                *perm_slot = Some(rec);
            }
            if let Some(sub_id) = subagent_session_id {
                *sub_slot = Some(sub_id);
            }
            break;
        }
    }
}

async fn execute_single_non_interactive(
    dispatcher: &mut ToolDispatcher,
    bundle: &mut SessionBundle,
    ctx: &ToolBatchContext<'_>,
    tool_name: &str,
    input: &Value,
) -> crate::tools::dispatcher::ToolExecutionOutcome {
    if bundle.mode == SessionMode::Research {
        let started = Instant::now();
        match tool_name {
            "web_search" => {
                let args = match web_search::args::parse_args(input) {
                    Ok(parsed) => parsed,
                    Err((what, fix)) => {
                        return crate::tools::dispatcher::ToolExecutionOutcome {
                            content: format_tool_error(
                                "Invalid Arguments",
                                "web_search",
                                &what,
                                "Arguments were checked before running web_search (no request sent).",
                                &fix,
                            ),
                            is_error: true,
                            duration_ms: started.elapsed().as_millis() as u64,
                            file_outcomes: Vec::new(),
                            assigned_source_indices: None,
                            media_refs: Vec::new(),
                        };
                    }
                };

                match web_search::executor::execute(dispatcher.http().client(), &args).await {
                    Ok(items) => {
                        let sources = bundle.sources.get_or_insert_with(Vec::new);
                        let (indexed_items, assigned_indices) =
                            citations::register_search_results(sources, &items);
                        let indexed_refs: Vec<(usize, &web_search::output::SearchResultItem)> =
                            indexed_items
                                .iter()
                                .map(|(idx, item)| (*idx as usize, item))
                                .collect();
                        let content =
                            web_search::output::format_search_results(&args.query, &indexed_refs);
                        crate::tools::dispatcher::ToolExecutionOutcome {
                            content,
                            is_error: false,
                            duration_ms: started.elapsed().as_millis() as u64,
                            file_outcomes: Vec::new(),
                            assigned_source_indices: (!assigned_indices.is_empty())
                                .then_some(assigned_indices),
                            media_refs: Vec::new(),
                        }
                    }
                    Err(err) => crate::tools::dispatcher::ToolExecutionOutcome {
                        content: err.to_banner(),
                        is_error: true,
                        duration_ms: started.elapsed().as_millis() as u64,
                        file_outcomes: Vec::new(),
                        assigned_source_indices: None,
                        media_refs: Vec::new(),
                    },
                }
            }

            "web_fetch" => {
                let args = match web_fetch::args::parse_args(input) {
                    Ok(parsed) => parsed,
                    Err((what, fix)) => {
                        return crate::tools::dispatcher::ToolExecutionOutcome {
                            content: format_tool_error(
                                "Invalid Arguments",
                                "web_fetch",
                                &what,
                                "Arguments were checked before fetching URL (no network call made).",
                                &fix,
                            ),
                            is_error: true,
                            duration_ms: started.elapsed().as_millis() as u64,
                            file_outcomes: Vec::new(),
                            assigned_source_indices: None,
                            media_refs: Vec::new(),
                        };
                    }
                };

                match web_fetch::executor::execute(dispatcher.http().client(), &args).await {
                    Ok(page) => {
                        let sources = bundle.sources.get_or_insert_with(Vec::new);
                        let idx = citations::register_fetched_url(
                            sources,
                            &page.final_url,
                            &page.title,
                            &page.snippet,
                        );
                        let content = web_fetch::output::format_fetched_page(Some(idx), &page);
                        crate::tools::dispatcher::ToolExecutionOutcome {
                            content,
                            is_error: false,
                            duration_ms: started.elapsed().as_millis() as u64,
                            file_outcomes: Vec::new(),
                            assigned_source_indices: Some(vec![idx]),
                            media_refs: Vec::new(),
                        }
                    }
                    Err(err) => crate::tools::dispatcher::ToolExecutionOutcome {
                        content: err.to_banner(),
                        is_error: true,
                        duration_ms: started.elapsed().as_millis() as u64,
                        file_outcomes: Vec::new(),
                        assigned_source_indices: None,
                        media_refs: Vec::new(),
                    },
                }
            }

            other => {
                let ws_owned = bundle.workspace_dir.clone();
                dispatcher
                    .dispatch_with_context(
                        bundle.mode,
                        ToolDispatchContext {
                            paths: ctx.store.paths(),
                            locks: ctx.store.locks(),
                            session_dir: ctx.session_dir,
                            workspace_dir: ws_owned.as_deref(),
                            model_cfg: ctx.model_cfg,
                            todos: &mut bundle.todos,
                            #[cfg(not(any(target_os = "android", target_os = "ios")))]
                            browser_host: ctx.browser_host,
                            #[cfg(not(any(target_os = "android", target_os = "ios")))]
                            session_tasks: ctx.session_tasks,
                        },
                        other,
                        input,
                    )
                    .await
            }
        }
    } else {
        let ws_owned = bundle.workspace_dir.clone();
        dispatcher
            .dispatch_with_context(
                bundle.mode,
                ToolDispatchContext {
                    paths: ctx.store.paths(),
                    locks: ctx.store.locks(),
                    session_dir: ctx.session_dir,
                    workspace_dir: ws_owned.as_deref(),
                    model_cfg: ctx.model_cfg,
                    todos: &mut bundle.todos,
                    #[cfg(not(any(target_os = "android", target_os = "ios")))]
                    browser_host: ctx.browser_host,
                    #[cfg(not(any(target_os = "android", target_os = "ios")))]
                    session_tasks: ctx.session_tasks,
                },
                tool_name,
                input,
            )
            .await
    }
}
