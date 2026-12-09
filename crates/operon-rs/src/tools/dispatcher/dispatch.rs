//! Pre-execution JSON argument validation, bounded execution, timing (`duration_ms`),
//! and universal 3-part raw-text error formatting.
//!
//! What this file does:
//! - Formats every tool failure (`is_error: true`) using the 3-part self-correcting
//!   recovery banner (`What failed` / `Context` / `How to fix`).
//! - Validates raw JSON tool arguments against Rust typed structs before execution so
//!   malformed inputs never crash or leak raw `serde_json` parse errors to the model.
//! - Routes non-interactive tool calls (`web_search`, `web_fetch`) and tracks execution
//!   wall-clock time (`duration_ms`).

use std::time::Instant;

use serde_json::Value;

use crate::config::schema::SessionMode;
use crate::providers::ProviderHttpClient;
use crate::tools::web::{web_fetch, web_search};

use super::ledger::ReadLedger;

/// Raw-text outcome returned from executing a single tool invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolExecutionOutcome {
    /// Pure raw-text tool output (never serialized JSON).
    pub content: String,
    /// Whether the tool failed and returned an error banner.
    pub is_error: bool,
    /// Measured execution duration in milliseconds.
    pub duration_ms: u64,
    /// Optional `[n]` source indices assigned in AI Research mode.
    pub assigned_source_indices: Option<Vec<u32>>,
}

/// Formats a tool failure into Operon's canonical 3-part self-correcting error banner
/// (`docs/TOOLS-AND-RESEARCH.md` §1.3).
#[must_use]
pub fn format_tool_error(
    category: &str,
    tool_name: &str,
    what_failed: &str,
    context: &str,
    how_to_fix: &str,
) -> String {
    format!(
        "=== ERROR: {category} ({tool_name}) ===\nWhat failed: {what_failed}\nContext: {context}\nHow to fix: {how_to_fix}"
    )
}

/// Stateful per-session tool dispatcher owning the HTTP client and [`ReadLedger`].
#[derive(Debug, Clone)]
pub struct ToolDispatcher {
    http: ProviderHttpClient,
    ledger: ReadLedger,
}

impl ToolDispatcher {
    /// Creates a new [`ToolDispatcher`] backed by a pooled [`ProviderHttpClient`].
    #[must_use]
    pub fn new(http: ProviderHttpClient) -> Self {
        Self {
            http,
            ledger: ReadLedger::new(),
        }
    }

    /// Returns a shared reference to the underlying [`ProviderHttpClient`].
    #[must_use]
    pub fn http(&self) -> &ProviderHttpClient {
        &self.http
    }

    /// Returns a mutable reference to the active-window [`ReadLedger`].
    pub fn ledger_mut(&mut self) -> &mut ReadLedger {
        &mut self.ledger
    }

    /// Returns a read-only reference to the active-window [`ReadLedger`].
    #[must_use]
    pub fn ledger(&self) -> &ReadLedger {
        &self.ledger
    }

