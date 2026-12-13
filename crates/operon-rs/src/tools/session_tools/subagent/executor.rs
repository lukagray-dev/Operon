//! Validation & formatting helper for `subagent` (actual child runner lives in `session::runner::subagent`).

use serde_json::Value;

use super::args::{SubagentArgs, parse_args};
use crate::tools::dispatcher::format_tool_error;

/// Validates `subagent` JSON arguments or returns a 3-part `Invalid Arguments` banner.
pub fn validate_request(input: &Value) -> Result<SubagentArgs, String> {
    parse_args(input).map_err(|(what, fix)| {
        format_tool_error(
            "Invalid Arguments",
            "subagent",
            &what,
            "Subagent instructions were validated before spawning a child worker.",
            &fix,
        )
    })
}
