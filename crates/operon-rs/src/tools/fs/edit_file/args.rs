//! JSON Schema and argument validation for `edit_file`.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::tools::fs::shared::seek_sequence::TextEditHunk;
use crate::tools::shared::parse_required_json_array;

/// Single file edit operation containing sequential hunks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditFileOperation {
    /// Target existing file path.
    pub path: String,
    /// Ordered search-and-replace hunks.
    pub edits: Vec<TextEditHunk>,
}

/// Validated arguments for `edit_file`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditFileArgs {
    /// Non-empty batch of file edit operations.
    pub operations: Vec<EditFileOperation>,
}

#[derive(Debug, Deserialize)]
struct RawEditFileArgs {
    operations: Option<Value>,
}

/// LLM-facing tool description (`docs/TOOLS-AND-RESEARCH.md` §2.6).
#[must_use]
pub fn tool_description() -> &'static str {
    "Apply surgical `old_string` -> `new_string` search-and-replace edits to one or multiple existing files atomically in a single call. Include 2–3 lines of surrounding context in `old_string` so each edit matches uniquely. Always read the target file with `read_files` first, and batch all related file edits into a single `edit_file` call.\nExample: `{\"operations\": [{\"path\": \"src/lib.rs\", \"edits\": [{\"old_string\": \"let port = 3000;\", \"new_string\": \"let port = 8080;\"}]}]}`.\nUse `write_file` instead when creating a brand-new file or replacing an entire file."
}

/// Cross-provider JSON Schema for `edit_file` (zero `oneOf` or `default`).
#[must_use]
pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "operations": {
                "type": "array",
                "minItems": 1,
                "description": "One or more file edit operations to execute in a single call.",
                "items": {
                    "type": "object",
                    "properties": {
                        "path": {
                            "type": "string",
                            "description": "Relative or absolute path to an existing file."
                        },
                        "edits": {
                            "type": "array",
                            "minItems": 1,
                            "description": "Sequential search-and-replace hunks to apply in order.",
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
                }
            }
        },
        "required": ["operations"]
    })
}

/// Validates raw JSON arguments into [`EditFileArgs`].
pub fn parse_args(input: &Value) -> std::result::Result<EditFileArgs, (String, String)> {
    const EXAMPLE: &str = r#"Example: {"operations": [{"path": "src/lib.rs", "edits": [{"old_string": "let port = 3000;", "new_string": "let port = 8080;"}]}]}"#;

    if !input.is_object() {
        return Err((
            "Tool input must be a JSON object with an 'operations' array.".to_string(),
            EXAMPLE.to_string(),
        ));
    }

    let raw: RawEditFileArgs = serde_json::from_value(input.clone()).map_err(|err| {
        (
            format!("Failed to parse 'edit_file' arguments: {err}"),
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
                format!("operations[{op_idx}] must be an object with 'path' and 'edits'."),
                EXAMPLE.to_string(),
            ));
        };

        let path = match obj.get("path").and_then(Value::as_str).map(str::trim) {
            Some(s) if !s.is_empty() => s.to_string(),
            _ => {
                return Err((
                    format!("operations[{op_idx}].path must be a non-empty string."),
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

        operations.push(EditFileOperation { path, edits });
    }

    Ok(EditFileArgs { operations })
}