    /// Executes `tool_name` with raw `input` JSON after mode & argument validation.
    ///
    /// Note: Interactive suspension tools such as `ask_question` are intercepted by
    /// `session::runner::tool_dispatch` so they can suspend/resume via `SessionCommand`.
    pub async fn dispatch(
        &self,
        mode: SessionMode,
        tool_name: &str,
        input: &Value,
    ) -> ToolExecutionOutcome {
        let started = Instant::now();

        if !is_tool_permitted_for_mode(mode, tool_name) {
            let content = format_tool_error(
                "Policy Denied",
                tool_name,
                format!("Tool '{tool_name}' is not available in {:?} mode.", mode).as_str(),
                "Only permitted tools listed in initial_snapshot.loaded_tools may be called.",
                "Use one of the loaded tools or ask the user via `ask_question`.",
            );
            return ToolExecutionOutcome {
                content,
                is_error: true,
                duration_ms: elapsed_ms(started),
                assigned_source_indices: None,
            };
        }

        match tool_name {
            "web_search" => {
                let args = match web_search::args::parse_args(input) {
                    Ok(parsed) => parsed,
                    Err((what, fix)) => {
                        return ToolExecutionOutcome {
                            content: format_tool_error(
                                "Invalid Arguments",
                                "web_search",
                                &what,
                                "Arguments were checked before running web_search (no request sent).",
                                &fix,
                            ),
                            is_error: true,
                            duration_ms: elapsed_ms(started),
                            assigned_source_indices: None,
                        };
                    }
                };
                match web_search::executor::execute(self.http.client(), &args).await {
                    Ok(items) => {
                        let indexed: Vec<(usize, &web_search::output::SearchResultItem)> = items
                            .iter()
                            .enumerate()
                            .map(|(i, item)| (i + 1, item))
                            .collect();
                        ToolExecutionOutcome {
                            content: web_search::output::format_search_results(
                                &args.query,
                                &indexed,
                            ),
                            is_error: false,
                            duration_ms: elapsed_ms(started),
                            assigned_source_indices: None,
                        }
                    }
                    Err(err) => ToolExecutionOutcome {
                        content: err.to_banner(),
                        is_error: true,
                        duration_ms: elapsed_ms(started),
                        assigned_source_indices: None,
                    },
                }
            }

            "web_fetch" => {
                let args = match web_fetch::args::parse_args(input) {
                    Ok(parsed) => parsed,
                    Err((what, fix)) => {
                        return ToolExecutionOutcome {
                            content: format_tool_error(
                                "Invalid Arguments",
                                "web_fetch",
                                &what,
                                "Arguments were checked before fetching URL (no network call made).",
                                &fix,
                            ),
                            is_error: true,
                            duration_ms: elapsed_ms(started),
                            assigned_source_indices: None,
                        };
                    }
                };
                match web_fetch::executor::execute(self.http.client(), &args).await {
                    Ok(page) => ToolExecutionOutcome {
                        content: web_fetch::output::format_fetched_page(None, &page),
                        is_error: false,
                        duration_ms: elapsed_ms(started),
                        assigned_source_indices: None,
                    },
                    Err(err) => ToolExecutionOutcome {
                        content: err.to_banner(),
                        is_error: true,
                        duration_ms: elapsed_ms(started),
                        assigned_source_indices: None,
                    },
                }
            }

            unknown => ToolExecutionOutcome {
                content: format_tool_error(
                    "Unknown Tool",
                    unknown,
                    &format!("Tool '{unknown}' is not registered in this phase."),
                    "No tool action was executed.",
                    "Call only tools declared in `loaded_tools` (`web_search`, `web_fetch`, `ask_question`).",
                ),
                is_error: true,
                duration_ms: elapsed_ms(started),
                assigned_source_indices: None,
            },
        }
    }
}

fn is_tool_permitted_for_mode(mode: SessionMode, tool_name: &str) -> bool {
    match mode {
        SessionMode::Research => matches!(tool_name, "web_search" | "web_fetch" | "ask_question"),
        SessionMode::Work => tool_name == "ask_question",
    }
}

fn elapsed_ms(started: Instant) -> u64 {
    started.elapsed().as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn rejects_invalid_args_and_disallowed_mode_tools_with_3_part_error_banner() {
        let dispatcher = ToolDispatcher::new(ProviderHttpClient::new());

        let bad_search = dispatcher
            .dispatch(
                SessionMode::Research,
                "web_search",
                &json!({ "query": "   ", "max_results": 99 }),
            )
            .await;
        assert!(bad_search.is_error);
        assert!(bad_search.content.contains("=== ERROR: Invalid Arguments (web_search) ==="));
        assert!(bad_search.content.contains("What failed:"));
        assert!(bad_search.content.contains("Context:"));
        assert!(bad_search.content.contains("How to fix:"));

        // In Phase 4, Work mode only permits `ask_question`.
        let work_blocked = dispatcher
            .dispatch(
                SessionMode::Work,
                "web_search",
                &json!({ "query": "rust async" }),
            )
            .await;
        assert!(work_blocked.is_error);
        assert!(work_blocked.content.contains("=== ERROR: Policy Denied (web_search) ==="));
    }
}
