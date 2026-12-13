//! JSON Schema and argument validation for `memory_delete`.

use serde::Deserialize;
use serde_json::{Value, json};

/// Validated arguments for `memory_delete`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryDeleteArgs {
    /// Topic Markdown filename to remove (`SOUL.md` and `MEMORY.md` are protected).
    pub file: String,
}

#[derive(Debug, Deserialize)]
struct RawMemoryDeleteArgs {
    file: Option<Value>,
}

/// LLM-facing tool description (`docs/TOOLS-AND-RESEARCH.md` §3.4.6).
#[must_use]
pub fn tool_description() -> &'static str {
    "Delete an obsolete `<topic>.md` file from Operon's persistent memory store. Core files `SOUL.md` and `MEMORY.md` are protected and cannot be deleted (use `memory_write` or `memory_edit` to update or clear them instead)."
}

/// Cross-provider JSON Schema for `memory_delete` (zero `oneOf` or `default`).
#[must_use]
pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "file": {
                "type": "string",
                "description": "Topic Markdown filename to delete (e.g., 'old-notes.md')."
            }
        },
        "required": ["file"]
    })
}

/// Validates raw JSON arguments into [`MemoryDeleteArgs`].
pub fn parse_args(input: &Value) -> std::result::Result<MemoryDeleteArgs, (String, String)> {
    const EXAMPLE: &str = r#"Example: {"file": "old-notes.md"}"#;

    if !input.is_object() {
        return Err((
            "Tool input must be a JSON object with a 'file' string.".to_string(),
            EXAMPLE.to_string(),
        ));
    }

    let raw: RawMemoryDeleteArgs = serde_json::from_value(input.clone()).map_err(|err| {
        (
            format!("Failed to parse 'memory_delete' arguments: {err}"),
            EXAMPLE.to_string(),
        )
    })?;

    let file = match raw.file {
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                return Err((
                    "Field 'file' must not be empty.".to_string(),
                    EXAMPLE.to_string(),
                ));
            }
            trimmed.to_string()
        }
        Some(_) => {
            return Err((
                "Field 'file' must be a string.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
        None => {
            return Err((
                "Missing required field 'file'.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
    };

    Ok(MemoryDeleteArgs { file })
}
