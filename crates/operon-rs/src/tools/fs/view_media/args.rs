//! JSON Schema and argument validation for `view_media`.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::tools::shared::parse_required_json_array;

/// Maximum media files per single `view_media` invocation (`docs/TOOLS-AND-RESEARCH.md` §2.7).
pub const MAX_VIEW_MEDIA_PATHS: usize = 5;

/// Validated arguments for `view_media`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewMediaArgs {
    /// Non-empty list of 1..=5 image or video paths.
    pub paths: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct RawViewMediaArgs {
    paths: Option<Value>,
}

/// LLM-facing tool description (`docs/TOOLS-AND-RESEARCH.md` §2.7).
#[must_use]
pub fn tool_description() -> &'static str {
    "Load one or more image (`.png`, `.jpg`, `.jpeg`, `.webp`, `.gif`) or video (`.mp4`, `.webm`, `.mov`) files from disk into your multimodal visual context when inspecting UI screenshots, diagrams, or recordings. Batch multiple media files into a single `view_media` call (up to 5 files, max 20 MB each). Only works when the active model supports vision/video input."
}

/// Cross-provider JSON Schema for `view_media` (zero `oneOf` or `default`).
#[must_use]
pub fn tool_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "paths": {
                "type": "array",
                "items": { "type": "string" },
                "minItems": 1,
                "maxItems": 5,
                "description": "One or more paths to supported image or video files (up to 5 per call)."
            }
        },
        "required": ["paths"]
    })
}

/// Validates raw JSON arguments into [`ViewMediaArgs`].
pub fn parse_args(input: &Value) -> std::result::Result<ViewMediaArgs, (String, String)> {
    const EXAMPLE: &str = r#"Example: {"paths": ["screenshots/ui_bug.png"]}"#;

    if !input.is_object() {
        return Err((
            "Tool input must be a JSON object with a 'paths' array.".to_string(),
            EXAMPLE.to_string(),
        ));
    }

    let raw: RawViewMediaArgs = serde_json::from_value(input.clone()).map_err(|err| {
        (
            format!("Failed to parse 'view_media' arguments: {err}"),
            EXAMPLE.to_string(),
        )
    })?;

    let arr = parse_required_json_array(
        raw.paths.as_ref(),
        "paths",
        &format!(
            "Field 'paths' must contain between 1 and {MAX_VIEW_MEDIA_PATHS} media paths (got 0)."
        ),
        "Field 'paths' must be an array of strings.",
    )
    .map_err(|msg| (msg, EXAMPLE.to_string()))?;

    if arr.len() > MAX_VIEW_MEDIA_PATHS {
        return Err((
            format!(
                "Field 'paths' must contain between 1 and {MAX_VIEW_MEDIA_PATHS} media paths (got {}).",
                arr.len()
            ),
            EXAMPLE.to_string(),
        ));
    }

    let mut paths = Vec::with_capacity(arr.len());
    for (idx, item) in arr.into_iter().enumerate() {
        let Some(s) = item.as_str() else {
            return Err((
                format!("Element paths[{idx}] must be a string."),
                EXAMPLE.to_string(),
            ));
        };
        let trimmed = s.trim();
        if trimmed.is_empty() {
            return Err((
                format!("Element paths[{idx}] must not be empty."),
                EXAMPLE.to_string(),
            ));
        }
        paths.push(trimmed.to_string());
    }

    Ok(ViewMediaArgs { paths })
}
