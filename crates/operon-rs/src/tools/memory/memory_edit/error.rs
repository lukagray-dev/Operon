//! Error helpers for `memory_edit`.

use crate::tools::dispatcher::format_tool_error;

/// Formats a 3-part recovery error for `memory_edit`.
#[must_use]
pub fn format_memory_edit_error(what_failed: &str, context: &str, how_to_fix: &str) -> String {
    format_tool_error(
        "Memory Edit Failed",
        "memory_edit",
        what_failed,
        context,
        how_to_fix,
    )
}
