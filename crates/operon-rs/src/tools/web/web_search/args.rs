//! JSON Schema definition and deterministic Rust argument validation for `web_search`.
//!
//! Rules:
//! - Zero `oneOf` or `default` keys in the JSON Schema so Google Gemini and small
//!   local models accept the schema without errors.
//! - Bounds (`1..=15` for `max_results`, defaulting to `8`) are enforced strictly in Rust.

use serde::Deserialize;
use serde_json::{Value, json};

/// Default number of DuckDuckGo search results when `max_results` is omitted.
pub const DEFAULT_WEB_SEARCH_RESULTS: usize = 8;

/// Hard minimum allowed for `max_results`.
pub const MIN_WEB_SEARCH_RESULTS: u64 = 1;

/// Hard maximum allowed for `max_results`.
pub const MAX_WEB_SEARCH_RESULTS: u64 = 15;

/// Validated arguments for invoking `web_search`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebSearchArgs {
    /// Non-empty search query string.
    pub query: String,
    /// Number of ranked results to return (`1..=15`, default `8`).
    pub max_results: usize,
}

#[derive(Debug, Deserialize)]
struct RawWebSearchArgs {
    query: Option<Value>,
    max_results: Option<Value>,
}

/// Returns the LLM-facing tool description for `web_search` (`docs/TOOLS-AND-RESEARCH.md`).
#[must_use]
pub fn tool_description() -> &'static str {
    "Search the live web via DuckDuckGo (zero API key required) and return ranked results with titles, URLs, and snippets. Use focused, high-signal search queries. In AI Research mode, results are automatically registered into the session source list with `[1]`, `[2]` indices that you can cite inline as `[[1]]`, `[[2]]` or inspect deeply with `web_fetch`."
}

/// Returns the cross-provider JSON Schema for `web_search` (no `oneOf` or `default`).
#[must_use]
pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "query": {
                "type": "string",
                "description": "Search query string."
            },
            "max_results": {
                "type": "integer",
                "minimum": 1,
                "maximum": 15,
                "description": "Maximum number of search results to return (defaults to 8 if omitted, ceiling 15)."
            }
        },
        "required": ["query"]
    })
}

/// Validates raw JSON tool arguments into a typed [`WebSearchArgs`].
///
/// Returns `(what_failed, how_to_fix)` so the dispatcher can format the 3-part
/// self-correcting error banner without leaking raw `serde_json` internals.
pub fn parse_args(input: &Value) -> std::result::Result<WebSearchArgs, (String, String)> {
    const EXAMPLE: &str = r#"Example: {"query": "Tauri v2 Android IPC", "max_results": 8}"#;

    if !input.is_object() {
        return Err((
            "Tool input must be a JSON object with a 'query' string field.".to_string(),
            EXAMPLE.to_string(),
        ));
    }

    let raw: RawWebSearchArgs = serde_json::from_value(input.clone()).map_err(|err| {
        (
            format!("Failed to read 'web_search' arguments: {err}"),
            EXAMPLE.to_string(),
        )
    })?;

    // Validate required `query` string (must be a string and non-blank after trimming).
    let query = match raw.query {
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                return Err((
                    "Field 'query' must not be empty or whitespace-only.".to_string(),
                    EXAMPLE.to_string(),
                ));
            }
            trimmed.to_string()
        }
        Some(_) => {
            return Err((
                "Field 'query' must be a string.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
        None => {
            return Err((
                "Missing required field 'query'.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
    };

    // Validate optional `max_results` integer (`1..=15`, defaulting to 8).
    let max_results = match raw.max_results {
        None | Some(Value::Null) => DEFAULT_WEB_SEARCH_RESULTS,
        Some(Value::Number(n)) => {
            let Some(val) = n.as_u64() else {
                return Err((
                    format!(
                        "Field 'max_results' must be an integer between {MIN_WEB_SEARCH_RESULTS} and {MAX_WEB_SEARCH_RESULTS} (got {n})."
                    ),
                    EXAMPLE.to_string(),
                ));
            };
            if !(MIN_WEB_SEARCH_RESULTS..=MAX_WEB_SEARCH_RESULTS).contains(&val) {
                return Err((
                    format!(
                        "Field 'max_results' out of range: got {val}, expected {MIN_WEB_SEARCH_RESULTS}..={MAX_WEB_SEARCH_RESULTS}."
                    ),
                    EXAMPLE.to_string(),
                ));
            }
            val as usize
        }
        Some(_) => {
            return Err((
                format!(
                    "Field 'max_results' must be an integer between {MIN_WEB_SEARCH_RESULTS} and {MAX_WEB_SEARCH_RESULTS}."
                ),
                EXAMPLE.to_string(),
            ));
        }
    };

    Ok(WebSearchArgs { query, max_results })
}
