//! Error helpers for `memory_read`.

use crate::tools::dispatcher::format_tool_error;

/// Formats a 3-part recovery error for `memory_read`.
#[must_use]
pub fn format_memory_read_error(what_failed: &str, context: &str, how_to_fix: &str) -> String {
    format_tool_error(
        "Memory Read Failed",
        "memory_read",
        what_failed,
        context,
        how_to_fix,
    )
}
