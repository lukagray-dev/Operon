//! Error helpers for `list_dir`.

use crate::tools::dispatcher::format_tool_error;

/// Formats a 3-part recovery error for `list_dir`.
#[must_use]
pub fn format_list_error(what_failed: &str, context: &str, how_to_fix: &str) -> String {
    format_tool_error(
        "List Directory Failed",
        "list_dir",
        what_failed,
        context,
        how_to_fix,
    )
}
