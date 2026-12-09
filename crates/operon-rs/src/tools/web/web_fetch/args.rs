//! JSON Schema definition and deterministic Rust argument validation for `web_fetch`.
//!
//! Rules:
//! - Zero `oneOf` or `default` keys in the JSON Schema (Gemini/small-model compatibility).
//! - Bounds (`1000..=50000` for `max_chars`, defaulting to `15000`) are enforced in Rust.

use serde::Deserialize;
use serde_json::{Value, json};

/// Default Markdown character limit when `max_chars` is omitted.
pub const DEFAULT_WEB_FETCH_MAX_CHARS: usize = 15_000;

/// Minimum allowed `max_chars` value.
pub const MIN_WEB_FETCH_MAX_CHARS: u64 = 1_000;

/// Maximum allowed `max_chars` value.
pub const MAX_WEB_FETCH_MAX_CHARS: u64 = 50_000;

/// Validated arguments for invoking `web_fetch`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebFetchArgs {
    /// Target HTTP or HTTPS URL string.
    pub url: String,
    /// Maximum Markdown characters to return (`1000..=50000`, default `15000`).
    pub max_chars: usize,
}

#[derive(Debug, Deserialize)]
struct RawWebFetchArgs {
    url: Option<Value>,
    max_chars: Option<Value>,
}

/// Returns the LLM-facing tool description for `web_fetch` (`docs/TOOLS-AND-RESEARCH.md`).
#[must_use]
pub fn tool_description() -> &'static str {
    "Fetch an HTTP or HTTPS URL and extract its main readable content as clean Markdown (stripping navigation bars, ads, scripts, and boilerplate). Use this after `web_search` or on user-provided URLs to verify primary documentation, specifications, or articles in full."
}

/// Returns the cross-provider JSON Schema for `web_fetch` (no `oneOf` or `default`).
#[must_use]
pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "url": {
                "type": "string",
                "description": "HTTP or HTTPS URL to fetch."
            },
            "max_chars": {
                "type": "integer",
                "minimum": 1000,
                "maximum": 50000,
                "description": "Maximum Markdown characters to return (defaults to 15,000 if omitted, max 50,000)."
            }
        },
        "required": ["url"]
    })
}

/// Validates raw JSON tool arguments into a typed [`WebFetchArgs`].
///
/// Returns `(what_failed, how_to_fix)` on failure for 3-part error formatting.
pub fn parse_args(input: &Value) -> std::result::Result<WebFetchArgs, (String, String)> {
    const EXAMPLE: &str =
        r#"Example: {"url": "https://v2.tauri.app/concept/inter-process-communication/", "max_chars": 15000}"#;

    if !input.is_object() {
        return Err((
            "Tool input must be a JSON object with a 'url' string field.".to_string(),
            EXAMPLE.to_string(),
        ));
    }

    let raw: RawWebFetchArgs = serde_json::from_value(input.clone()).map_err(|err| {
        (
            format!("Failed to read 'web_fetch' arguments: {err}"),
            EXAMPLE.to_string(),
        )
    })?;

    let url = match raw.url {
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                return Err((
                    "Field 'url' must not be empty.".to_string(),
                    EXAMPLE.to_string(),
                ));
            }
            trimmed.to_string()
        }
        Some(_) => {
            return Err((
                "Field 'url' must be a string.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
        None => {
            return Err((
                "Missing required field 'url'.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
    };

    let max_chars = match raw.max_chars {
        None | Some(Value::Null) => DEFAULT_WEB_FETCH_MAX_CHARS,
        Some(Value::Number(n)) => {
            let Some(val) = n.as_u64() else {
                return Err((
                    format!(
                        "Field 'max_chars' must be an integer between {MIN_WEB_FETCH_MAX_CHARS} and {MAX_WEB_FETCH_MAX_CHARS} (got {n})."
                    ),
                    EXAMPLE.to_string(),
                ));
            };
            if !(MIN_WEB_FETCH_MAX_CHARS..=MAX_WEB_FETCH_MAX_CHARS).contains(&val) {
                return Err((
                    format!(
                        "Field 'max_chars' out of range: got {val}, expected {MIN_WEB_FETCH_MAX_CHARS}..={MAX_WEB_FETCH_MAX_CHARS}."
                    ),
                    EXAMPLE.to_string(),
                ));
            }
            val as usize
        }
        Some(_) => {
            return Err((
                format!(
                    "Field 'max_chars' must be an integer between {MIN_WEB_FETCH_MAX_CHARS} and {MAX_WEB_FETCH_MAX_CHARS}."
                ),
                EXAMPLE.to_string(),
            ));
        }
    };

    Ok(WebFetchArgs { url, max_chars })
}
