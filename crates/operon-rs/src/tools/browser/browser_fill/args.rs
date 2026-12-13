//! JSON Schema and argument validation for `browser_fill`.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::tools::browser::{BrowserFillField, normalize_element_ref, parse_optional_tab_id};
use crate::tools::shared::parse_required_json_array;

/// Validated arguments for invoking `browser_fill`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserFillArgs {
    /// Non-empty list of `{ ref, value }` field updates.
    pub fields: Vec<BrowserFillField>,
    /// Optional target tab ID (`None` = active tab).
    pub tab_id: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct RawBrowserFillArgs {
    fields: Option<Value>,
    tab_id: Option<Value>,
}

/// LLM-facing tool description (`docs/TOOLS-AND-RESEARCH.md` §4.5).
#[must_use]
pub fn tool_description() -> &'static str {
    "Fill one or multiple form inputs, textareas, or select dropdowns in a single batch call using `[eN]` element refs from the latest `browser_snapshot`. Always batch all related form fields together in `fields` instead of calling `browser_fill` one input at a time. Supports Owner autofill values injected from `config/profile.json`."
}

/// Cross-provider JSON Schema for `browser_fill` (zero `oneOf` or `default`).
#[must_use]
pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "fields": {
                "type": "array",
                "minItems": 1,
                "description": "One or more form field updates to apply sequentially.",
                "items": {
                    "type": "object",
                    "properties": {
                        "ref": {
                            "type": "string",
                            "description": "Element reference ID from browser_snapshot (e.g., 'e1')."
                        },
                        "value": {
                            "type": "string",
                            "description": "Text to enter or option label/value to select."
                        }
                    },
                    "required": ["ref", "value"]
                }
            },
            "tab_id": {
                "type": "integer",
                "description": "Optional target tab ID (defaults to the active tab if omitted)."
            }
        },
        "required": ["fields"]
    })
}

/// Validates raw JSON arguments into [`BrowserFillArgs`].
pub fn parse_args(input: &Value) -> std::result::Result<BrowserFillArgs, (String, String)> {
    const EXAMPLE: &str = r#"Example: {"fields": [{"ref": "e1", "value": "Alex Mercer"}, {"ref": "e2", "value": "alex@example.com"}]}"#;

    if !input.is_object() {
        return Err((
            "Tool input must be a JSON object with a 'fields' array.".to_string(),
            EXAMPLE.to_string(),
        ));
    }

    let raw: RawBrowserFillArgs = serde_json::from_value(input.clone()).map_err(|err| {
        (
            format!("Failed to parse 'browser_fill' arguments: {err}"),
            EXAMPLE.to_string(),
        )
    })?;

    let tab_id = parse_optional_tab_id(raw.tab_id.as_ref(), EXAMPLE)?;

    let raw_fields = parse_required_json_array(
        raw.fields.as_ref(),
        "fields",
        "Field 'fields' must contain at least 1 {ref, value} entry.",
        "Field 'fields' must be an array of {ref, value} objects.",
    )
    .map_err(|msg| (msg, EXAMPLE.to_string()))?;

    let mut fields = Vec::with_capacity(raw_fields.len());
    for (idx, item) in raw_fields.into_iter().enumerate() {
        let Some(obj) = item.as_object() else {
            return Err((
                format!("Element fields[{idx}] must be an object with 'ref' and 'value'."),
                EXAMPLE.to_string(),
            ));
        };
        let Some(raw_ref) = obj.get("ref").and_then(Value::as_str) else {
            return Err((
                format!("Element fields[{idx}].ref must be a string (e.g., 'e1')."),
                EXAMPLE.to_string(),
            ));
        };
        let norm_ref = normalize_element_ref(raw_ref).map_err(|msg| (msg, EXAMPLE.to_string()))?;

        let Some(val_str) = obj.get("value").and_then(Value::as_str) else {
            return Err((
                format!("Element fields[{idx}].value must be a string."),
                EXAMPLE.to_string(),
            ));
        };

        fields.push(BrowserFillField {
            r#ref: norm_ref,
            value: val_str.to_string(),
        });
    }

    Ok(BrowserFillArgs { fields, tab_id })
}
