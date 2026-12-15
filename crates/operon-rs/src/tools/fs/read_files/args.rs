//! JSON Schema and argument validation for `read_files`.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::tools::shared::parse_required_json_array;

/// Validated arguments for invoking `read_files`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadFilesArgs {
    /// Non-empty list of file paths (optionally suffixed with `#start-end` or `#start-EOF`).
    pub paths: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct RawReadFilesArgs {
    paths: Option<Value>,
}

/// LLM-facing tool description (`docs/TOOLS-AND-RESEARCH.md` §2.1).
#[must_use]
pub fn tool_description() -> &'static str {
    "Read the contents of one or more UTF-8 text files in a single call. Supports targeted line-range suffixes (`path#1-25` for lines 1–25, `path#45-EOF` for line 45 to end of file, or `path` with no `#` to read from line 1). Always prefer batching multiple files into a single `read_files` call instead of calling `read_files` repeatedly one file at a time. Automatically rejects binary files and caps full-file reads at 1,000 lines—use `#start-end` suffixes to inspect large files efficiently."
}

/// Cross-provider JSON Schema for `read_files` (zero `oneOf` or `default`).
#[must_use]
pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "paths": {
                "type": "array",
                "items": { "type": "string" },
                "minItems": 1,
                "description": "One or more relative or absolute file paths, optionally suffixed with #<start>-<end> or #<start>-EOF (1-indexed, inclusive). Pass all files needed for the current step together in one array."
            }
        },
        "required": ["paths"]
    })
}

/// Validates raw JSON arguments into [`ReadFilesArgs`].
pub fn parse_args(input: &Value) -> std::result::Result<ReadFilesArgs, (String, String)> {
    const EXAMPLE: &str =
        r#"Example: {"paths": ["crates/operon-rs/Cargo.toml", "src/lib.rs#1-80"]}"#;

    if !input.is_object() {
        return Err((
            "Tool input must be a JSON object with a 'paths' array.".to_string(),
            EXAMPLE.to_string(),
        ));
    }

    let raw: RawReadFilesArgs = serde_json::from_value(input.clone()).map_err(|err| {
        (
            format!("Failed to parse 'read_files' arguments: {err}"),
            EXAMPLE.to_string(),
        )
    })?;

    let arr = parse_required_json_array(
        raw.paths.as_ref(),
        "paths",
        "Field 'paths' must contain at least 1 file path.",
        "Field 'paths' must be an array of strings.",
    )
    .map_err(|msg| (msg, EXAMPLE.to_string()))?;

    let mut paths = Vec::with_capacity(arr.len());
    for (idx, item) in arr.into_iter().enumerate() {
        let Some(s) = item.as_str() else {
            return Err((
                format!("Element paths[{idx}] must be a string."),
                EXAMPLE.to_string(),
            ));
        };
        let trimmed = s.trim();
        if trimmed.is_empty() {
            return Err((
                format!("Element paths[{idx}] must not be empty."),
                EXAMPLE.to_string(),
            ));
        }
        paths.push(trimmed.to_string());
    }

    Ok(ReadFilesArgs { paths })
}
