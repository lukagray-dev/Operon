//! JSON Schema and argument validation for `write_file`.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::tools::shared::parse_required_json_array;

/// Supported per-operation write mode (`create`, `overwrite`, `append`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WriteFileMode {
    /// Create a brand-new file; fail if it already exists.
    Create,
    /// Create or completely replace an existing file.
    Overwrite,
    /// Append `content` to the end of an existing file (or create if missing).
    Append,
}

/// Single full-file write operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteFileOperation {
    /// Relative or absolute target path.
    pub path: String,
    /// Write mode.
    pub mode: WriteFileMode,
    /// Full UTF-8 text to write or append.
    pub content: String,
}

/// Validated arguments for `write_file`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteFileArgs {
    /// Non-empty batch of write operations.
    pub operations: Vec<WriteFileOperation>,
}

#[derive(Debug, Deserialize)]
struct RawWriteFileArgs {
    operations: Option<Value>,
}

/// LLM-facing tool description (`docs/TOOLS-AND-RESEARCH.md` §2.5).
#[must_use]
pub fn tool_description() -> &'static str {
    "Create new files, overwrite existing files, or append text to files atomically in a single call. Each entry in `operations` requires `path`, `mode`, and `content`:\n* `\"create\"`: Create a brand-new file (auto-creating missing parent directories); fails safely if the file already exists.\n* `\"overwrite\"`: Create a new file or completely replace an existing file's contents (auto-creating missing parent directories).\n* `\"append\"`: Append `content` to the end of an existing file (or create it if missing).\nExample: `{\"operations\": [{\"path\": \"src/user.rs\", \"mode\": \"create\", \"content\": \"pub struct User;\\n\"}]}`.\nAlways batch multiple file writes into one `write_file` call instead of calling `write_file` repeatedly. Use `edit_file` instead when patching specific lines inside an existing file."
}

/// Cross-provider JSON Schema for `write_file` (zero `oneOf` or `default`).
#[must_use]
pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "operations": {
                "type": "array",
                "minItems": 1,
                "description": "One or more full-file write operations to execute in a single call.",
                "items": {
                    "type": "object",
                    "properties": {
                        "path": {
                            "type": "string",
                            "description": "Relative or absolute target file path."
                        },
                        "mode": {
                            "type": "string",
                            "enum": ["create", "overwrite", "append"],
                            "description": "'create' writes a new file (errors if it exists); 'overwrite' creates or replaces the full file; 'append' appends content to the end of the file."
                        },
                        "content": {
                            "type": "string",
                            "description": "Full text content to write or append."
                        }
                    },
                    "required": ["path", "mode", "content"]
                }
            }
        },
        "required": ["operations"]
    })
}

/// Validates raw JSON arguments into [`WriteFileArgs`].
pub fn parse_args(input: &Value) -> std::result::Result<WriteFileArgs, (String, String)> {
    const EXAMPLE: &str = r#"Example: {"operations": [{"path": "src/user.rs", "mode": "create", "content": "pub struct User;\n"}]}"#;

    if !input.is_object() {
        return Err((
            "Tool input must be a JSON object with an 'operations' array.".to_string(),
            EXAMPLE.to_string(),
        ));
    }

    let raw: RawWriteFileArgs = serde_json::from_value(input.clone()).map_err(|err| {
        (
            format!("Failed to parse 'write_file' arguments: {err}"),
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
                format!("operations[{idx}] must be an object with 'path', 'mode', and 'content'."),
                EXAMPLE.to_string(),
            ));
        };

        let path = match obj.get("path").and_then(Value::as_str).map(str::trim) {
            Some(s) if !s.is_empty() => s.to_string(),
            _ => {
                return Err((
                    format!("operations[{idx}].path must be a non-empty string."),
                    EXAMPLE.to_string(),
                ));
            }
        };

        let mode = match obj.get("mode").and_then(Value::as_str).map(str::trim) {
            Some("create") => WriteFileMode::Create,
            Some("overwrite") => WriteFileMode::Overwrite,
            Some("append") => WriteFileMode::Append,
            Some(other) => {
                return Err((
                    format!(
                        "Invalid operations[{idx}].mode '{other}': expected 'create', 'overwrite', or 'append'."
                    ),
                    EXAMPLE.to_string(),
                ));
            }
            None => {
                return Err((
                    format!("Missing operations[{idx}].mode ('create', 'overwrite', or 'append')."),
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

        operations.push(WriteFileOperation {
            path,
            mode,
            content,
        });
    }

    Ok(WriteFileArgs { operations })
}
