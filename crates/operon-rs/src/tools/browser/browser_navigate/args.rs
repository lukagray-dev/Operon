//! JSON Schema and argument validation for `browser_navigate`.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::tools::browser::{BrowserNavigateAction, parse_optional_tab_id};

/// Validated arguments for invoking `browser_navigate`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserNavigateArgs {
    /// Navigation action (`goto`, `back`, `forward`, `reload`).
    pub action: BrowserNavigateAction,
    /// Optional target tab ID (`None` = active tab).
    pub tab_id: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct RawBrowserNavigateArgs {
    action: Option<Value>,
    url: Option<Value>,
    tab_id: Option<Value>,
}

/// LLM-facing tool description (`docs/TOOLS-AND-RESEARCH.md` §4.2).
#[must_use]
pub fn tool_description() -> &'static str {
    "Navigate the active (or specified) browser tab to an HTTP or HTTPS URL, or trigger browser history navigation (`\"back\"`, `\"forward\"`, `\"reload\"`). Waits briefly for the page DOM to settle before returning the updated URL and title. Call `browser_snapshot` afterward to inspect the new page content and element refs."
}

/// Cross-provider JSON Schema for `browser_navigate` (zero `oneOf` or `default`).
#[must_use]
pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "action": {
                "type": "string",
                "enum": ["goto", "back", "forward", "reload"],
                "description": "Navigation mode ('goto' requires `url`)."
            },
            "url": {
                "type": "string",
                "description": "Target HTTP or HTTPS URL when action='goto'."
            },
            "tab_id": {
                "type": "integer",
                "description": "Optional target tab ID (defaults to the active tab if omitted)."
            }
        },
        "required": ["action"]
    })
}

/// Validates raw JSON arguments into [`BrowserNavigateArgs`].
pub fn parse_args(input: &Value) -> std::result::Result<BrowserNavigateArgs, (String, String)> {
    const EXAMPLE: &str =
        r#"Example: {"action": "goto", "url": "https://doc.rust-lang.org/book/"}"#;

    if !input.is_object() {
        return Err((
            "Tool input must be a JSON object with an 'action' field.".to_string(),
            EXAMPLE.to_string(),
        ));
    }

    let raw: RawBrowserNavigateArgs = serde_json::from_value(input.clone()).map_err(|err| {
        (
            format!("Failed to parse 'browser_navigate' arguments: {err}"),
            EXAMPLE.to_string(),
        )
    })?;

    let tab_id = parse_optional_tab_id(raw.tab_id.as_ref(), EXAMPLE)?;

    let action_str = match raw.action {
        Some(Value::String(s)) => s.trim().to_ascii_lowercase(),
        Some(_) => {
            return Err((
                "Field 'action' must be a string ('goto', 'back', 'forward', or 'reload')."
                    .to_string(),
                EXAMPLE.to_string(),
            ));
        }
        None => {
            return Err((
                "Missing required field 'action'.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
    };

    let action = match action_str.as_str() {
        "goto" => {
            let url = match raw.url {
                Some(Value::String(s)) => s,
                Some(_) => {
                    return Err((
                        "Field 'url' must be a string when action='goto'.".to_string(),
                        EXAMPLE.to_string(),
                    ));
                }
                None => {
                    return Err((
                        "Field 'url' is required when action='goto'.".to_string(),
                        EXAMPLE.to_string(),
                    ));
                }
            };
            BrowserNavigateAction::Goto { url }
        }
        "back" => BrowserNavigateAction::Back,
        "forward" => BrowserNavigateAction::Forward,
        "reload" => BrowserNavigateAction::Reload,
        other => {
            return Err((
                format!(
                    "Invalid action '{other}': expected 'goto', 'back', 'forward', or 'reload'."
                ),
                EXAMPLE.to_string(),
            ));
        }
    };

    Ok(BrowserNavigateArgs { action, tab_id })
}
