//! Error helpers for `todo_create`.

use crate::tools::dispatcher::format_tool_error;

/// Formats a 3-part recovery error for `todo_create`.
#[must_use]
pub fn format_todo_create_error(what_failed: &str, context: &str, how_to_fix: &str) -> String {
    format_tool_error(
        "Todo Create Failed",
        "todo_create",
        what_failed,
        context,
        how_to_fix,
    )
}
