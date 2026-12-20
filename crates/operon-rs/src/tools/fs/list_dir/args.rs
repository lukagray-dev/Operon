//! JSON Schema and argument validation for `list_dir`.

use serde::Deserialize;
use serde_json::{Value, json};

/// Default traversal depth when omitted.
pub const DEFAULT_LIST_DIR_DEPTH: usize = 1;

/// Minimum allowed traversal depth.
pub const MIN_LIST_DIR_DEPTH: u64 = 1;

/// Maximum allowed traversal depth.
pub const MAX_LIST_DIR_DEPTH: u64 = 10;

/// Validated arguments for `list_dir`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListDirArgs {
    /// Target directory path (`None` defaults to `workspace_dir`).
    pub path: Option<String>,
    /// Traversal depth (`1..=10`, default `1`).
    pub depth: usize,
}

#[derive(Debug, Deserialize)]
struct RawListDirArgs {
    path: Option<Value>,
    depth: Option<Value>,
}

/// LLM-facing description (`docs/TOOLS-AND-RESEARCH.md` §2.2).
#[must_use]
pub fn tool_description() -> &'static str {
    "List files and subdirectories inside a directory with `[DIR]` / `[FILE]` type tags and human-readable sizes (`B`, `KB`, `MB`, `GB`), respecting the repository's `.gitignore` (omitting only `.git/` internal metadata; no hardcoded `target/` or `node_modules/` skips). Use `depth` (1 to 10; defaults to 1) to inspect folder trees instead of traversing one level at a time. Capped at 1,000 entries. Use `glob_search` to match files by wildcard pattern."
}

/// Cross-provider JSON Schema for `list_dir` (zero `oneOf` or `default`).
#[must_use]
pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "path": {
                "type": "string",
                "description": "Relative or absolute directory path (defaults to workspace_dir if omitted)."
            },
            "depth": {
                "type": "integer",
                "minimum": 1,
                "maximum": 10,
                "description": "Traversal depth from 1 to 10 (defaults to 1 = immediate children only)."
            }
        }
    })
}

/// Validates raw JSON arguments into [`ListDirArgs`].
pub fn parse_args(input: &Value) -> std::result::Result<ListDirArgs, (String, String)> {
    const EXAMPLE: &str = r#"Example: {"path": "crates/operon-rs/src", "depth": 2}"#;

    if !input.is_object() {
        return Err((
            "Tool input must be a JSON object.".to_string(),
            EXAMPLE.to_string(),
        ));
    }

    let raw: RawListDirArgs = serde_json::from_value(input.clone()).map_err(|err| {
        (
            format!("Failed to parse 'list_dir' arguments: {err}"),
            EXAMPLE.to_string(),
        )
    })?;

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

    let depth = match raw.depth {
        None | Some(Value::Null) => DEFAULT_LIST_DIR_DEPTH,
        Some(Value::Number(n)) => {
            let Some(val) = n.as_u64() else {
                return Err((
                    format!(
                        "Field 'depth' must be an integer between {MIN_LIST_DIR_DEPTH} and {MAX_LIST_DIR_DEPTH}."
                    ),
                    EXAMPLE.to_string(),
                ));
            };
            if !(MIN_LIST_DIR_DEPTH..=MAX_LIST_DIR_DEPTH).contains(&val) {
                return Err((
                    format!(
                        "Field 'depth' out of range: got {val}, expected {MIN_LIST_DIR_DEPTH}..={MAX_LIST_DIR_DEPTH}."
                    ),
                    EXAMPLE.to_string(),
                ));
            }
            val as usize
        }
        Some(_) => {
            return Err((
                format!(
                    "Field 'depth' must be an integer between {MIN_LIST_DIR_DEPTH} and {MAX_LIST_DIR_DEPTH}."
                ),
                EXAMPLE.to_string(),
            ));
        }
    };

    Ok(ListDirArgs { path, depth })
}
