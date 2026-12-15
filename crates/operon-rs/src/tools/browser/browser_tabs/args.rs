//! JSON Schema and argument validation for `browser_tabs`.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::tools::browser::{BrowserTabsAction, parse_required_tab_id};

/// Validated arguments for invoking `browser_tabs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserTabsArgs {
    /// Tab management action to execute.
    pub action: BrowserTabsAction,
}

#[derive(Debug, Deserialize)]
struct RawBrowserTabsArgs {
    action: Option<Value>,
    tab_id: Option<Value>,
    url: Option<Value>,
}

/// LLM-facing tool description (`docs/TOOLS-AND-RESEARCH.md` §4.1).
#[must_use]
pub fn tool_description() -> &'static str {
    "Inspect or manage open browser tabs (`\"list\"`, `\"switch\"`, `\"open\"`, or `\"close\"`). Always call `\"list\"` first before switching to or closing an unfamiliar tab ID. For `\"open\"`, pass an HTTP(S) `url`; for `\"switch\"` or `\"close\"`, pass the numeric `tab_id` returned by `\"list\"`."
}

/// Cross-provider JSON Schema for `browser_tabs` (zero `oneOf` or `default`).
#[must_use]
pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "action": {
                "type": "string",
                "enum": ["list", "switch", "open", "close"],
                "description": "Tab action to perform."
            },
            "tab_id": {
                "type": "integer",
                "description": "Target tab ID (required for 'switch' and 'close')."
            },
            "url": {
                "type": "string",
                "description": "HTTP or HTTPS URL to open in a new tab (used when action='open')."
            }
        },
        "required": ["action"]
    })
}

/// Validates raw JSON arguments into [`BrowserTabsArgs`].
pub fn parse_args(input: &Value) -> std::result::Result<BrowserTabsArgs, (String, String)> {
    const EXAMPLE: &str =
        r#"Example: {"action": "list"} or {"action": "open", "url": "https://example.com"}"#;

    if !input.is_object() {
        return Err((
            "Tool input must be a JSON object with an 'action' field.".to_string(),
            EXAMPLE.to_string(),
        ));
    }

    let raw: RawBrowserTabsArgs = serde_json::from_value(input.clone()).map_err(|err| {
        (
            format!("Failed to parse 'browser_tabs' arguments: {err}"),
            EXAMPLE.to_string(),
        )
    })?;

    let action_str = match raw.action {
        Some(Value::String(s)) => s.trim().to_ascii_lowercase(),
        Some(_) => {
            return Err((
                "Field 'action' must be a string ('list', 'switch', 'open', or 'close')."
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
        "list" => BrowserTabsAction::List,
        "switch" => {
            let tab_id = parse_required_tab_id(raw.tab_id.as_ref(), "switch", EXAMPLE)?;
            BrowserTabsAction::Switch { tab_id }
        }
        "close" => {
            let tab_id = parse_required_tab_id(raw.tab_id.as_ref(), "close", EXAMPLE)?;
            BrowserTabsAction::Close { tab_id }
        }
        "open" => {
            let url = match raw.url {
                Some(Value::String(s)) => s,
                Some(_) => {
                    return Err((
                        "Field 'url' must be an HTTP(S) URL string when action='open'.".to_string(),
                        EXAMPLE.to_string(),
                    ));
                }
                None => {
                    return Err((
                        "Field 'url' is required when action='open'.".to_string(),
                        EXAMPLE.to_string(),
                    ));
                }
            };
            BrowserTabsAction::Open { url }
        }
        other => {
            return Err((
                format!("Invalid action '{other}': expected 'list', 'switch', 'open', or 'close'."),
                EXAMPLE.to_string(),
            ));
        }
    };

    Ok(BrowserTabsArgs { action })
}
