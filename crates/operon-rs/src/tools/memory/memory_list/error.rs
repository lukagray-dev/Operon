//! Error helpers for `memory_list`.

use crate::tools::dispatcher::format_tool_error;

/// Formats a 3-part recovery error for `memory_list`.
#[must_use]
pub fn format_memory_list_error(what_failed: &str, context: &str, how_to_fix: &str) -> String {
    format_tool_error(
        "Memory List Failed",
        "memory_list",
        what_failed,
        context,
        how_to_fix,
    )
}
