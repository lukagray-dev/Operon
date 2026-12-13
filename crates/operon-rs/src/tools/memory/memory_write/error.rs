//! Error helpers for `memory_write`.

use crate::tools::dispatcher::format_tool_error;

/// Formats a 3-part recovery error for `memory_write`.
#[must_use]
pub fn format_memory_write_error(what_failed: &str, context: &str, how_to_fix: &str) -> String {
    format_tool_error(
        "Memory Write Failed",
        "memory_write",
        what_failed,
        context,
        how_to_fix,
    )
}
