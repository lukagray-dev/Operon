//! JSON Schema and argument validation for `glob_search`.

use serde::Deserialize;
use serde_json::{Value, json};

/// Default match limit when `max_results` is omitted.
pub const DEFAULT_GLOB_MAX_RESULTS: usize = 100;

/// Minimum allowed `max_results`.
pub const MIN_GLOB_MAX_RESULTS: u64 = 1;

/// Maximum allowed `max_results`.
pub const MAX_GLOB_MAX_RESULTS: u64 = 1_000;

/// Validated arguments for `glob_search`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlobSearchArgs {
    /// Glob pattern (`*`, `**`, `?`, `[...]`).
    pub pattern: String,
    /// Optional base directory (`None` defaults to `workspace_dir`).
    pub path: Option<String>,
    /// Maximum returned paths (`1..=1000`, default `100`).
    pub max_results: usize,
}

#[derive(Debug, Deserialize)]
struct RawGlobSearchArgs {
    pattern: Option<Value>,
    path: Option<Value>,
    max_results: Option<Value>,
}

/// LLM-facing tool description (`docs/TOOLS-AND-RESEARCH.md` §2.3).
#[must_use]
pub fn tool_description() -> &'static str {
    "Find files and directories matching wildcard glob patterns (`*`, `**`, `?`, `[...]`) across the workspace while respecting the repository's `.gitignore` (omitting only `.git/` internal metadata; no hardcoded `target/` or `node_modules/` skips). Use this to locate files by name or extension across subdirectories before reading them. Returns alphabetically sorted relative paths with `/` separators (default 100 matches, ceiling 1,000)."
}

/// Cross-provider JSON Schema for `glob_search` (zero `oneOf` or `default`).
#[must_use]
pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "pattern": {
                "type": "string",
                "description": "Glob pattern supporting *, **, ?, and [...] syntax (e.g., '**/*.rs', 'src/**/*.tsx', '*.json')."
            },
            "path": {
                "type": "string",
                "description": "Base directory to search within (defaults to workspace_dir if omitted)."
            },
            "max_results": {
                "type": "integer",
                "minimum": 1,
                "maximum": 1000,
                "description": "Maximum number of matching paths to return (defaults to 100, ceiling 1000)."
            }
        },
        "required": ["pattern"]
    })
}

/// Validates raw JSON arguments into [`GlobSearchArgs`].
pub fn parse_args(input: &Value) -> std::result::Result<GlobSearchArgs, (String, String)> {
    const EXAMPLE: &str = r#"Example: {"pattern": "**/*.rs", "max_results": 100}"#;

    if !input.is_object() {
        return Err((
            "Tool input must be a JSON object with a 'pattern' string.".to_string(),
            EXAMPLE.to_string(),
        ));
    }

    let raw: RawGlobSearchArgs = serde_json::from_value(input.clone()).map_err(|err| {
        (
            format!("Failed to parse 'glob_search' arguments: {err}"),
            EXAMPLE.to_string(),
        )
    })?;

    let pattern = match raw.pattern {
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                return Err((
                    "Field 'pattern' must not be empty.".to_string(),
                    EXAMPLE.to_string(),
                ));
            }
            trimmed.to_string()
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
                "Field 'path' must be a string.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
    };

    let max_results = match raw.max_results {
        None | Some(Value::Null) => DEFAULT_GLOB_MAX_RESULTS,
        Some(Value::Number(n)) => {
            let Some(val) = n.as_u64() else {
                return Err((
                    format!(
                        "Field 'max_results' must be an integer between {MIN_GLOB_MAX_RESULTS} and {MAX_GLOB_MAX_RESULTS}."
                    ),
                    EXAMPLE.to_string(),
                ));
            };
            if !(MIN_GLOB_MAX_RESULTS..=MAX_GLOB_MAX_RESULTS).contains(&val) {
                return Err((
                    format!(
                        "Field 'max_results' out of range: got {val}, expected {MIN_GLOB_MAX_RESULTS}..={MAX_GLOB_MAX_RESULTS}."
                    ),
                    EXAMPLE.to_string(),
                ));
            }
            val as usize
        }
        Some(_) => {
            return Err((
                format!(
                    "Field 'max_results' must be an integer between {MIN_GLOB_MAX_RESULTS} and {MAX_GLOB_MAX_RESULTS}."
                ),
                EXAMPLE.to_string(),
            ));
        }
    };

    Ok(GlobSearchArgs {
        pattern,
        path,
        max_results,
    })
}
