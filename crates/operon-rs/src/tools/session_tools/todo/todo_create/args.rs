//! JSON Schema and argument validation for `todo_create`.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::tools::shared::parse_required_json_array;

/// Validated arguments for `todo_create`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TodoCreateArgs {
    /// Non-empty list of actionable task strings.
    pub items: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct RawTodoCreateArgs {
    items: Option<Value>,
}

/// LLM-facing description (`docs/TOOLS-AND-RESEARCH.md` §3.6.1).
#[must_use]
pub fn tool_description() -> &'static str {
    "Add one or more actionable task items to the current session's persistent todo checklist. Always pass all initial plan steps together in a single `items` array instead of calling `todo_create` once per item. Do NOT call `todo_create` again to revise or update an existing plan—use `todo_update` to change status or wording of existing `todo_XX` items."
}

/// Cross-provider JSON Schema for `todo_create` (zero `oneOf` or `default`).
#[must_use]
pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "items": {
                "type": "array",
                "items": { "type": "string" },
                "minItems": 1,
                "description": "One or more task descriptions to append to the session todo list."
            }
        },
        "required": ["items"]
    })
}

/// Validates raw JSON arguments into [`TodoCreateArgs`].
pub fn parse_args(input: &Value) -> std::result::Result<TodoCreateArgs, (String, String)> {
    const EXAMPLE: &str =
        r#"Example: {"items": ["Inspect Cargo.toml", "Implement handler", "Run cargo test"]}"#;

    if !input.is_object() {
        return Err((
            "Tool input must be a JSON object with an 'items' array.".to_string(),
            EXAMPLE.to_string(),
        ));
    }

    let raw: RawTodoCreateArgs = serde_json::from_value(input.clone()).map_err(|err| {
        (
            format!("Failed to parse 'todo_create' arguments: {err}"),
            EXAMPLE.to_string(),
        )
    })?;

    let arr = parse_required_json_array(
        raw.items.as_ref(),
        "items",
        "Field 'items' must contain at least 1 task string.",
        "Field 'items' must be an array of strings.",
    )
    .map_err(|msg| (msg, EXAMPLE.to_string()))?;

    let mut items = Vec::with_capacity(arr.len());
    for (idx, item) in arr.into_iter().enumerate() {
        let Some(s) = item.as_str() else {
            return Err((
                format!("Element items[{idx}] must be a string."),
                EXAMPLE.to_string(),
            ));
        };
        let trimmed = s.trim();
        if trimmed.is_empty() {
            return Err((
                format!("Element items[{idx}] must not be empty."),
                EXAMPLE.to_string(),
            ));
        }
        items.push(trimmed.to_string());
    }

    Ok(TodoCreateArgs { items })
}
