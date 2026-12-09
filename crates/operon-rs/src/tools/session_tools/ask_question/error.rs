//! Structured 3-part error formatting for `ask_question`.

use crate::tools::dispatcher::format_tool_error;

/// Formats an argument validation error for `ask_question`.
#[must_use]
pub fn invalid_args_banner(what_failed: &str, how_to_fix: &str) -> String {
    format_tool_error(
        "Invalid Arguments",
        "ask_question",
        what_failed,
        "Prompt was not displayed to the user.",
        how_to_fix,
    )
}
