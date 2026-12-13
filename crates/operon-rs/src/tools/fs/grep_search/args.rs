//! JSON Schema and argument validation for `grep_search`.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::tools::shared::coerce_optional_json_array;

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
    /// Optional target files or directories (defaults to `["."]` in `workspace_dir`).
    pub paths: Vec<String>,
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
    paths: Option<Value>,
    include: Option<Value>,
    case_sensitive: Option<Value>,
    context_lines: Option<Value>,
    max_results: Option<Value>,
}

/// LLM-facing tool description (`docs/TOOLS-AND-RESEARCH.md` §2.4).
#[must_use]
pub fn tool_description() -> &'static str {
    "Search file contents across one or multiple directories/files using full Rust regular expression syntax with `.gitignore` awareness, optional filename filters, and surrounding context lines. Prefer passing multiple targets in `paths` (e.g., `[\"src\", \"tests\"]`) or an alternation regex (e.g., `foo|bar`) in a single call instead of running separate searches one directory or keyword at a time. Skips binary files and files larger than 10 MB; caps output at 100 matches by default."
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
            "paths": {
                "type": "array",
                "items": { "type": "string" },
                "minItems": 1,
                "description": "One or more file or directory paths to search (defaults to ['.'] / workspace_dir if omitted)."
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
    const EXAMPLE: &str = r#"Example: {"pattern": "SessionRunner", "paths": ["crates/operon-rs/src"], "include": "*.rs"}"#;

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

    let paths = match coerce_optional_json_array(
        raw.paths.as_ref(),
        "paths",
        "Field 'paths' must be an array of strings.",
    )
    .map_err(|msg| (msg, EXAMPLE.to_string()))?
    {
        None => vec![".".to_string()],
        Some(arr) => {
            if arr.is_empty() {
                return Err((
                    "Field 'paths' must contain at least 1 entry when provided.".to_string(),
                    EXAMPLE.to_string(),
                ));
            }
            let mut out = Vec::with_capacity(arr.len());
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
                out.push(trimmed.to_string());
            }
            out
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
        paths,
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
