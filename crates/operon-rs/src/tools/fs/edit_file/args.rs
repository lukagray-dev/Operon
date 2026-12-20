//! JSON Schema and argument validation for `edit_file`.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::tools::fs::shared::seek_sequence::TextEditHunk;
use crate::tools::shared::parse_required_json_array;

/// Validated arguments for `edit_file` (single file, multi-hunk).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditFileArgs {
    /// Target existing file path.
    pub path: String,
    /// Ordered search-and-replace hunks applied atomically to `path`.
    pub edits: Vec<TextEditHunk>,
}

#[derive(Debug, Deserialize)]
struct RawEditFileArgs {
    path: Option<Value>,
    edits: Option<Value>,
}

/// LLM-facing tool description (`docs/TOOLS-AND-RESEARCH.md` §2.6).
#[must_use]
pub fn tool_description() -> &'static str {
    "Apply one or more surgical `old_string` -> `new_string` search-and-replace edits to a single existing file atomically. If any hunk fails, no changes are written to disk for that file. Include 2–3 lines of surrounding context in `old_string` so each edit matches uniquely. Always read the target file with `read_file` first. To edit multiple files, issue multiple `edit_file` tool calls in parallel in the same turn. Use `write_file` instead when creating a brand-new file or replacing an entire file."
}

/// Cross-provider JSON Schema for `edit_file` (zero `oneOf` or `default`).
#[must_use]
pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "path": {
                "type": "string",
                "description": "Relative or absolute path to an existing file."
            },
            "edits": {
                "type": "array",
                "minItems": 1,
                "description": "One or more sequential search-and-replace hunks to apply atomically to this file.",
                "items": {
                    "type": "object",
                    "properties": {
                        "old_string": {
                            "type": "string",
                            "description": "Exact or near-exact existing code block to locate (include 2–3 surrounding lines if needed to avoid ambiguity)."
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
        "required": ["path", "edits"]
    })
}

/// Validates raw JSON arguments into [`EditFileArgs`].
pub fn parse_args(input: &Value) -> std::result::Result<EditFileArgs, (String, String)> {
    const EXAMPLE: &str = r#"Example: {"path": "src/lib.rs", "edits": [{"old_string": "let port = 3000;", "new_string": "let port = 8080;"}]}"#;

    if !input.is_object() {
        return Err((
            "Tool input must be a JSON object with 'path' and 'edits'.".to_string(),
            EXAMPLE.to_string(),
        ));
    }

    let raw: RawEditFileArgs = serde_json::from_value(input.clone()).map_err(|err| {
        (
            format!("Failed to parse 'edit_file' arguments: {err}"),
            EXAMPLE.to_string(),
        )
    })?;

    let path = match raw.path {
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                return Err((
                    "Field 'path' must not be empty.".to_string(),
                    EXAMPLE.to_string(),
                ));
            }
            trimmed.to_string()
        }
        Some(_) => {
            return Err((
                "Field 'path' must be a string.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
        None => {
            return Err((
                "Missing required field 'path'. Pass a single file path string (call `edit_file` in parallel for multiple files).".to_string(),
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

    Ok(EditFileArgs { path, edits })
}
