//! Error helpers for `edit_file`.

use crate::tools::dispatcher::format_tool_error;

/// Formats a 3-part recovery error for `edit_file`.
#[must_use]
pub fn format_edit_error(what_failed: &str, context: &str, how_to_fix: &str) -> String {
    format_tool_error("Edit Failed", "edit_file", what_failed, context, how_to_fix)
}
