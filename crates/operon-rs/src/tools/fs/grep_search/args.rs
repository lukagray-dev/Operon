//! JSON Schema and argument validation for `grep_search`.

use serde::Deserialize;
use serde_json::{Value, json};

/// Default context lines before and after each match.
pub const DEFAULT_GREP_CONTEXT_LINES: usize = 2;
/// Maximum allowed context lines.
pub const MAX_GREP_CONTEXT_LINES: u64 = 10;

/// Default maximum returned matches.
pub const DEFAULT_GREP_MAX_RESULTS: usize = 100;
/// Maximum allowed `max_results`.
pub const MAX_GREP_MAX_RESULTS: u64 = 500;

/// Validated arguments for `grep_search`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrepSearchArgs {
    /// Rust regular expression pattern.
    pub pattern: String,
    /// Optional target file or directory (defaults to `"."` in `workspace_dir`).
    pub path: String,
    /// Optional filename glob filter (e.g. `"*.rs"`).
    pub include: Option<String>,
    /// Whether regex matching is case-sensitive (default `true`).
    pub case_sensitive: bool,
    /// Context lines before/after each match (`0..=10`, default `2`).
    pub context_lines: usize,
    /// Maximum returned matches (`1..=500`, default `100`).
    pub max_results: usize,
}

#[derive(Debug, Deserialize)]
struct RawGrepSearchArgs {
    pattern: Option<Value>,
    path: Option<Value>,
    include: Option<Value>,
    case_sensitive: Option<Value>,
    context_lines: Option<Value>,
    max_results: Option<Value>,
}

/// LLM-facing tool description (`docs/TOOLS-AND-RESEARCH.md` §2.4).
#[must_use]
pub fn tool_description() -> &'static str {
    "Search file contents inside a directory or single file using full Rust regular expression syntax while respecting the repository's `.gitignore`, with optional filename filters and surrounding context lines. Returns workspace-relative `/` paths when inside `workspace_dir`. To search multiple directories in parallel, issue multiple `grep_search` calls in the same turn, or use an alternation regex (e.g., `foo|bar`). Skips binary files and files larger than 10 MB; caps output at 100 matches by default."
}

/// Cross-provider JSON Schema for `grep_search` (zero `oneOf` or `default`).
#[must_use]
pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "pattern": {
                "type": "string",
                "description": "Rust regular expression pattern to search for."
            },
            "path": {
                "type": "string",
                "description": "Optional file or directory path to search (defaults to '.' / workspace_dir if omitted)."
            },
            "include": {
                "type": "string",
                "description": "Optional filename glob filter (e.g., '*.rs', '*.ts')."
            },
            "case_sensitive": {
                "type": "boolean",
                "description": "Whether regex matching is case-sensitive (defaults to true if omitted)."
            },
            "context_lines": {
                "type": "integer",
                "minimum": 0,
                "maximum": 10,
                "description": "Number of lines to include before and after each match (defaults to 2, max 10)."
            },
            "max_results": {
                "type": "integer",
                "minimum": 1,
                "maximum": 500,
                "description": "Maximum total matches returned (defaults to 100, max 500)."
            }
        },
        "required": ["pattern"]
    })
}

/// Validates raw JSON arguments into [`GrepSearchArgs`].
pub fn parse_args(input: &Value) -> std::result::Result<GrepSearchArgs, (String, String)> {
    const EXAMPLE: &str =
        r#"Example: {"pattern": "SessionRunner", "path": "crates/operon-rs/src", "include": "*.rs"}"#;

    if !input.is_object() {
        return Err((
            "Tool input must be a JSON object with a 'pattern' string.".to_string(),
            EXAMPLE.to_string(),
        ));
    }

    let raw: RawGrepSearchArgs = serde_json::from_value(input.clone()).map_err(|err| {
        (
            format!("Failed to parse 'grep_search' arguments: {err}"),
            EXAMPLE.to_string(),
        )
    })?;

    let pattern = match raw.pattern {
        Some(Value::String(s)) if !s.is_empty() => s,
        Some(Value::String(_)) => {
            return Err((
                "Field 'pattern' must not be empty.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
        Some(_) => {
            return Err((
                "Field 'pattern' must be a string.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
        None => {
            return Err((
                "Missing required field 'pattern'.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
    };

    let path = match raw.path {
        None | Some(Value::Null) => ".".to_string(),
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                ".".to_string()
            } else {
                trimmed.to_string()
            }
        }
        Some(_) => {
            return Err((
                "Field 'path' must be a string.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
    };

    let include = match raw.include {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        Some(_) => {
            return Err((
                "Field 'include' must be a glob string.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
    };

    let case_sensitive = match raw.case_sensitive {
        None | Some(Value::Null) => true,
        Some(Value::Bool(b)) => b,
        Some(_) => {
            return Err((
                "Field 'case_sensitive' must be a boolean.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
    };

    let context_lines = parse_bounded_usize(
        raw.context_lines,
        "context_lines",
        0,
        MAX_GREP_CONTEXT_LINES,
        DEFAULT_GREP_CONTEXT_LINES,
        EXAMPLE,
    )?;

    let max_results = parse_bounded_usize(
        raw.max_results,
        "max_results",
        1,
        MAX_GREP_MAX_RESULTS,
        DEFAULT_GREP_MAX_RESULTS,
        EXAMPLE,
    )?;

    Ok(GrepSearchArgs {
        pattern,
        path,
        include,
        case_sensitive,
        context_lines,
        max_results,
    })
}

fn parse_bounded_usize(
    val: Option<Value>,
    field: &str,
    min: u64,
    max: u64,
    default_val: usize,
    example: &str,
) -> std::result::Result<usize, (String, String)> {
    match val {
        None | Some(Value::Null) => Ok(default_val),
        Some(Value::Number(n)) => {
            let Some(num) = n.as_u64() else {
                return Err((
                    format!("Field '{field}' must be an integer between {min} and {max}."),
                    example.to_string(),
                ));
            };
            if !(min..=max).contains(&num) {
                return Err((
                    format!("Field '{field}' out of range: got {num}, expected {min}..={max}."),
                    example.to_string(),
                ));
            }
            Ok(num as usize)
        }
        Some(_) => Err((
            format!("Field '{field}' must be an integer between {min} and {max}."),
            example.to_string(),
        )),
    }
}
