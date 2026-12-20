//! JSON Schema and argument validation for `read_file`.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::tools::fs::shared::range::ParsedLineRange;

/// Validated arguments for invoking `read_file`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadFileArgs {
    /// Relative or absolute path to a single UTF-8 text file.
    pub path: String,
    /// Optional 1-indexed starting line (inclusive).
    pub start_line: Option<usize>,
    /// Optional 1-indexed ending line (inclusive).
    pub end_line: Option<usize>,
}

impl ReadFileArgs {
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
struct RawReadFileArgs {
    path: Option<Value>,
    start_line: Option<Value>,
    end_line: Option<Value>,
}

/// LLM-facing tool description (`docs/TOOLS-AND-RESEARCH.md` §2.1).
#[must_use]
pub fn tool_description() -> &'static str {
    "Read the contents of a single UTF-8 text file with `L<n>: ` line numbers prefixed to every line. Optionally pass `start_line` and/or `end_line` (1-indexed, inclusive) to inspect a targeted range. To read multiple files, issue multiple `read_file` tool calls in parallel in the same turn. Rejects binary files and caps full-file reads at 1,000 lines—use `start_line` and `end_line` for large files."
}

/// Cross-provider JSON Schema for `read_file` (zero `oneOf` or `default`).
#[must_use]
pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "path": {
                "type": "string",
                "description": "Relative or absolute path to the UTF-8 text file to read."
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
        "required": ["path"]
    })
}

/// Validates raw JSON arguments into [`ReadFileArgs`].
pub fn parse_args(input: &Value) -> std::result::Result<ReadFileArgs, (String, String)> {
    const EXAMPLE: &str = r#"Example: {"path": "src/lib.rs", "start_line": 1, "end_line": 80}"#;

    if !input.is_object() {
        return Err((
            "Tool input must be a JSON object with a 'path' string.".to_string(),
            EXAMPLE.to_string(),
        ));
    }

    let raw: RawReadFileArgs = serde_json::from_value(input.clone()).map_err(|err| {
        (
            format!("Failed to parse 'read_file' arguments: {err}"),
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
                "Missing required field 'path'. Pass a single file path string (call `read_file` in parallel for multiple files).".to_string(),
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
            format!(r#"Example: {{"path": "{path}", "start_line": {e}, "end_line": {s}}}"#),
        ));
    }

    Ok(ReadFileArgs {
        path,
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
