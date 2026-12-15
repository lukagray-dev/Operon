//! Shared tool-argument JSON recovery and array-coercion helpers.
//!
//! What this file does:
//! - Preserves exact JSON syntax errors when an LLM streams malformed `tool_calls`
//!   arguments instead of silently replacing them with `{}` (`parse_tool_arguments_json`).
//! - Surfaces clear 3-part `Invalid Arguments` banners before policy evaluation or dispatch
//!   (`check_malformed_tool_args`).
//! - Tolerantly unwraps stringified JSON arrays (e.g., `"operations": "[{...}]"`) and reports
//!   specific syntax errors when a stringified array itself is malformed.
//!
//! How it connects:
//! - Used by `context::normalize::assembler` when finalizing streamed tool calls.
//! - Used by `policy::path_guard`, `session::runner::tool_dispatch`, `tools::dispatcher`,
//!   and array-accepting tool `args.rs` parsers.

use serde_json::{Value, json};

use crate::tools::dispatcher::format_tool_error;

/// Sentinel object key storing raw invalid JSON when streamed tool arguments fail to parse.
pub const INVALID_JSON_ARGS_KEY: &str = "__operon_invalid_json_args";

/// Sentinel object key storing the `serde_json` parse error message for malformed tool args.
pub const INVALID_JSON_ERROR_KEY: &str = "__operon_json_parse_error";

/// Maximum excerpt length echoed back to the LLM when raw tool JSON fails to parse.
const MAX_RAW_ARGS_EXCERPT_CHARS: usize = 240;

/// Parses streamed `function.arguments` into a JSON object without silently discarding errors.
///
/// Strips an accidental markdown code-fence wrapper (` ```json ... ``` `) and unwraps one
/// level of double-encoded JSON object string if present. If parsing still fails (or the
/// top-level value is not an object), returns a marker object carrying both the parse error
/// and raw input so the dispatcher can return a self-correcting error to the model.
#[must_use]
pub fn parse_tool_arguments_json(raw: &str) -> Value {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return json!({});
    }

    let candidate = strip_markdown_json_fence(trimmed);
    match serde_json::from_str::<Value>(candidate) {
        Ok(Value::Object(map)) => Value::Object(map),
        Ok(Value::String(inner)) => {
            let inner_trimmed = strip_markdown_json_fence(inner.trim());
            if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(inner_trimmed) {
                Value::Object(map)
            } else {
                malformed_args_marker(
                    raw,
                    "Tool arguments decoded to a string instead of a JSON object.",
                )
            }
        }
        Ok(_) => malformed_args_marker(raw, "Tool arguments must be a JSON object."),
        Err(err) => malformed_args_marker(raw, &err.to_string()),
    }
}

/// Returns a 3-part `Invalid Arguments` banner if `input` was flagged by
/// [`parse_tool_arguments_json`] as unparseable JSON.
#[must_use]
pub fn check_malformed_tool_args(tool_name: &str, input: &Value) -> Option<String> {
    let err_msg = input.get(INVALID_JSON_ERROR_KEY).and_then(Value::as_str)?;
    let raw_excerpt: String = input
        .get(INVALID_JSON_ARGS_KEY)
        .and_then(Value::as_str)
        .unwrap_or("")
        .chars()
        .take(MAX_RAW_ARGS_EXCERPT_CHARS)
        .collect();

    Some(format_tool_error(
        "Invalid Arguments",
        tool_name,
        &format!("Could not parse '{tool_name}' arguments as valid JSON: {err_msg}"),
        &format!("Raw streamed arguments excerpt: {raw_excerpt}"),
        "Re-issue the tool call with strictly valid JSON matching the schema (escape quotes/newlines cleanly and avoid trailing commas).",
    ))
}

/// Validates a required JSON array field, unwrapping a valid stringified JSON array if
/// the model double-encoded it (e.g., `"operations": "[{...}]"`).
pub fn parse_required_json_array(
    field: Option<&Value>,
    field_name: &str,
    empty_msg: &str,
    non_array_msg: &str,
) -> std::result::Result<Vec<Value>, String> {
    let Some(val) = field else {
        return Err(format!("Missing required field '{field_name}'."));
    };
    let Some(items) = coerce_json_array_impl(val, field_name, non_array_msg)? else {
        return Err(format!("Missing required field '{field_name}'."));
    };
    if items.is_empty() {
        return Err(empty_msg.to_string());
    }
    Ok(items)
}

