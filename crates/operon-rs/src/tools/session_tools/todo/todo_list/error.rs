//! Error helpers for `todo_list`.

use crate::tools::dispatcher::format_tool_error;

/// Formats a 3-part recovery error for `todo_list`.
#[must_use]
pub fn format_todo_list_error(what_failed: &str, context: &str, how_to_fix: &str) -> String {
    format_tool_error(
        "Todo List Failed",
        "todo_list",
        what_failed,
        context,
        how_to_fix,
    )
}
