//! JSON Schema and argument validation for `memory_write`.

use serde::Deserialize;
use serde_json::{Value, json};

/// Effective write mode resolved from `overwrite` / `append` flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryWriteMode {
    /// Create a brand-new `<topic>.md` file (fails safely if it already exists).
    Create,
    /// Replace the entire memory file (or create if absent; `overwrite: true`).
    Overwrite,
    /// Append to end of existing memory file (or create if absent; `append: true`).
    Append,
}

/// Validated arguments for `memory_write`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryWriteArgs {
    /// Target Markdown filename inside `~/.operon/memory/`.
    pub file: String,
    /// Markdown content to write or append.
    pub content: String,
    /// Resolved write mode.
    pub mode: MemoryWriteMode,
}

#[derive(Debug, Deserialize)]
struct RawMemoryWriteArgs {
    file: Option<Value>,
    content: Option<Value>,
    overwrite: Option<Value>,
    append: Option<Value>,
}

/// LLM-facing tool description (`docs/TOOLS-AND-RESEARCH.md` §3.4.4).
#[must_use]
pub fn tool_description() -> &'static str {
    "Create a new `<topic>.md` file, overwrite an existing memory file, or append Markdown text to a file in Operon's persistent memory store (`MEMORY.md`, `SOUL.md`, or `<topic>.md`). Fails safely if the file already exists unless `overwrite: true` or `append: true` is set. To write multiple memory files, issue multiple `memory_write` calls in parallel in the same turn. Use `memory_edit` instead when patching specific lines inside an existing memory file."
}

/// Cross-provider JSON Schema for `memory_write` (zero `oneOf` or `default`).
#[must_use]
pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "file": {
                "type": "string",
                "description": "Target Markdown filename inside ~/.operon/memory/ (e.g., 'MEMORY.md', 'SOUL.md', or 'rust-notes.md')."
            },
            "content": {
                "type": "string",
                "description": "Markdown content to write or append."
            },
            "overwrite": {
                "type": "boolean",
                "description": "Set true to replace an existing memory file (defaults to false: fails safely if the file already exists)."
            },
            "append": {
                "type": "boolean",
                "description": "Set true to append content to the end of the memory file, creating it if missing (defaults to false; cannot be combined with overwrite=true)."
            }
        },
        "required": ["file", "content"]
    })
}

/// Validates raw JSON arguments into [`MemoryWriteArgs`].
pub fn parse_args(input: &Value) -> std::result::Result<MemoryWriteArgs, (String, String)> {
    const EXAMPLE: &str =
        r#"Example: {"file": "MEMORY.md", "content": "- Prefers dark mode.\n", "append": true}"#;

    if !input.is_object() {
        return Err((
            "Tool input must be a JSON object with 'file' and 'content'.".to_string(),
            EXAMPLE.to_string(),
        ));
    }

    let raw: RawMemoryWriteArgs = serde_json::from_value(input.clone()).map_err(|err| {
        (
            format!("Failed to parse 'memory_write' arguments: {err}"),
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
                "Missing required field 'file'. Pass a single memory filename string (call `memory_write` in parallel for multiple files).".to_string(),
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
                r#"Use either {{"file": "{file}", "content": "...", "overwrite": true}} or {{"file": "{file}", "content": "...", "append": true}}."#
            ),
        ));
    }

    let mode = if overwrite {
        MemoryWriteMode::Overwrite
    } else if append {
        MemoryWriteMode::Append
    } else {
        MemoryWriteMode::Create
    };

    Ok(MemoryWriteArgs {
        file,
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
