//! JSON Schema and argument validation for `write_file`.

use serde::Deserialize;
use serde_json::{Value, json};

/// Effective write mode resolved from `overwrite` / `append` flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteFileMode {
    /// Create a brand-new file; fail if it already exists (default when both flags are false).
    Create,
    /// Create or completely replace an existing file (`overwrite: true`).
    Overwrite,
    /// Append `content` to the end of an existing file, or create if missing (`append: true`).
    Append,
}

/// Validated arguments for `write_file`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteFileArgs {
    /// Relative or absolute target path.
    pub path: String,
    /// Full UTF-8 text to write or append.
    pub content: String,
    /// Resolved write mode.
    pub mode: WriteFileMode,
}

#[derive(Debug, Deserialize)]
struct RawWriteFileArgs {
    path: Option<Value>,
    content: Option<Value>,
    overwrite: Option<Value>,
    append: Option<Value>,
}

/// LLM-facing tool description (`docs/TOOLS-AND-RESEARCH.md` §2.5).
#[must_use]
pub fn tool_description() -> &'static str {
    "Create a new file, overwrite an existing file, or append text to a file atomically (auto-creating missing parent directories). Fails safely if the file already exists unless `overwrite: true` or `append: true` is set. To write multiple files, issue multiple `write_file` tool calls in parallel in the same turn. Use `edit_file` instead when patching specific lines inside an existing file."
}

/// Cross-provider JSON Schema for `write_file` (zero `oneOf` or `default`).
#[must_use]
pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "path": {
                "type": "string",
                "description": "Relative or absolute target file path."
            },
            "content": {
                "type": "string",
                "description": "Full text content to write or append."
            },
            "overwrite": {
                "type": "boolean",
                "description": "Set true to replace an existing file (defaults to false: fails safely if the file already exists)."
            },
            "append": {
                "type": "boolean",
                "description": "Set true to append content to the end of the file, creating it if missing (defaults to false; cannot be combined with overwrite=true)."
            }
        },
        "required": ["path", "content"]
    })
}

/// Validates raw JSON arguments into [`WriteFileArgs`].
pub fn parse_args(input: &Value) -> std::result::Result<WriteFileArgs, (String, String)> {
    const EXAMPLE: &str = r#"Example: {"path": "src/user.rs", "content": "pub struct User;\n"}"#;

    if !input.is_object() {
        return Err((
            "Tool input must be a JSON object with 'path' and 'content'.".to_string(),
            EXAMPLE.to_string(),
        ));
    }

    let raw: RawWriteFileArgs = serde_json::from_value(input.clone()).map_err(|err| {
        (
            format!("Failed to parse 'write_file' arguments: {err}"),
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
                "Missing required field 'path'. Pass a single file path string (call `write_file` in parallel for multiple files).".to_string(),
                EXAMPLE.to_string(),
            ));
        }
    };

    let content = match raw.content {
        Some(Value::String(s)) => s,
        Some(_) => {
            return Err((
                "Field 'content' must be a string.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
        None => {
            return Err((
                "Missing required field 'content'.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
    };

    let overwrite = parse_optional_bool(raw.overwrite, "overwrite", EXAMPLE)?;
    let append = parse_optional_bool(raw.append, "append", EXAMPLE)?;

    if overwrite && append {
        return Err((
            "Fields 'overwrite' and 'append' cannot both be true.".to_string(),
            format!(
                r#"Use either {{"path": "{path}", "content": "...", "overwrite": true}} or {{"path": "{path}", "content": "...", "append": true}}."#
            ),
        ));
    }

    let mode = if overwrite {
        WriteFileMode::Overwrite
    } else if append {
        WriteFileMode::Append
    } else {
        WriteFileMode::Create
    };

    Ok(WriteFileArgs {
        path,
        content,
        mode,
    })
}

fn parse_optional_bool(
    val: Option<Value>,
    field: &str,
    example: &str,
) -> std::result::Result<bool, (String, String)> {
    match val {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(b)) => Ok(b),
        Some(_) => Err((
            format!("Field '{field}' must be a boolean."),
            example.to_string(),
        )),
    }
}
