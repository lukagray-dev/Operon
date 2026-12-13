//! Error helpers for `memory_delete`.

use crate::tools::dispatcher::format_tool_error;

/// Formats a 3-part recovery error for `memory_delete`.
#[must_use]
pub fn format_memory_delete_error(
    category: &str,
    what_failed: &str,
    context: &str,
    how_to_fix: &str,
) -> String {
    format_tool_error(category, "memory_delete", what_failed, context, how_to_fix)
}
