//! Error helpers for `create_plan`.

use crate::tools::dispatcher::format_tool_error;

/// Formats a 3-part recovery error for `create_plan`.
#[must_use]
pub fn format_create_plan_error(what_failed: &str, context: &str, how_to_fix: &str) -> String {
    format_tool_error(
        "Create Plan Failed",
        "create_plan",
        what_failed,
        context,
        how_to_fix,
    )
}
