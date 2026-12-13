//! JSON Schema and argument validation for `create_plan`.

use serde::Deserialize;
use serde_json::{Value, json};

/// Validated arguments for `create_plan`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreatePlanArgs {
    /// Optional short plan title converted into a sanitized `.md` filename (`PLAN.md` if omitted).
    pub title: Option<String>,
    /// Full structured Markdown plan content.
    pub content: String,
}

#[derive(Debug, Deserialize)]
struct RawCreatePlanArgs {
    title: Option<Value>,
    content: Option<Value>,
}

/// LLM-facing tool description (`docs/TOOLS-AND-RESEARCH.md` §3.8).
#[must_use]
pub fn tool_description() -> &'static str {
    "Create a structured Markdown execution plan inside the active workspace's `.operon/` folder (`<workspace_dir>/.operon/<filename>.md`). Provide `content` with the full Markdown plan and an optional short `title` (used as the sanitized `.md` filename; defaults to `PLAN.md` if omitted). After creating the plan, add `.operon/` to `.gitignore` (if in a git repository) and proceed with your tasks."
}

/// Cross-provider JSON Schema for `create_plan` (zero `oneOf` or `default`).
#[must_use]
pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "title": {
                "type": "string",
                "description": "Optional short plan title converted to a sanitized '<title>.md' filename inside '.operon/' (defaults to 'PLAN.md' if omitted)."
            },
            "content": {
                "type": "string",
                "description": "Full structured Markdown plan content."
            }
        },
        "required": ["content"]
    })
}

/// Validates raw JSON arguments into [`CreatePlanArgs`].
pub fn parse_args(input: &Value) -> std::result::Result<CreatePlanArgs, (String, String)> {
    const EXAMPLE: &str = r##"Example: {"title": "auth-refactor", "content": "# Execution Plan\n\n1. Inspect auth module\n"}"##;

    if !input.is_object() {
        return Err((
            "Tool input must be a JSON object with a 'content' string.".to_string(),
            EXAMPLE.to_string(),
        ));
    }

    let raw: RawCreatePlanArgs = serde_json::from_value(input.clone()).map_err(|err| {
        (
            format!("Failed to parse 'create_plan' arguments: {err}"),
            EXAMPLE.to_string(),
        )
    })?;

    let title = match raw.title {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        Some(_) => {
            return Err((
                "Field 'title' must be a string.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
    };

    let content = match raw.content {
        Some(Value::String(s)) if !s.trim().is_empty() => s,
        Some(Value::String(_)) => {
            return Err((
                "Field 'content' must not be empty.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
        Some(_) => {
            return Err((
                "Field 'content' must be a string.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
        None => {
            return Err((
                "Missing required field 'content'.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
    };

    Ok(CreatePlanArgs { title, content })
}
