//! JSON Schema and argument validation for `memory_edit`.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::tools::fs::shared::seek_sequence::TextEditHunk;
use crate::tools::shared::parse_required_json_array;

/// Single memory file edit operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryEditOp {
    /// Existing Markdown filename inside `~/.operon/memory/`.
    pub file: String,
    /// Sequential search-and-replace hunks.
    pub edits: Vec<TextEditHunk>,
}

/// Validated arguments for `memory_edit`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryEditArgs {
    /// Non-empty batch of memory edit operations.
    pub operations: Vec<MemoryEditOp>,
}

#[derive(Debug, Deserialize)]
struct RawMemoryEditArgs {
    operations: Option<Value>,
}

/// LLM-facing tool description (`docs/TOOLS-AND-RESEARCH.md` §3.4.5).
#[must_use]
pub fn tool_description() -> &'static str {
    "Apply surgical `old_string` -> `new_string` search-and-replace edits to one or multiple existing Markdown files in Operon's persistent memory store (`MEMORY.md`, `SOUL.md`, or `<topic>.md`). Read the file with `memory_read` first. Use `memory_write` to create, append to, or replace whole memory files."
}

/// Cross-provider JSON Schema for `memory_edit` (zero `oneOf` or `default`).
#[must_use]
pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "operations": {
                "type": "array",
                "minItems": 1,
                "description": "One or more memory edit operations to execute together.",
                "items": {
                    "type": "object",
                    "properties": {
                        "file": {
                            "type": "string",
                            "description": "Existing Markdown filename inside ~/.operon/memory/ (e.g., 'MEMORY.md', 'SOUL.md', or 'rust-notes.md')."
                        },
                        "edits": {
                            "type": "array",
                            "minItems": 1,
                            "description": "Sequential search-and-replace hunks.",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "old_string": {
                                        "type": "string",
                                        "description": "Existing text block to replace."
                                    },
                                    "new_string": {
                                        "type": "string",
                                        "description": "Replacement text."
                                    }
                                },
                                "required": ["old_string", "new_string"]
                            }
                        }
                    },
                    "required": ["file", "edits"]
                }
            }
        },
        "required": ["operations"]
    })
}

/// Validates raw JSON arguments into [`MemoryEditArgs`].
pub fn parse_args(input: &Value) -> std::result::Result<MemoryEditArgs, (String, String)> {
    const EXAMPLE: &str = r#"Example: {"operations": [{"file": "MEMORY.md", "edits": [{"old_string": "- Old fact", "new_string": "- New fact"}]}]}"#;

    if !input.is_object() {
        return Err((
            "Tool input must be a JSON object with an 'operations' array.".to_string(),
            EXAMPLE.to_string(),
        ));
    }

    let raw: RawMemoryEditArgs = serde_json::from_value(input.clone()).map_err(|err| {
        (
            format!("Failed to parse 'memory_edit' arguments: {err}"),
            EXAMPLE.to_string(),
        )
    })?;

    let arr = parse_required_json_array(
        raw.operations.as_ref(),
        "operations",
        "Field 'operations' must contain at least 1 edit operation.",
        "Field 'operations' must be an array.",
    )
    .map_err(|msg| (msg, EXAMPLE.to_string()))?;

    let mut operations = Vec::with_capacity(arr.len());
    for (op_idx, item) in arr.into_iter().enumerate() {
        let Some(obj) = item.as_object() else {
            return Err((
                format!("operations[{op_idx}] must be an object with 'file' and 'edits'."),
                EXAMPLE.to_string(),
            ));
        };

        let file = match obj.get("file").and_then(Value::as_str).map(str::trim) {
            Some(s) if !s.is_empty() => s.to_string(),
            _ => {
                return Err((
                    format!("operations[{op_idx}].file must be a non-empty .md filename."),
                    EXAMPLE.to_string(),
                ));
            }
        };

        let edits_arr = parse_required_json_array(
            obj.get("edits"),
            "edits",
            &format!("operations[{op_idx}].edits must contain at least 1 hunk."),
            &format!("Missing or invalid operations[{op_idx}].edits array."),
        )
        .map_err(|msg| (msg, EXAMPLE.to_string()))?;

        let mut edits = Vec::with_capacity(edits_arr.len());
        for (h_idx, hunk_val) in edits_arr.iter().enumerate() {
            let Some(hunk_obj) = hunk_val.as_object() else {
                return Err((
                    format!(
                        "operations[{op_idx}].edits[{h_idx}] must be an object with 'old_string' and 'new_string'."
                    ),
                    EXAMPLE.to_string(),
                ));
            };
            let old_string = match hunk_obj.get("old_string").and_then(Value::as_str) {
                Some(s) => s.to_string(),
                None => {
                    return Err((
                        format!("Missing operations[{op_idx}].edits[{h_idx}].old_string."),
                        EXAMPLE.to_string(),
                    ));
                }
            };
            let new_string = match hunk_obj.get("new_string").and_then(Value::as_str) {
                Some(s) => s.to_string(),
                None => {
                    return Err((
                        format!("Missing operations[{op_idx}].edits[{h_idx}].new_string."),
                        EXAMPLE.to_string(),
                    ));
                }
            };
            edits.push(TextEditHunk {
                old_string,
                new_string,
            });
        }

        operations.push(MemoryEditOp { file, edits });
    }

    Ok(MemoryEditArgs { operations })
}
