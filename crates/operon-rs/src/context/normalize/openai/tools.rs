//! OpenAI Chat Completions tool schema serialization.

use serde_json::{Value, json};

use crate::context::normalize::strip_schema_keywords;
use crate::context::types::LoadedTool;
use crate::providers::ProviderCapabilities;

/// Serializes `tools` into OpenAI `{"type":"function","function":...}` definitions,
/// stripping unsupported JSON Schema keywords specified by `caps`.
#[must_use]
pub fn build_openai_tools(tools: &[LoadedTool], caps: &ProviderCapabilities) -> Vec<Value> {
    tools
        .iter()
        .map(|tool| {
            let clean_schema =
                strip_schema_keywords(&tool.input_schema, caps.strip_schema_keywords);
            json!({
                "type": "function",
                "function": {
                    "name": tool.name,
                    "description": tool.description,
                    "parameters": clean_schema,
                }
            })
        })
        .collect()
}
