//! JSON Schema and argument validation for `memory_read`.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::tools::fs::shared::range::ParsedLineRange;

/// Validated arguments for `memory_read`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryReadArgs {
    /// Target Markdown filename inside `~/.operon/memory/`.
    pub file: String,
    /// Optional 1-indexed starting line (inclusive).
    pub start_line: Option<usize>,
    /// Optional 1-indexed ending line (inclusive).
    pub end_line: Option<usize>,
}

impl MemoryReadArgs {
    /// Converts `start_line` / `end_line` into a [`ParsedLineRange`] if either is set.
    #[must_use]
    pub fn line_range(&self) -> Option<ParsedLineRange> {
        match (self.start_line, self.end_line) {
            (None, None) => None,
            (Some(s), e) => Some(ParsedLineRange {
                start_line: s,
                end_line: e,
            }),
            (None, Some(e)) => Some(ParsedLineRange {
                start_line: 1,
                end_line: Some(e),
            }),
        }
    }
}

#[derive(Debug, Deserialize)]
struct RawMemoryReadArgs {
    file: Option<Value>,
    start_line: Option<Value>,
    end_line: Option<Value>,
}

/// LLM-facing tool description (`docs/TOOLS-AND-RESEARCH.md` §3.4.2).
#[must_use]
pub fn tool_description() -> &'static str {
    "Read a single Markdown file from Operon's persistent memory store (`MEMORY.md`, `SOUL.md`, or `<topic>.md`) with `L<n>: ` line numbers prefixed to every line. Optionally pass `start_line` and/or `end_line` (1-indexed, inclusive) to inspect a targeted range. To read multiple memory files, issue multiple `memory_read` calls in parallel in the same turn."
}

/// Cross-provider JSON Schema for `memory_read` (zero `oneOf` or `default`).
#[must_use]
pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "file": {
                "type": "string",
                "description": "Memory Markdown filename inside ~/.operon/memory/ (e.g., 'MEMORY.md', 'SOUL.md', or 'project-operon.md')."
            },
            "start_line": {
                "type": "integer",
                "minimum": 1,
                "description": "Optional first line to read (1-indexed, inclusive). Defaults to line 1."
            },
            "end_line": {
                "type": "integer",
                "minimum": 1,
                "description": "Optional last line to read (1-indexed, inclusive). Omit to read through EOF (capped at 1,000 lines when neither bound is set)."
            }
        },
        "required": ["file"]
    })
}

/// Validates raw JSON arguments into [`MemoryReadArgs`].
pub fn parse_args(input: &Value) -> std::result::Result<MemoryReadArgs, (String, String)> {
    const EXAMPLE: &str = r#"Example: {"file": "MEMORY.md", "start_line": 1, "end_line": 50}"#;

    if !input.is_object() {
        return Err((
            "Tool input must be a JSON object with a 'file' string.".to_string(),
            EXAMPLE.to_string(),
        ));
    }

    let raw: RawMemoryReadArgs = serde_json::from_value(input.clone()).map_err(|err| {
        (
            format!("Failed to parse 'memory_read' arguments: {err}"),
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
                "Missing required field 'file'. Pass a single memory filename string (call `memory_read` in parallel for multiple files).".to_string(),
                EXAMPLE.to_string(),
            ));
        }
    };

    let start_line = parse_line_number(raw.start_line, "start_line", EXAMPLE)?;
    let end_line = parse_line_number(raw.end_line, "end_line", EXAMPLE)?;

    if let (Some(s), Some(e)) = (start_line, end_line)
        && e < s
    {
        return Err((
            format!("Invalid line range: end_line ({e}) is smaller than start_line ({s})."),
            format!(r#"Example: {{"file": "{file}", "start_line": {e}, "end_line": {s}}}"#),
        ));
    }

    Ok(MemoryReadArgs {
        file,
        start_line,
        end_line,
    })
}

fn parse_line_number(
    val: Option<Value>,
    field: &str,
    example: &str,
) -> std::result::Result<Option<usize>, (String, String)> {
    match val {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => {
            let Some(num) = n.as_u64() else {
                return Err((
                    format!("Field '{field}' must be a positive integer (>= 1)."),
                    example.to_string(),
                ));
            };
            if num == 0 {
                return Err((
                    format!("Field '{field}' is 1-indexed and must be >= 1."),
                    example.to_string(),
                ));
            }
            usize::try_from(num).map(Some).map_err(|_| {
                (
                    format!("Field '{field}' is too large: {num}."),
                    example.to_string(),
                )
            })
        }
        Some(_) => Err((
            format!("Field '{field}' must be a positive integer (>= 1)."),
            example.to_string(),
        )),
    }
}
