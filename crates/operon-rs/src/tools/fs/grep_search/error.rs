//! Error helpers for `grep_search`.

use crate::tools::dispatcher::format_tool_error;

/// Formats a 3-part recovery error for `grep_search`.
#[must_use]
pub fn format_grep_error(
    category: &str,
    tool_name: &str,
    what_failed: &str,
    context: &str,
    how_to_fix: &str,
) -> String {
    format_tool_error(category, tool_name, what_failed, context, how_to_fix)
}
