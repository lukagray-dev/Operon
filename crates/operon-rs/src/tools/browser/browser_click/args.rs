//! JSON Schema and argument validation for `browser_click`.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::tools::browser::{normalize_element_ref, parse_optional_tab_id};

/// Validated arguments for invoking `browser_click`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserClickArgs {
    /// Normalized element ref (`"e5"`).
    pub r#ref: String,
    /// Optional target tab ID (`None` = active tab).
    pub tab_id: Option<i64>,
    /// Whether to press Enter after focusing/clicking.
    pub press_enter: bool,
}

#[derive(Debug, Deserialize)]
struct RawBrowserClickArgs {
    #[serde(rename = "ref")]
    element_ref: Option<Value>,
    tab_id: Option<Value>,
    press_enter: Option<Value>,
}

/// LLM-facing tool description (`docs/TOOLS-AND-RESEARCH.md` §4.4).
#[must_use]
pub fn tool_description() -> &'static str {
    "Click, focus, or toggle an interactive browser element using its `[eN]` reference from the latest `browser_snapshot` (e.g., `\"e5\"`). Optionally set `press_enter: true` to submit immediately after focusing/activating. Re-run `browser_snapshot` if the click triggers a navigation or DOM change."
}

/// Cross-provider JSON Schema for `browser_click` (zero `oneOf` or `default`).
#[must_use]
pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "ref": {
                "type": "string",
                "description": "Element reference ID from the latest browser_snapshot (e.g., 'e5')."
            },
            "tab_id": {
                "type": "integer",
                "description": "Optional target tab ID (defaults to the active tab if omitted)."
            },
            "press_enter": {
                "type": "boolean",
                "description": "Whether to send an Enter key press after clicking (defaults to false if omitted)."
            }
        },
        "required": ["ref"]
    })
}

/// Validates raw JSON arguments into [`BrowserClickArgs`].
pub fn parse_args(input: &Value) -> std::result::Result<BrowserClickArgs, (String, String)> {
    const EXAMPLE: &str = r#"Example: {"ref": "e5", "press_enter": false}"#;

    if !input.is_object() {
        return Err((
            "Tool input must be a JSON object with a 'ref' field.".to_string(),
            EXAMPLE.to_string(),
        ));
    }

    let raw: RawBrowserClickArgs = serde_json::from_value(input.clone()).map_err(|err| {
        (
            format!("Failed to parse 'browser_click' arguments: {err}"),
            EXAMPLE.to_string(),
        )
    })?;

    let raw_ref = match raw.element_ref {
        Some(Value::String(s)) => s,
        Some(_) => {
            return Err((
                "Field 'ref' must be an element reference string (e.g., 'e5').".to_string(),
                EXAMPLE.to_string(),
            ));
        }
        None => {
            return Err((
                "Missing required field 'ref'.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
    };
    let r#ref = normalize_element_ref(&raw_ref).map_err(|msg| (msg, EXAMPLE.to_string()))?;

    let tab_id = parse_optional_tab_id(raw.tab_id.as_ref(), EXAMPLE)?;

    let press_enter = match raw.press_enter {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => b,
        Some(_) => {
            return Err((
                "Field 'press_enter' must be a boolean.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
    };

    Ok(BrowserClickArgs {
        r#ref,
        tab_id,
        press_enter,
    })
}
