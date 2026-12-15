//! Error helpers for `todo_update`.

use crate::tools::dispatcher::format_tool_error;

/// Formats a 3-part recovery error for `todo_update`.
#[must_use]
pub fn format_todo_update_error(what_failed: &str, context: &str, how_to_fix: &str) -> String {
    format_tool_error(
        "Todo Update Failed",
        "todo_update",
        what_failed,
        context,
        how_to_fix,
    )
}
