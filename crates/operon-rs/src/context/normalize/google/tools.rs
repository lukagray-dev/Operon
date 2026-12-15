//! Google Gemini `functionDeclarations` serialization with OpenAPI keyword stripping.

use serde_json::{Value, json};

use crate::context::normalize::strip_schema_keywords;
use crate::context::types::LoadedTool;
use crate::providers::ProviderCapabilities;

/// Serializes `tools` into Gemini `[{"functionDeclarations": [...]}]` after stripping
/// `$schema`, `additionalProperties`, `default`, and `oneOf`.
#[must_use]
pub fn build_gemini_tools(tools: &[LoadedTool], caps: &ProviderCapabilities) -> Vec<Value> {
    if tools.is_empty() {
        return Vec::new();
    }
    let decls: Vec<Value> = tools
        .iter()
        .map(|tool| {
            let clean_schema =
                strip_schema_keywords(&tool.input_schema, caps.strip_schema_keywords);
            json!({
                "name": tool.name,
                "description": tool.description,
                "parameters": clean_schema,
            })
        })
        .collect();

    vec![json!({
        "functionDeclarations": decls
    })]
}
