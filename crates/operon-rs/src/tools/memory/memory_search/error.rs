//! Error helpers for `memory_search`.

use crate::tools::dispatcher::format_tool_error;

/// Formats a 3-part recovery error for `memory_search`.
#[must_use]
pub fn format_memory_search_error(what_failed: &str, context: &str, how_to_fix: &str) -> String {
    format_tool_error(
        "Memory Search Failed",
        "memory_search",
        what_failed,
        context,
        how_to_fix,
    )
}
