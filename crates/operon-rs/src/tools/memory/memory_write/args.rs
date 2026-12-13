//! JSON Schema and argument validation for `memory_write`.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::tools::shared::parse_required_json_array;

/// Write mode for a memory Markdown operation (`append`, `create`, `overwrite`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MemoryWriteMode {
    /// Append to end of existing memory file (or create if absent).
    Append,
    /// Create a brand-new `<topic>.md` file (fails if it already exists).
    Create,
    /// Replace the entire memory file (or create if absent).
    Overwrite,
}

/// Single memory write operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryWriteOp {
    /// Target Markdown filename inside `~/.operon/memory/`.
    pub file: String,
    /// Write mode.
    pub mode: MemoryWriteMode,
    /// Markdown content.
    pub content: String,
}

/// Validated arguments for `memory_write`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryWriteArgs {
    /// Non-empty batch of memory write operations.
    pub operations: Vec<MemoryWriteOp>,
}

#[derive(Debug, Deserialize)]
struct RawMemoryWriteArgs {
    operations: Option<Value>,
}

/// LLM-facing tool description (`docs/TOOLS-AND-RESEARCH.md` §3.4.4).
#[must_use]
pub fn tool_description() -> &'static str {
    "Create, overwrite, or append to one or multiple Markdown files in Operon's persistent memory store (`MEMORY.md`, `SOUL.md`, or `<topic>.md`) in a single call. Each operation requires `file`, `mode`, and `content`. Batch multiple memory writes together into `operations`. Use `memory_edit` instead when patching specific lines inside an existing memory file."
}

/// Cross-provider JSON Schema for `memory_write` (zero `oneOf` or `default`).
#[must_use]
pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "operations": {
                "type": "array",
                "minItems": 1,
                "description": "One or more memory write operations to execute together.",
                "items": {
                    "type": "object",
                    "properties": {
                        "file": {
                            "type": "string",
                            "description": "Target Markdown filename inside ~/.operon/memory/ (e.g., 'MEMORY.md', 'SOUL.md', or 'rust-notes.md')."
                        },
                        "mode": {
                            "type": "string",
                            "enum": ["append", "create", "overwrite"],
                            "description": "'append' adds content to the end (creating <topic>.md if absent); 'create' creates a new <topic>.md (errors if exists); 'overwrite' replaces the full file."
                        },
                        "content": {
                            "type": "string",
                            "description": "Markdown content to write or append."
                        }
                    },
                    "required": ["file", "mode", "content"]
                }
            }
        },
        "required": ["operations"]
    })
}

/// Validates raw JSON arguments into [`MemoryWriteArgs`].
pub fn parse_args(input: &Value) -> std::result::Result<MemoryWriteArgs, (String, String)> {
    const EXAMPLE: &str = r#"Example: {"operations": [{"file": "MEMORY.md", "mode": "append", "content": "- Prefers dark mode.\n"}]}"#;

    if !input.is_object() {
        return Err((
            "Tool input must be a JSON object with an 'operations' array.".to_string(),
            EXAMPLE.to_string(),
        ));
    }

    let raw: RawMemoryWriteArgs = serde_json::from_value(input.clone()).map_err(|err| {
        (
            format!("Failed to parse 'memory_write' arguments: {err}"),
            EXAMPLE.to_string(),
        )
    })?;

    let arr = parse_required_json_array(
        raw.operations.as_ref(),
        "operations",
        "Field 'operations' must contain at least 1 write operation.",
        "Field 'operations' must be an array.",
    )
    .map_err(|msg| (msg, EXAMPLE.to_string()))?;

    let mut operations = Vec::with_capacity(arr.len());
    for (idx, item) in arr.into_iter().enumerate() {
        let Some(obj) = item.as_object() else {
            return Err((
                format!("operations[{idx}] must be an object with 'file', 'mode', and 'content'."),
                EXAMPLE.to_string(),
            ));
        };

        let file = match obj.get("file").and_then(Value::as_str).map(str::trim) {
            Some(s) if !s.is_empty() => s.to_string(),
            _ => {
                return Err((
                    format!("operations[{idx}].file must be a non-empty .md filename."),
                    EXAMPLE.to_string(),
                ));
            }
        };

        let mode = match obj.get("mode").and_then(Value::as_str).map(str::trim) {
            Some("append") => MemoryWriteMode::Append,
            Some("create") => MemoryWriteMode::Create,
            Some("overwrite") => MemoryWriteMode::Overwrite,
            Some(other) => {
                return Err((
                    format!(
                        "Invalid operations[{idx}].mode '{other}': expected 'append', 'create', or 'overwrite'."
                    ),
                    EXAMPLE.to_string(),
                ));
            }
            None => {
                return Err((
                    format!("Missing operations[{idx}].mode ('append', 'create', or 'overwrite')."),
                    EXAMPLE.to_string(),
                ));
            }
        };

        let content = match obj.get("content").and_then(Value::as_str) {
            Some(s) => s.to_string(),
            None => {
                return Err((
                    format!("Missing or non-string operations[{idx}].content."),
                    EXAMPLE.to_string(),
                ));
            }
        };

        operations.push(MemoryWriteOp {
            file,
            mode,
            content,
        });
    }

    Ok(MemoryWriteArgs { operations })
}
