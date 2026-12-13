//! Error helpers for `glob_search`.

use crate::tools::dispatcher::format_tool_error;

/// Formats a 3-part recovery error for `glob_search`.
#[must_use]
pub fn format_glob_error(
    category: &str,
    what_failed: &str,
    context: &str,
    how_to_fix: &str,
) -> String {
    format_tool_error(category, "glob_search", what_failed, context, how_to_fix)
}
