//! Error definitions for `read_files`.

use crate::tools::dispatcher::format_tool_error;

/// Formats a standalone 3-part error banner when all requested paths fail or arguments fail.
#[must_use]
pub fn format_read_error(what_failed: &str, context: &str, how_to_fix: &str) -> String {
    format_tool_error(
        "Read Failed",
        "read_files",
        what_failed,
        context,
        how_to_fix,
    )
}
