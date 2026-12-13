//! JSON Schema and argument validation for `todo_update`.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::context::types::TodoStatus;
use crate::tools::session_tools::todo::store::TodoUpdateEntry;
use crate::tools::shared::parse_required_json_array;

/// Validated arguments for `todo_update`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TodoUpdateArgs {
    /// Non-empty batch of todo updates.
    pub updates: Vec<TodoUpdateEntry>,
}

#[derive(Debug, Deserialize)]
struct RawTodoUpdateArgs {
    updates: Option<Value>,
}

/// LLM-facing description (`docs/TOOLS-AND-RESEARCH.md` §3.6.2).
#[must_use]
pub fn tool_description() -> &'static str {
    "Update the `status` (`\"pending\"`, `\"in_progress\"`, or `\"completed\"`) and/or `content` of one or multiple existing todo items in a single call. Prefer batching multiple status transitions (e.g., marking `todo_01` `\"completed\"` and `todo_02` `\"in_progress\"` simultaneously) in one `updates` array."
}

/// Cross-provider JSON Schema for `todo_update` (zero `oneOf` or `default`).
#[must_use]
pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "updates": {
                "type": "array",
                "minItems": 1,
                "items": {
                    "type": "object",
                    "properties": {
                        "id": { "type": "string", "description": "Todo ID (e.g., 'todo_01')." },
                        "status": {
                            "type": "string",
                            "enum": ["pending", "in_progress", "completed"]
                        },
                        "content": { "type": "string", "description": "Optional updated task description." }
                    },
                    "required": ["id"]
                }
            }
        },
        "required": ["updates"]
    })
}

/// Validates raw JSON arguments into [`TodoUpdateArgs`].
pub fn parse_args(input: &Value) -> std::result::Result<TodoUpdateArgs, (String, String)> {
    const EXAMPLE: &str = r#"Example: {"updates": [{"id": "todo_01", "status": "completed"}, {"id": "todo_02", "status": "in_progress"}]}"#;

    if !input.is_object() {
        return Err((
            "Tool input must be a JSON object with an 'updates' array.".to_string(),
            EXAMPLE.to_string(),
        ));
    }

    let raw: RawTodoUpdateArgs = serde_json::from_value(input.clone()).map_err(|err| {
        (
            format!("Failed to parse 'todo_update' arguments: {err}"),
            EXAMPLE.to_string(),
        )
    })?;

    let arr = parse_required_json_array(
        raw.updates.as_ref(),
        "updates",
        "Field 'updates' must contain at least 1 update entry.",
        "Field 'updates' must be an array.",
    )
    .map_err(|msg| (msg, EXAMPLE.to_string()))?;

    let mut updates = Vec::with_capacity(arr.len());
    for (idx, item) in arr.into_iter().enumerate() {
        let Some(obj) = item.as_object() else {
            return Err((
                format!("updates[{idx}] must be an object with 'id'."),
                EXAMPLE.to_string(),
            ));
        };
        let id = match obj.get("id").and_then(Value::as_str).map(str::trim) {
            Some(s) if !s.is_empty() => s.to_string(),
            _ => {
                return Err((
                    format!("updates[{idx}].id must be a non-empty todo ID (e.g. 'todo_01')."),
                    EXAMPLE.to_string(),
                ));
            }
        };

        let status = match obj.get("status") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => match s.trim() {
                "pending" => Some(TodoStatus::Pending),
                "in_progress" => Some(TodoStatus::InProgress),
                "completed" => Some(TodoStatus::Completed),
                other => {
                    return Err((
                        format!(
                            "Invalid updates[{idx}].status '{other}': expected 'pending', 'in_progress', or 'completed'."
                        ),
                        EXAMPLE.to_string(),
                    ));
                }
            },
            Some(_) => {
                return Err((
                    format!("updates[{idx}].status must be a string."),
                    EXAMPLE.to_string(),
                ));
            }
        };

        let content = match obj.get("content") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => {
                let trimmed = s.trim();
                if trimmed.is_empty() {
                    return Err((
                        format!("updates[{idx}].content must not be empty when provided."),
                        EXAMPLE.to_string(),
                    ));
                }
                Some(trimmed.to_string())
            }
            Some(_) => {
                return Err((
                    format!("updates[{idx}].content must be a string."),
                    EXAMPLE.to_string(),
                ));
            }
        };

        if status.is_none() && content.is_none() {
            return Err((
                format!("updates[{idx}] must specify 'status' and/or 'content'."),
                EXAMPLE.to_string(),
            ));
        }

        updates.push(TodoUpdateEntry {
            id,
            status,
            content,
        });
    }

    Ok(TodoUpdateArgs { updates })
}
