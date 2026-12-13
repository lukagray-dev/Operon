//! JSON Schema and argument validation for `memory_read`.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::tools::shared::parse_required_json_array;

/// Validated arguments for `memory_read`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryReadArgs {
    /// Non-empty list of memory filenames (optionally suffixed with `#start-end` or `#start-EOF`).
    pub paths: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct RawMemoryReadArgs {
    paths: Option<Value>,
}

/// LLM-facing tool description (`docs/TOOLS-AND-RESEARCH.md` §3.4.2).
#[must_use]
pub fn tool_description() -> &'static str {
    "Read one or multiple Markdown files from Operon's persistent memory store (`MEMORY.md`, `SOUL.md`, or `<topic>.md`) in a single call. Supports targeted `#start-end` and `#start-EOF` line suffixes just like `read_files`. Prefer reading multiple memory files together in one call."
}

/// Cross-provider JSON Schema for `memory_read` (zero `oneOf` or `default`).
#[must_use]
pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "paths": {
                "type": "array",
                "items": { "type": "string" },
                "minItems": 1,
                "description": "One or more memory filenames (e.g., ['MEMORY.md', 'project-operon.md#1-50'])."
            }
        },
        "required": ["paths"]
    })
}

/// Validates raw JSON arguments into [`MemoryReadArgs`].
pub fn parse_args(input: &Value) -> std::result::Result<MemoryReadArgs, (String, String)> {
    const EXAMPLE: &str = r#"Example: {"paths": ["MEMORY.md", "SOUL.md"]}"#;

    if !input.is_object() {
        return Err((
            "Tool input must be a JSON object with a 'paths' array.".to_string(),
            EXAMPLE.to_string(),
        ));
    }

    let raw: RawMemoryReadArgs = serde_json::from_value(input.clone()).map_err(|err| {
        (
            format!("Failed to parse 'memory_read' arguments: {err}"),
            EXAMPLE.to_string(),
        )
    })?;

    let arr = parse_required_json_array(
        raw.paths.as_ref(),
        "paths",
        "Field 'paths' must contain at least 1 memory filename.",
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

    Ok(MemoryReadArgs { paths })
}
