//! Error helpers for `view_media`.

use crate::tools::dispatcher::format_tool_error;

/// Formats a 3-part recovery error for `view_media`.
#[must_use]
pub fn format_view_media_error(
    category: &str,
    what_failed: &str,
    context: &str,
    how_to_fix: &str,
) -> String {
    format_tool_error(category, "view_media", what_failed, context, how_to_fix)
}
