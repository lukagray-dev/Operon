//! JSON Schema and argument validation for `memory_search`.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::tools::fs::grep_search::args::{DEFAULT_GREP_CONTEXT_LINES, MAX_GREP_CONTEXT_LINES};

/// Validated arguments for `memory_search`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemorySearchArgs {
    /// Rust regular expression or keyword pattern.
    pub pattern: String,
    /// Case-sensitivity flag (`false` by default per `docs/TOOLS-AND-RESEARCH.md` §3.4.3).
    pub case_sensitive: bool,
    /// Context lines before/after each match (`0..=10`, default `2`).
    pub context_lines: usize,
}

#[derive(Debug, Deserialize)]
struct RawMemorySearchArgs {
    pattern: Option<Value>,
    case_sensitive: Option<Value>,
    context_lines: Option<Value>,
}

/// LLM-facing tool description (`docs/TOOLS-AND-RESEARCH.md` §3.4.3).
#[must_use]
pub fn tool_description() -> &'static str {
    "Search across all Markdown files in Operon's persistent memory store using regex or keyword patterns (powered by Operon's internal `grep_search` engine). Use this to recall user preferences, project facts, or past notes before asking the user to repeat themselves."
}

/// Cross-provider JSON Schema for `memory_search` (zero `oneOf` or `default`).
#[must_use]
pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "pattern": {
                "type": "string",
                "description": "Regex or text pattern to search across memory Markdown files."
            },
            "case_sensitive": {
                "type": "boolean",
                "description": "Whether matching is case-sensitive (defaults to false if omitted)."
            },
            "context_lines": {
                "type": "integer",
                "minimum": 0,
                "maximum": 10,
                "description": "Context lines before and after each match (defaults to 2 if omitted, max 10)."
            }
        },
        "required": ["pattern"]
    })
}

/// Validates raw JSON arguments into [`MemorySearchArgs`].
pub fn parse_args(input: &Value) -> std::result::Result<MemorySearchArgs, (String, String)> {
    const EXAMPLE: &str = r#"Example: {"pattern": "rust|tauri", "case_sensitive": false}"#;

    if !input.is_object() {
        return Err((
            "Tool input must be a JSON object with a 'pattern' string.".to_string(),
            EXAMPLE.to_string(),
        ));
    }

    let raw: RawMemorySearchArgs = serde_json::from_value(input.clone()).map_err(|err| {
        (
            format!("Failed to parse 'memory_search' arguments: {err}"),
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

    let case_sensitive = match raw.case_sensitive {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => b,
        Some(_) => {
            return Err((
                "Field 'case_sensitive' must be a boolean.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
    };

    let context_lines = match raw.context_lines {
        None | Some(Value::Null) => DEFAULT_GREP_CONTEXT_LINES,
        Some(Value::Number(n)) => {
            let Some(val) = n.as_u64() else {
                return Err((
                    format!(
                        "Field 'context_lines' must be an integer between 0 and {MAX_GREP_CONTEXT_LINES}."
                    ),
                    EXAMPLE.to_string(),
                ));
            };
            if val > MAX_GREP_CONTEXT_LINES {
                return Err((
                    format!(
                        "Field 'context_lines' out of range: got {val}, expected 0..={MAX_GREP_CONTEXT_LINES}."
                    ),
                    EXAMPLE.to_string(),
                ));
            }
            val as usize
        }
        Some(_) => {
            return Err((
                format!(
                    "Field 'context_lines' must be an integer between 0 and {MAX_GREP_CONTEXT_LINES}."
                ),
                EXAMPLE.to_string(),
            ));
        }
    };

    Ok(MemorySearchArgs {
        pattern,
        case_sensitive,
        context_lines,
    })
}
