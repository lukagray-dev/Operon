//! Error helpers for `subagent`.

use crate::tools::dispatcher::format_tool_error;

/// Formats a 3-part recovery error for `subagent`.
#[must_use]
pub fn format_subagent_error(what_failed: &str, context: &str, how_to_fix: &str) -> String {
    format_tool_error(
        "Subagent Failed",
        "subagent",
        what_failed,
        context,
        how_to_fix,
    )
}