/// Coerces an optional array field (`Value::Array` or valid stringified `"[...]"` JSON array).
pub fn coerce_optional_json_array(
    field: Option<&Value>,
    field_name: &str,
    non_array_msg: &str,
) -> std::result::Result<Option<Vec<Value>>, String> {
    let Some(val) = field else {
        return Ok(None);
    };
    coerce_json_array_impl(val, field_name, non_array_msg)
}

/// Extracts array items from either a JSON array or a valid stringified JSON array for
/// read-only inspection (such as `policy::path_guard::extract_fs_tool_targets`).
#[must_use]
pub fn coerce_json_array_lenient(val: &Value) -> Option<Vec<Value>> {
    coerce_json_array_impl(val, "field", "not an array")
        .ok()
        .flatten()
}

fn coerce_json_array_impl(
    val: &Value,
    field_name: &str,
    non_array_msg: &str,
) -> std::result::Result<Option<Vec<Value>>, String> {
    match val {
        Value::Null => Ok(None),
        Value::Array(items) => Ok(Some(items.clone())),
        Value::String(raw) => {
            let trimmed = strip_markdown_json_fence(raw.trim());
            if !trimmed.starts_with('[') {
                return Err(non_array_msg.to_string());
            }
            match serde_json::from_str::<Value>(trimmed) {
                Ok(Value::Array(items)) => Ok(Some(items)),
                Ok(_) => Err(non_array_msg.to_string()),
                Err(err) => Err(format!(
                    "Field '{field_name}' was passed as a stringified JSON array with a syntax error ({err}); pass it directly as a valid JSON array."
                )),
            }
        }
        _ => Err(non_array_msg.to_string()),
    }
}

fn malformed_args_marker(raw: &str, err_msg: &str) -> Value {
    json!({
        INVALID_JSON_ARGS_KEY: raw,
        INVALID_JSON_ERROR_KEY: err_msg,
    })
}

fn strip_markdown_json_fence(input: &str) -> &str {
    let trimmed = input.trim();
    if let Some(after_open) = trimmed.strip_prefix("```") {
        let after_lang = if let Some(rest) = after_open.strip_prefix("json") {
            rest
        } else {
            after_open
        };
        if let Some(before_close) = after_lang.trim_start().strip_suffix("```") {
            return before_close.trim();
        }
    }
    trimmed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_malformed_json_error_instead_of_silently_producing_empty_object() {
        let parsed = parse_tool_arguments_json(r#"{"operations": [{"path": "a.rs",}]}"#);
        let banner = check_malformed_tool_args("edit_file", &parsed)
            .expect("malformed JSON must produce diagnostic banner");
        assert!(banner.contains("=== ERROR: Invalid Arguments (edit_file) ==="));
        assert!(banner.contains("Could not parse 'edit_file' arguments as valid JSON"));
    }

    #[test]
    fn unwraps_valid_stringified_json_array_and_reports_syntax_error_inside_broken_string() {
        let wrapped =
            json!("[{\"path\":\"a.txt\",\"edits\":[{\"old_string\":\"1\",\"new_string\":\"2\"}]}]");
        let ok = parse_required_json_array(
            Some(&wrapped),
            "operations",
            "empty",
            "Field 'operations' must be an array.",
        )
        .expect("valid stringified array should coerce cleanly");
        assert_eq!(ok.len(), 1);
        assert_eq!(ok[0]["path"], "a.txt");

        let broken = json!("[{\"path\":\"a.txt\",}]");
        let err = parse_required_json_array(
            Some(&broken),
            "operations",
            "empty",
            "Field 'operations' must be an array.",
        )
        .expect_err("broken stringified array should surface exact JSON syntax error");
        assert!(err.contains("stringified JSON array with a syntax error"));
    }
}
