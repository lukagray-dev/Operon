//! JSON Schema and argument validation for `browser_snapshot`.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::tools::browser::parse_optional_tab_id;

/// Default maximum snapshot output characters (`15,000`).
pub const DEFAULT_SNAPSHOT_MAX_CHARS: usize = 15_000;
/// Minimum allowed `max_chars`.
pub const MIN_SNAPSHOT_MAX_CHARS: u64 = 1_000;
/// Maximum allowed `max_chars`.
pub const MAX_SNAPSHOT_MAX_CHARS: u64 = 50_000;

/// Validated arguments for invoking `browser_snapshot`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserSnapshotArgs {
    /// Optional target tab ID (`None` = active tab).
    pub tab_id: Option<i64>,
    /// Maximum character budget for page text and tree output (`1000..=50000`).
    pub max_chars: usize,
    /// Whether to attach a viewport PNG/JPEG screenshot when the active model supports vision.
    pub include_screenshot: bool,
}

#[derive(Debug, Deserialize)]
struct RawBrowserSnapshotArgs {
    tab_id: Option<Value>,
    max_chars: Option<Value>,
    include_screenshot: Option<Value>,
}

/// LLM-facing tool description (`docs/TOOLS-AND-RESEARCH.md` §4.3).
#[must_use]
pub fn tool_description() -> &'static str {
    "Capture the current page's readable text content and interactive accessibility tree with short element references (`[e1]`, `[e2]`, ...). Always call this before `browser_click` or `browser_fill` so you have up-to-date element refs. Set `include_screenshot: true` only when visual layout inspection is required and the active model supports vision."
}

/// Cross-provider JSON Schema for `browser_snapshot` (zero `oneOf` or `default`).
#[must_use]
pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "tab_id": {
                "type": "integer",
                "description": "Optional target tab ID (defaults to the active tab if omitted)."
            },
            "max_chars": {
                "type": "integer",
                "minimum": 1000,
                "maximum": 50000,
                "description": "Maximum characters of page text and tree output (defaults to 15,000 if omitted, max 50,000)."
            },
            "include_screenshot": {
                "type": "boolean",
                "description": "Whether to attach a viewport PNG screenshot for vision-capable models (defaults to false if omitted)."
            }
        }
    })
}

/// Validates raw JSON arguments into [`BrowserSnapshotArgs`].
pub fn parse_args(input: &Value) -> std::result::Result<BrowserSnapshotArgs, (String, String)> {
    const EXAMPLE: &str = r#"Example: {"max_chars": 15000, "include_screenshot": false}"#;

    if !input.is_object() {
        return Err((
            "Tool input must be a JSON object.".to_string(),
            EXAMPLE.to_string(),
        ));
    }

    let raw: RawBrowserSnapshotArgs = serde_json::from_value(input.clone()).map_err(|err| {
        (
            format!("Failed to parse 'browser_snapshot' arguments: {err}"),
            EXAMPLE.to_string(),
        )
    })?;

    let tab_id = parse_optional_tab_id(raw.tab_id.as_ref(), EXAMPLE)?;

    let max_chars = match raw.max_chars {
        None | Some(Value::Null) => DEFAULT_SNAPSHOT_MAX_CHARS,
        Some(Value::Number(n)) => {
            let Some(val) = n.as_u64() else {
                return Err((
                    format!(
                        "Field 'max_chars' must be an integer between {MIN_SNAPSHOT_MAX_CHARS} and {MAX_SNAPSHOT_MAX_CHARS}."
                    ),
                    EXAMPLE.to_string(),
                ));
            };
            if !(MIN_SNAPSHOT_MAX_CHARS..=MAX_SNAPSHOT_MAX_CHARS).contains(&val) {
                return Err((
                    format!(
                        "Field 'max_chars' out of range: got {val}, expected {MIN_SNAPSHOT_MAX_CHARS}..={MAX_SNAPSHOT_MAX_CHARS}."
                    ),
                    EXAMPLE.to_string(),
                ));
            }
            val as usize
        }
        Some(_) => {
            return Err((
                format!(
                    "Field 'max_chars' must be an integer between {MIN_SNAPSHOT_MAX_CHARS} and {MAX_SNAPSHOT_MAX_CHARS}."
                ),
                EXAMPLE.to_string(),
            ));
        }
    };

    let include_screenshot = match raw.include_screenshot {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => b,
        Some(_) => {
            return Err((
                "Field 'include_screenshot' must be a boolean.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
    };

    Ok(BrowserSnapshotArgs {
        tab_id,
        max_chars,
        include_screenshot,
    })
}
