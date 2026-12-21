//! JSON Schema and argument validation for `manage_task`.

use serde::Deserialize;
use serde_json::{Value, json};

/// Supported `manage_task` operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManageTaskAction {
    /// List active and recent background tasks in the current session.
    List,
    /// Inspect current status and captured output of one task.
    Status,
    /// Send UTF-8 input to a running task's stdin.
    SendInput,
    /// Terminate a running task's full process tree.
    Kill,
}

impl ManageTaskAction {
    /// Canonical snake_case action name.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::List => "list",
            Self::Status => "status",
            Self::SendInput => "send_input",
            Self::Kill => "kill",
        }
    }
}

/// Validated arguments for `manage_task`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManageTaskArgs {
    /// Requested action (`list`, `status`, `send_input`, `kill`).
    pub action: ManageTaskAction,
    /// Target task identifier (required except for `list`).
    pub task_id: Option<String>,
    /// UTF-8 stdin payload (required for `send_input`).
    pub input: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawManageTaskArgs {
    action: Option<Value>,
    task_id: Option<Value>,
    input: Option<Value>,
}

/// LLM-facing tool description.
#[must_use]
pub fn tool_description() -> &'static str {
    "Manage background shell tasks started by `run_command` (with `wait_ms` or `is_daemon: true`) in the current session. Actions: `list` (show running and recent tasks), `status` (show live stdout/stderr snapshot and exit status), `send_input` (write UTF-8 text to a running task's stdin), and `kill` (terminate a running task's process tree)."
}

/// Cross-provider JSON Schema for `manage_task` (zero `oneOf` or `default`).
#[must_use]
pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "action": {
                "type": "string",
                "enum": ["list", "status", "send_input", "kill"],
                "description": "Operation to perform on session background tasks."
            },
            "task_id": {
                "type": "string",
                "description": "Task identifier returned by `run_command` (required for `status`, `send_input`, and `kill`)."
            },
            "input": {
                "type": "string",
                "description": "Text to write to stdin (required for `send_input`; include trailing newline if needed)."
            }
        },
        "required": ["action"]
    })
}

/// Validates raw JSON arguments into [`ManageTaskArgs`].
pub fn parse_args(input: &Value) -> std::result::Result<ManageTaskArgs, (String, String)> {
    const EXAMPLE: &str = r#"Example: {"action": "status", "task_id": "task_01ab23cd"}"#;

    if !input.is_object() {
        return Err((
            "Tool input must be a JSON object with an 'action' field.".to_string(),
            EXAMPLE.to_string(),
        ));
    }

    let raw: RawManageTaskArgs = serde_json::from_value(input.clone()).map_err(|err| {
        (
            format!("Failed to parse 'manage_task' arguments: {err}"),
            EXAMPLE.to_string(),
        )
    })?;

    let action = match raw.action {
        Some(Value::String(s)) => match s.trim() {
            "list" => ManageTaskAction::List,
            "status" => ManageTaskAction::Status,
            "send_input" => ManageTaskAction::SendInput,
            "kill" => ManageTaskAction::Kill,
            other => {
                return Err((
                    format!(
                        "Unsupported action '{other}'. Expected 'list', 'status', 'send_input', or 'kill'."
                    ),
                    EXAMPLE.to_string(),
                ));
            }
        },
        _ => {
            return Err((
                "Missing or invalid required field 'action'.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
    };

    let task_id = match raw.task_id {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        Some(_) => {
            return Err((
                "Field 'task_id' must be a string.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
    };

    if action != ManageTaskAction::List && task_id.is_none() {
        return Err((
            format!(
                "Action '{}' requires a non-empty 'task_id'.",
                action.as_str()
            ),
            EXAMPLE.to_string(),
        ));
    }

    let stdin_input = match raw.input {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s),
        Some(_) => {
            return Err((
                "Field 'input' must be a string.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
    };

    if action == ManageTaskAction::SendInput && stdin_input.is_none() {
        return Err((
            "Action 'send_input' requires a string 'input' field.".to_string(),
            r#"Example: {"action": "send_input", "task_id": "task_01ab23cd", "input": "y\n"}"#
                .to_string(),
        ));
    }

    Ok(ManageTaskArgs {
        action,
        task_id,
        input: stdin_input,
    })
}
