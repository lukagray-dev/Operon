//! JSON Schema and argument validation for `view_media`.

use serde::Deserialize;
use serde_json::{Value, json};

/// Validated arguments for `view_media`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewMediaArgs {
    /// Path to a single supported image or video file.
    pub path: String,
}

#[derive(Debug, Deserialize)]
struct RawViewMediaArgs {
    path: Option<Value>,
}

/// LLM-facing tool description (`docs/TOOLS-AND-RESEARCH.md` §2.7).
#[must_use]
pub fn tool_description() -> &'static str {
    "Load a single image (`.png`, `.jpg`, `.jpeg`, `.webp`, `.gif`) or video (`.mp4`, `.webm`, `.mov`) file from disk into your multimodal visual context when inspecting UI screenshots, diagrams, or recordings (max 20 MB per file). To inspect multiple media files, issue multiple `view_media` calls in parallel. Only available when the active model supports vision/video input."
}

/// Cross-provider JSON Schema for `view_media` (zero `oneOf` or `default`).
#[must_use]
pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "path": {
                "type": "string",
                "description": "Relative or absolute path to a supported image or video file."
            }
        },
        "required": ["path"]
    })
}

/// Validates raw JSON arguments into [`ViewMediaArgs`].
pub fn parse_args(input: &Value) -> std::result::Result<ViewMediaArgs, (String, String)> {
    const EXAMPLE: &str = r#"Example: {"path": "screenshots/ui_bug.png"}"#;

    if !input.is_object() {
        return Err((
            "Tool input must be a JSON object with a 'path' string.".to_string(),
            EXAMPLE.to_string(),
        ));
    }

    let raw: RawViewMediaArgs = serde_json::from_value(input.clone()).map_err(|err| {
        (
            format!("Failed to parse 'view_media' arguments: {err}"),
            EXAMPLE.to_string(),
        )
    })?;

    let path = match raw.path {
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                return Err((
                    "Field 'path' must not be empty.".to_string(),
                    EXAMPLE.to_string(),
                ));
            }
            trimmed.to_string()
        }
        Some(_) => {
            return Err((
                "Field 'path' must be a string.".to_string(),
                EXAMPLE.to_string(),
            ));
        }
        None => {
            return Err((
                "Missing required field 'path'. Pass a single media path string (call `view_media` in parallel for multiple files).".to_string(),
                EXAMPLE.to_string(),
            ));
        }
    };

    Ok(ViewMediaArgs { path })
}
