//! Error helpers for `run_command`.

use crate::tools::dispatcher::format_tool_error;

/// Formats a 3-part recovery error for `run_command`.
#[must_use]
pub fn format_command_error(
    category: &str,
    what_failed: &str,
    context: &str,
    how_to_fix: &str,
) -> String {
    format_tool_error(category, "run_command", what_failed, context, how_to_fix)
}
