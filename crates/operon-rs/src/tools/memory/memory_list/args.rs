//! JSON Schema and argument validation for `memory_list`.

use serde_json::{Value, json};

/// Validated arguments for `memory_list` (takes no required fields).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MemoryListArgs;

/// LLM-facing tool description (`docs/TOOLS-AND-RESEARCH.md` §3.4.1).
#[must_use]
pub fn tool_description() -> &'static str {
    "List all persistent Markdown memory files (`SOUL.md`, `MEMORY.md`, and `<topic>.md` notes) available in Operon's persistent memory store along with their file sizes."
}

/// Cross-provider JSON Schema for `memory_list` (zero `oneOf` or `default`).
#[must_use]
pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {}
    })
}

/// Validates raw JSON arguments into [`MemoryListArgs`].
pub fn parse_args(input: &Value) -> std::result::Result<MemoryListArgs, (String, String)> {
    const EXAMPLE: &str = r#"Example: {}"#;
    if !input.is_object() && !input.is_null() {
        return Err((
            "Tool input must be an empty JSON object `{}`.".to_string(),
            EXAMPLE.to_string(),
        ));
    }
    Ok(MemoryListArgs)
}
