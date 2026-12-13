//! JSON Schema definition and deterministic Rust argument validation for `ask_question`.
//!
//! Rules:
//! - Zero `oneOf` or `default` keys in the JSON Schema (Gemini/small-model compatibility).
//! - Validates that `question` is non-empty and normalizes optional `options`.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::tools::shared::coerce_optional_json_array;

/// Validated arguments for invoking `ask_question`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AskQuestionArgs {
    /// Clear, concise question displayed to the user.
    pub question: String,
    /// Optional 2–5 distinct choices (the UI appends an `"Other"` text input automatically).
    pub options: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct RawAskQuestionArgs {
    question: Option<Value>,
    options: Option<Value>,
}

/// Returns the LLM-facing tool description for `ask_question` (`docs/TOOLS-AND-RESEARCH.md`).
#[must_use]
pub fn tool_description() -> &'static str {
    "Pause execution and ask the user a structured clarification question when requirements are ambiguous, destructive, or have multiple valid approaches. Provide 2–5 concise, distinct `options` whenever possible (do NOT include an \"Other\" item in `options`—the UI automatically adds a free-text \"Other (type your answer)\" input at the bottom). Always available in both Work and AI Research modes."
}

/// Returns the cross-provider JSON Schema for `ask_question` (no `oneOf` or `default`).
#[must_use]
pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "question": {
                "type": "string",
                "description": "Clear, concise question for the user."
            },
            "options": {
                "type": "array",
                "items": { "type": "string" },
                "description": "Optional list of 2–5 distinct choices (omit 'Other'; the UI appends a free-text 'Other' input automatically)."
            }
        },
        "required": ["question"]
    })
}

/// Validates raw JSON tool arguments into a typed [`AskQuestionArgs`].
///
/// Returns `(what_failed, how_to_fix)` on validation errors.
pub fn parse_args(input: &Value) -> std::result::Result<AskQuestionArgs, (String, String)> {
    const EXAMPLE: &str = r#"Example: {"question": "Which approach should I use?", "options": ["Approach A", "Approach B"]}"#;

    if !input.is_object() {
        return Err((
            "Tool input must be a JSON object with a 'question' string field.".to_string(),
            EXAMPLE.to_string(),
        ));
    }

    let raw: RawAskQuestionArgs = serde_json::from_value(input.clone()).map_err(|err| {
        (
            format!("Failed to read 'ask_question' arguments: {err}"),
            EXAMPLE.to_string(),
        )
    })?;

    let question = match raw.question {
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                return Err((
                    "Field 'question' must not be empty.".to_string(),
                    EXAMPLE.to_string(),
                ));
            }
            trimmed.to_string()
        }
        Some(_) => {
            return Err((
                "Field 'question' must be a string.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
        None => {
            return Err((
                "Missing required field 'question'.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
    };

    let options = match coerce_optional_json_array(
        raw.options.as_ref(),
        "options",
        "Field 'options' must be an array of strings.",
    )
    .map_err(|msg| (msg, EXAMPLE.to_string()))?
    {
        None => Vec::new(),
        Some(arr) => {
            let mut parsed = Vec::with_capacity(arr.len());
            for (idx, item) in arr.into_iter().enumerate() {
                let Value::String(text) = item else {
                    return Err((
                        format!("Field 'options[{idx}]' must be a string."),
                        EXAMPLE.to_string(),
                    ));
                };
                let trimmed = text.trim();
                // Filter out blank items or accidental "Other" entries since the UI appends Other.
                if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("other") {
                    parsed.push(trimmed.to_string());
                }
            }
            parsed
        }
    };

    Ok(AskQuestionArgs { question, options })
}
