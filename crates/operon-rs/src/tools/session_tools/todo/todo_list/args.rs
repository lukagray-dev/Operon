//! JSON Schema and argument validation for `todo_list`.

use serde_json::{Value, json};

/// Validated arguments for `todo_list` (no required fields).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TodoListArgs;

/// LLM-facing description (`docs/TOOLS-AND-RESEARCH.md` §3.6.3).
#[must_use]
pub fn tool_description() -> &'static str {
    "Retrieve the current session's todo checklist with item IDs and completion statuses."
}

/// Cross-provider JSON Schema for `todo_list` (zero `oneOf` or `default`).
#[must_use]
pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {}
    })
}

/// Validates raw JSON arguments into [`TodoListArgs`].
pub fn parse_args(input: &Value) -> std::result::Result<TodoListArgs, (String, String)> {
    const EXAMPLE: &str = r#"Example: {}"#;
    if !input.is_object() && !input.is_null() {
        return Err((
            "Tool input must be an empty JSON object `{}`.".to_string(),
            EXAMPLE.to_string(),
        ));
    }
    Ok(TodoListArgs)
}
