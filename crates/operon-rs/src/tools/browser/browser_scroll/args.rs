//! JSON Schema and argument validation for `browser_scroll`.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::tools::browser::{BrowserScrollDirection, normalize_element_ref, parse_optional_tab_id};

/// Validated arguments for invoking `browser_scroll`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserScrollArgs {
    /// Target scroll direction (`up`, `down`, `top`, `bottom`).
    pub direction: BrowserScrollDirection,
    /// Optional scrollable container element ref (`None` = main page).
    pub r#ref: Option<String>,
    /// Optional target tab ID (`None` = active tab).
    pub tab_id: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct RawBrowserScrollArgs {
    direction: Option<Value>,
    #[serde(rename = "ref")]
    element_ref: Option<Value>,
    tab_id: Option<Value>,
}

/// LLM-facing tool description (`docs/TOOLS-AND-RESEARCH.md` §4.6).
#[must_use]
pub fn tool_description() -> &'static str {
    "Scroll the active browser viewport (or a specific scrollable element ref) `\"up\"`, `\"down\"`, `\"top\"`, or `\"bottom\"` to reveal additional content or trigger lazy-loaded sections."
}

/// Cross-provider JSON Schema for `browser_scroll` (zero `oneOf` or `default`).
#[must_use]
pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "direction": {
                "type": "string",
                "enum": ["up", "down", "top", "bottom"],
                "description": "Scroll direction."
            },
            "ref": {
                "type": "string",
                "description": "Optional scrollable container ref from browser_snapshot (scrolls the main page if omitted)."
            },
            "tab_id": {
                "type": "integer",
                "description": "Optional target tab ID (defaults to the active tab if omitted)."
            }
        },
        "required": ["direction"]
    })
}

/// Validates raw JSON arguments into [`BrowserScrollArgs`].
pub fn parse_args(input: &Value) -> std::result::Result<BrowserScrollArgs, (String, String)> {
    const EXAMPLE: &str = r#"Example: {"direction": "down"}"#;

    if !input.is_object() {
        return Err((
            "Tool input must be a JSON object with a 'direction' field.".to_string(),
            EXAMPLE.to_string(),
        ));
    }

    let raw: RawBrowserScrollArgs = serde_json::from_value(input.clone()).map_err(|err| {
        (
            format!("Failed to parse 'browser_scroll' arguments: {err}"),
            EXAMPLE.to_string(),
        )
    })?;

    let direction = match raw.direction {
        Some(Value::String(s)) => match s.trim().to_ascii_lowercase().as_str() {
            "up" => BrowserScrollDirection::Up,
            "down" => BrowserScrollDirection::Down,
            "top" => BrowserScrollDirection::Top,
            "bottom" => BrowserScrollDirection::Bottom,
            other => {
                return Err((
                    format!(
                        "Invalid direction '{other}': expected 'up', 'down', 'top', or 'bottom'."
                    ),
                    EXAMPLE.to_string(),
                ));
            }
        },
        Some(_) => {
            return Err((
                "Field 'direction' must be a string ('up', 'down', 'top', or 'bottom')."
                    .to_string(),
                EXAMPLE.to_string(),
            ));
        }
        None => {
            return Err((
                "Missing required field 'direction'.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
    };

    let r#ref = match raw.element_ref {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => {
            if s.trim().is_empty() {
                None
            } else {
                Some(normalize_element_ref(&s).map_err(|msg| (msg, EXAMPLE.to_string()))?)
            }
        }
        Some(_) => {
            return Err((
                "Field 'ref' must be an element reference string (e.g., 'e4').".to_string(),
                EXAMPLE.to_string(),
            ));
        }
    };

    let tab_id = parse_optional_tab_id(raw.tab_id.as_ref(), EXAMPLE)?;

    Ok(BrowserScrollArgs {
        direction,
        r#ref,
        tab_id,
    })
}
