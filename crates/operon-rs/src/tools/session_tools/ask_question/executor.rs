//! Execution helper for `ask_question` formatting and validation.
//!
//! Actual turn suspension and `SessionCommand::AskResponse` awaiting happen in
//! `session::runner::tool_dispatch` so `tools/` stays decoupled from runner channels.

use serde_json::Value;

use super::args::{AskQuestionArgs, parse_args};
use super::error::invalid_args_banner;
use super::output::format_user_answer;

/// Validates `ask_question` arguments, returning either parsed [`AskQuestionArgs`]
/// or a ready-to-emit 3-part error banner.
pub fn validate_request(input: &Value) -> std::result::Result<AskQuestionArgs, String> {
    parse_args(input).map_err(|(what, fix)| invalid_args_banner(&what, &fix))
}

/// Formats the resumed answer once `SessionCommand::AskResponse` arrives.
#[must_use]
pub fn format_resumed_answer(args: &AskQuestionArgs, answer: &str) -> String {
    format_user_answer(&args.question, answer)
}
