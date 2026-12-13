//! JSON Schema and argument validation for `run_command`.

use serde::Deserialize;
use serde_json::{Value, json};

/// Default subprocess timeout in seconds.
pub const DEFAULT_COMMAND_TIMEOUT_SECS: u64 = 30;
/// Minimum allowed timeout in seconds.
pub const MIN_COMMAND_TIMEOUT_SECS: u64 = 1;
/// Maximum allowed timeout in seconds.
pub const MAX_COMMAND_TIMEOUT_SECS: u64 = 300;

/// Validated arguments for `run_command`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunCommandArgs {
    /// Non-empty shell command string.
    pub command: String,
    /// Timeout in seconds (`1..=300`, default `30`).
    pub timeout_secs: u64,
}

#[derive(Debug, Deserialize)]
struct RawRunCommandArgs {
    command: Option<Value>,
    timeout_secs: Option<Value>,
}

/// LLM-facing tool description (`docs/TOOLS-AND-RESEARCH.md` §3.1).
#[must_use]
pub fn tool_description() -> &'static str {
    "Execute a non-interactive shell command in a stateless subprocess (runs in `workspace_dir` if set, otherwise `~/.operon/workspace`). Returns exit code, duration, and merged `stdout` + `stderr` capped at 10,000 characters. Use this for running builds, tests, git commands, linters, or deleting files (`rm` / `del`) since there is no dedicated file-deletion tool. Chain dependent commands with `&&` in a single call where appropriate instead of making many tiny sequential calls."
}

/// Cross-provider JSON Schema for `run_command` (zero `oneOf` or `default`).
#[must_use]
pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "command": {
                "type": "string",
                "description": "Shell command to execute (runs via `sh -c` on Unix or `cmd /C` on Windows)."
            },
            "timeout_secs": {
                "type": "integer",
                "minimum": 1,
                "maximum": 300,
                "description": "Optional timeout in seconds (defaults to 30s if omitted, maximum 300s)."
            }
        },
        "required": ["command"]
    })
}

/// Validates raw JSON arguments into [`RunCommandArgs`].
pub fn parse_args(input: &Value) -> std::result::Result<RunCommandArgs, (String, String)> {
    const EXAMPLE: &str = r#"Example: {"command": "cargo test --offline", "timeout_secs": 120}"#;

    if !input.is_object() {
        return Err((
            "Tool input must be a JSON object with a 'command' string.".to_string(),
            EXAMPLE.to_string(),
        ));
    }

    let raw: RawRunCommandArgs = serde_json::from_value(input.clone()).map_err(|err| {
        (
            format!("Failed to parse 'run_command' arguments: {err}"),
            EXAMPLE.to_string(),
        )
    })?;

    let command = match raw.command {
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                return Err((
                    "Field 'command' must not be empty.".to_string(),
                    EXAMPLE.to_string(),
                ));
            }
            trimmed.to_string()
        }
        Some(_) => {
            return Err((
                "Field 'command' must be a string.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
        None => {
            return Err((
                "Missing required field 'command'.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
    };

    let timeout_secs = match raw.timeout_secs {
        None | Some(Value::Null) => DEFAULT_COMMAND_TIMEOUT_SECS,
        Some(Value::Number(n)) => {
            let Some(val) = n.as_u64() else {
                return Err((
                    format!(
                        "Field 'timeout_secs' must be an integer between {MIN_COMMAND_TIMEOUT_SECS} and {MAX_COMMAND_TIMEOUT_SECS}."
                    ),
                    EXAMPLE.to_string(),
                ));
            };
            if !(MIN_COMMAND_TIMEOUT_SECS..=MAX_COMMAND_TIMEOUT_SECS).contains(&val) {
                return Err((
                    format!(
                        "Field 'timeout_secs' out of range: got {val}, expected {MIN_COMMAND_TIMEOUT_SECS}..={MAX_COMMAND_TIMEOUT_SECS}."
                    ),
                    EXAMPLE.to_string(),
                ));
            }
            val
        }
        Some(_) => {
            return Err((
                format!(
                    "Field 'timeout_secs' must be an integer between {MIN_COMMAND_TIMEOUT_SECS} and {MAX_COMMAND_TIMEOUT_SECS}."
                ),
                EXAMPLE.to_string(),
            ));
        }
    };

    Ok(RunCommandArgs {
        command,
        timeout_secs,
    })
}
