//! Adapt outbound MCP operations to the session runner's tool result contract.

use std::time::Instant;

use serde_json::Value;

use crate::config::ConfigStore;
use crate::tools::dispatcher::{ToolExecutionOutcome, format_tool_error};

use crate::tools::session_tools::mcp::{TurnMcp, list_mcp};

pub(crate) fn handles(name: &str) -> bool {
    matches!(name, "list_mcp" | "load_mcp_tools") || name.starts_with("mcp__")
}

pub(crate) async fn execute(
    state: &mut TurnMcp,
    store: &ConfigStore,
    name: &str,
    input: &Value,
) -> ToolExecutionOutcome {
    let started = Instant::now();
    let result = match name {
        "list_mcp" => list_mcp::execute(store, input)
            .await
            .map(|text| (text, false)),
        "load_mcp_tools" => state.execute(store, input).await.map(|text| (text, false)),
        _ => state.call(store, name, input).await,
    };
    let (content, is_error) = result.unwrap_or_else(|error| {
        (
            format_tool_error(
                "MCP",
                name,
                &error,
                "MCP tools are loaded for the active Work session.",
                "Check the server ID and Connector Settings, then retry if appropriate.",
            ),
            true,
        )
    });
    ToolExecutionOutcome {
        content,
        is_error,
        duration_ms: started.elapsed().as_millis() as u64,
        file_outcomes: Vec::new(),
        assigned_source_indices: None,
        media_refs: Vec::new(),
    }
}
