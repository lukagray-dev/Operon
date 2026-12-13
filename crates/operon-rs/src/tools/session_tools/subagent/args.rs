//! JSON Schema and argument validation for `subagent`.

use serde::Deserialize;
use serde_json::{Value, json};

/// Validated arguments for `subagent`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentArgs {
    /// Complete self-contained instructions for the isolated child worker.
    pub task: String,
    /// Optional short label displayed on the UI subagent card.
    pub title: String,
}

#[derive(Debug, Deserialize)]
struct RawSubagentArgs {
    task: Option<Value>,
    title: Option<Value>,
}

/// LLM-facing tool description (`docs/TOOLS-AND-RESEARCH.md` §3.5).
#[must_use]
pub fn tool_description() -> &'static str {
    "Delegate a self-contained investigation or subtask to an isolated child worker agent (`sub_<ULID>.json`) that runs with its own clean context window while inheriting your workspace directory and permission rules. Use this to parallelize or isolate noisy exploratory searches so your main context window stays focused. Provide complete, self-contained instructions in `task` because the subagent cannot see your prior chat history."
}

/// Cross-provider JSON Schema for `subagent` (zero `oneOf` or `default`).
#[must_use]
pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "task": {
                "type": "string",
                "description": "Complete, self-contained instructions, target paths, and expected output format for the subagent."
            },
            "title": {
                "type": "string",
                "description": "Optional short label displayed on the UI subagent execution card."
            }
        },
        "required": ["task"]
    })
}

/// Validates raw JSON arguments into [`SubagentArgs`].
pub fn parse_args(input: &Value) -> std::result::Result<SubagentArgs, (String, String)> {
    const EXAMPLE: &str = r#"Example: {"title": "Inspect Cargo deps", "task": "Read Cargo.toml and summarize workspace dependencies."}"#;

    if !input.is_object() {
        return Err((
            "Tool input must be a JSON object with a 'task' string.".to_string(),
            EXAMPLE.to_string(),
        ));
    }

    let raw: RawSubagentArgs = serde_json::from_value(input.clone()).map_err(|err| {
        (
            format!("Failed to parse 'subagent' arguments: {err}"),
            EXAMPLE.to_string(),
        )
    })?;

    let task = match raw.task {
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                return Err((
                    "Field 'task' must not be empty.".to_string(),
                    EXAMPLE.to_string(),
                ));
            }
            trimmed.to_string()
        }
        Some(_) => {
            return Err((
                "Field 'task' must be a string.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
        None => {
            return Err((
                "Missing required field 'task'.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
    };

    let title = match raw.title {
        None | Some(Value::Null) => derive_default_title(&task),
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                derive_default_title(&task)
            } else {
                trimmed.chars().take(64).collect()
            }
        }
        Some(_) => {
            return Err((
                "Field 'title' must be a string.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
    };

    Ok(SubagentArgs { task, title })
}

fn derive_default_title(task: &str) -> String {
    let first = task
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("Delegated Subagent");
    first.chars().take(48).collect()
}
