//! Bridges `SessionRunner` tool calls to `tools::dispatcher`, `session::runner::citations`,
//! and interactive `ask_question` turn suspension.
//!
//! What this file does:
//! - Executes `ToolUse` blocks produced by an assistant response.
//! - Handles `ask_question` suspension (`SessionEvent::AskQuestion` -> `SessionCommand::AskResponse`).
//! - Registers `web_search` and `web_fetch` URLs into `bundle.sources` when running in
//!   `SessionMode::Research` so citations `[1]`, `[2]`, ... stay consistent across turns.
//! - Emits `SessionEvent::ToolCallResult` and constructs `ContentBlock::ToolResult` blocks.

use std::time::Instant;

use serde_json::Value;
use tokio::sync::mpsc;

use crate::config::schema::SessionMode;
use crate::context::types::{ContentBlock, SessionBundle};
use crate::events::{SessionCommand, SessionEvent};
use crate::tools::dispatcher::{ToolDispatcher, format_tool_error};
use crate::tools::session_tools::ask_question;
use crate::tools::web::{web_fetch, web_search};

use super::citations;
use super::commands::{AskWaitOutcome, poll_cancelled, wait_for_ask_response};

/// Result of executing all `ToolUse` blocks for one assistant turn.
#[derive(Debug, Clone)]
pub enum ToolBatchOutcome {
    /// All tool calls completed (including any `ask_question` answers) with results ready.
    Completed(Vec<ContentBlock>),
    /// User cancelled the session turn during or between tool executions.
    Cancelled,
}

/// Executes `tool_uses` sequentially, emitting streaming `SessionEvent`s and updating
/// `bundle.sources` in Research mode.
///
/// `before_suspend` is invoked right before suspending on `ask_question` so `loop_impl`
/// can pause/stop the active `WorkSpan` ticker while awaiting user input.
pub async fn execute_tool_batch<F>(
    dispatcher: &ToolDispatcher,
    bundle: &mut SessionBundle,
    tool_uses: &[(String, String, Value)],
    event_tx: &mpsc::Sender<SessionEvent>,
    cmd_rx: &mut mpsc::Receiver<SessionCommand>,
    mut before_suspend: F,
) -> ToolBatchOutcome
where
    F: FnMut(&mut SessionBundle),
{
    let mut results = Vec::with_capacity(tool_uses.len());

    for (call_id, name, input) in tool_uses {
        if poll_cancelled(cmd_rx) {
            return ToolBatchOutcome::Cancelled;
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
                            subagent_session_id: None,
                        })
                        .await;

                    match wait_for_ask_response(cmd_rx, call_id).await {
                        AskWaitOutcome::Cancelled => return ToolBatchOutcome::Cancelled,
                        AskWaitOutcome::Answered(answer) => {
                            let content =
                                ask_question::executor::format_resumed_answer(&args, &answer);
                            results.push(ContentBlock::ToolResult {
                                tool_use_id: call_id.clone(),
                                name: name.clone(),
                                content,
                                is_error: false,
                                duration_ms: Some(started.elapsed().as_millis() as u64),
                                assigned_source_indices: None,
                            });
                        }
                    }
                }
            }
            continue;
        }

        let outcome = execute_single_non_interactive(dispatcher, bundle, name, input).await;

        let _ = event_tx
            .send(SessionEvent::ToolCallResult {
                call_id: call_id.clone(),
                name: name.clone(),
                is_error: outcome.is_error,
                content: outcome.content.clone(),
                duration_ms: Some(outcome.duration_ms),
                assigned_source_indices: outcome.assigned_source_indices.clone(),
            })
            .await;

        results.push(ContentBlock::ToolResult {
            tool_use_id: call_id.clone(),
            name: name.clone(),
            content: outcome.content,
            is_error: outcome.is_error,
            duration_ms: Some(outcome.duration_ms),
            assigned_source_indices: outcome.assigned_source_indices,
        });
    }

    ToolBatchOutcome::Completed(results)
}

async fn execute_single_non_interactive(
    dispatcher: &ToolDispatcher,
    bundle: &mut SessionBundle,
    tool_name: &str,
    input: &Value,
) -> crate::tools::dispatcher::ToolExecutionOutcome {
    if bundle.mode != SessionMode::Research {
        return dispatcher.dispatch(bundle.mode, tool_name, input).await;
    }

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
                        assigned_source_indices: None,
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
                        assigned_source_indices: (!assigned_indices.is_empty())
                            .then_some(assigned_indices),
                    }
                }
                Err(err) => crate::tools::dispatcher::ToolExecutionOutcome {
                    content: err.to_banner(),
                    is_error: true,
                    duration_ms: started.elapsed().as_millis() as u64,
                    assigned_source_indices: None,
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
                        assigned_source_indices: None,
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
                        assigned_source_indices: Some(vec![idx]),
                    }
                }
                Err(err) => crate::tools::dispatcher::ToolExecutionOutcome {
                    content: err.to_banner(),
                    is_error: true,
                    duration_ms: started.elapsed().as_millis() as u64,
                    assigned_source_indices: None,
                },
            }
        }

        other => dispatcher.dispatch(bundle.mode, other, input).await,
    }
}
