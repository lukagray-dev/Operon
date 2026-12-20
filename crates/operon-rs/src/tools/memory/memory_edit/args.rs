//! JSON Schema and argument validation for `memory_edit`.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::tools::fs::shared::seek_sequence::TextEditHunk;
use crate::tools::shared::parse_required_json_array;

/// Validated arguments for `memory_edit` (single file, multi-hunk).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryEditArgs {
    /// Existing Markdown filename inside `~/.operon/memory/`.
    pub file: String,
    /// Ordered search-and-replace hunks applied atomically to `file`.
    pub edits: Vec<TextEditHunk>,
}

#[derive(Debug, Deserialize)]
struct RawMemoryEditArgs {
    file: Option<Value>,
    edits: Option<Value>,
}

/// LLM-facing tool description (`docs/TOOLS-AND-RESEARCH.md` §3.4.5).
#[must_use]
pub fn tool_description() -> &'static str {
    "Apply one or more surgical `old_string` -> `new_string` search-and-replace edits to a single existing Markdown file in Operon's persistent memory store (`MEMORY.md`, `SOUL.md`, or `<topic>.md`) atomically. If any hunk fails, no changes are written to disk for that file. Read the file with `memory_read` first. To edit multiple memory files, issue multiple `memory_edit` calls in parallel in the same turn. Use `memory_write` to create, append to, or replace whole memory files."
}

/// Cross-provider JSON Schema for `memory_edit` (zero `oneOf` or `default`).
#[must_use]
pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "file": {
                "type": "string",
                "description": "Existing Markdown filename inside ~/.operon/memory/ (e.g., 'MEMORY.md', 'SOUL.md', or 'rust-notes.md')."
            },
            "edits": {
                "type": "array",
                "minItems": 1,
                "description": "One or more sequential search-and-replace hunks to apply atomically to this memory file.",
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
    })
}

/// Validates raw JSON arguments into [`MemoryEditArgs`].
pub fn parse_args(input: &Value) -> std::result::Result<MemoryEditArgs, (String, String)> {
    const EXAMPLE: &str = r#"Example: {"file": "MEMORY.md", "edits": [{"old_string": "- Old fact", "new_string": "- New fact"}]}"#;

    if !input.is_object() {
        return Err((
            "Tool input must be a JSON object with 'file' and 'edits'.".to_string(),
            EXAMPLE.to_string(),
        ));
    }

    let raw: RawMemoryEditArgs = serde_json::from_value(input.clone()).map_err(|err| {
        (
            format!("Failed to parse 'memory_edit' arguments: {err}"),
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
                "Missing required field 'file'. Pass a single memory filename string (call `memory_edit` in parallel for multiple files).".to_string(),
                EXAMPLE.to_string(),
            ));
        }
    };

    let edits_arr = parse_required_json_array(
        raw.edits.as_ref(),
        "edits",
        "Field 'edits' must contain at least 1 hunk.",
        "Missing or invalid 'edits' array.",
    )
    .map_err(|msg| (msg, EXAMPLE.to_string()))?;

    let mut edits = Vec::with_capacity(edits_arr.len());
    for (h_idx, hunk_val) in edits_arr.iter().enumerate() {
        let Some(hunk_obj) = hunk_val.as_object() else {
            return Err((
                format!("edits[{h_idx}] must be an object with 'old_string' and 'new_string'."),
                EXAMPLE.to_string(),
            ));
        };
        let old_string = match hunk_obj.get("old_string").and_then(Value::as_str) {
            Some(s) => s.to_string(),
            None => {
                return Err((
                    format!("Missing edits[{h_idx}].old_string."),
                    EXAMPLE.to_string(),
                ));
            }
        };
        let new_string = match hunk_obj.get("new_string").and_then(Value::as_str) {
            Some(s) => s.to_string(),
            None => {
                return Err((
                    format!("Missing edits[{h_idx}].new_string."),
                    EXAMPLE.to_string(),
                ));
            }
        };
        edits.push(TextEditHunk {
            old_string,
            new_string,
        });
    }

    Ok(MemoryEditArgs { file, edits })
}
