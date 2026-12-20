//! Error formatting helpers for `manage_task`.

use crate::tools::dispatcher::format_tool_error;

/// Formats a 3-part recovery error for `manage_task`.
#[must_use]
pub fn format_manage_task_error(
    category: &str,
    what_failed: &str,
    context: &str,
    how_to_fix: &str,
) -> String {
    format_tool_error(category, "manage_task", what_failed, context, how_to_fix)
}
