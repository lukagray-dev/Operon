//! Anthropic Messages API tool schema serialization.

use serde_json::{Value, json};

use crate::context::normalize::strip_schema_keywords;
use crate::context::types::LoadedTool;
use crate::providers::ProviderCapabilities;

/// Serializes `tools` into Anthropic `{ name, description, input_schema }` definitions.
#[must_use]
pub fn build_anthropic_tools(tools: &[LoadedTool], caps: &ProviderCapabilities) -> Vec<Value> {
    tools
        .iter()
        .map(|tool| {
            let clean_schema =
                strip_schema_keywords(&tool.input_schema, caps.strip_schema_keywords);
            json!({
                "name": tool.name,
                "description": tool.description,
                "input_schema": clean_schema,
            })
        })
        .collect()
}
