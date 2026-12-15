//! Error helpers for `write_file`.

use crate::tools::dispatcher::format_tool_error;

/// Formats a 3-part recovery error for `write_file`.
#[must_use]
pub fn format_write_error(what_failed: &str, context: &str, how_to_fix: &str) -> String {
    format_tool_error(
        "Write Failed",
        "write_file",
        what_failed,
        context,
        how_to_fix,
    )
}
