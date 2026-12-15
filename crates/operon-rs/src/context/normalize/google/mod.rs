//! Google Gemini `GenerateContent` wire adapter (`:streamGenerateContent?alt=sse`).

pub mod messages;
pub mod stream;
pub mod tools;

use serde_json::{Value, json};

use crate::context::normalize::{ChatRequestParams, ProviderChatRequest};
use crate::context::types::ReasoningEffort;
use crate::error::{OperonError, Result};
use crate::providers::ProviderCapabilities;

/// Builds a streaming Gemini `POST /v1beta/models/{model}:streamGenerateContent?alt=sse` request.
pub fn build_request(
    params: &ChatRequestParams<'_>,
    caps: &ProviderCapabilities,
) -> Result<ProviderChatRequest> {
    let key = params.creds.api_key.expose().trim();
    if key.is_empty() {
        return Err(OperonError::Provider {
            provider: "gemini".into(),
            status: None,
            message: "Gemini API key is not configured".into(),
        });
    }

    let base = params.creds.base_url.trim_end_matches('/');
    let clean_id = params.model.model_id.trim();
    let resource = if clean_id.starts_with("models/") {
        clean_id.to_string()
    } else {
        format!("models/{clean_id}")
    };
    let url = if base.ends_with("/v1beta") {
        format!("{base}/{resource}:streamGenerateContent?alt=sse")
    } else {
        format!("{base}/v1beta/{resource}:streamGenerateContent?alt=sse")
    };

    let contents = messages::build_gemini_contents(
        params.messages,
        params.media_base64,
        caps.supports_vision,
        caps.supports_video,
    );

    let mut gen_cfg = serde_json::Map::new();
    gen_cfg.insert(
        "maxOutputTokens".into(),
        json!(params.model.max_output_tokens.max(1)),
    );

    if caps.supports_reasoning && params.reasoning_effort != ReasoningEffort::Off {
        let budget = match params.reasoning_effort {
            ReasoningEffort::Off => 0,
            ReasoningEffort::Low => 2_048,
            ReasoningEffort::Medium => 8_192,
            ReasoningEffort::High => 16_384,
        };
        gen_cfg.insert(
            "thinkingConfig".into(),
            json!({
                "includeThoughts": true,
                "thinkingBudget": budget,
            }),
        );
    }

    let mut body = serde_json::Map::new();
    body.insert("contents".into(), Value::Array(contents));
    body.insert("generationConfig".into(), Value::Object(gen_cfg));

    if !params.system_prompt.trim().is_empty() {
        body.insert(
            "systemInstruction".into(),
            json!({
                "parts": [{ "text": params.system_prompt }]
            }),
        );
    }

    let wire_tools = tools::build_gemini_tools(params.tools, caps);
    if !wire_tools.is_empty() {
        body.insert("tools".into(), Value::Array(wire_tools));
    }

    let headers = vec![
        ("Content-Type".to_string(), "application/json".to_string()),
        ("Accept".to_string(), "text/event-stream".to_string()),
        ("x-goog-api-key".to_string(), key.to_string()),
    ];

    Ok(ProviderChatRequest {
        url,
        headers,
        body: Value::Object(body),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::schema::PermissionPolicyDecision;
    use crate::context::normalize::NormalizedStreamDelta;
    use crate::context::types::{
        ContentBlock, LoadedTool, MessageKind, MessageRole, SessionMessage,
    };
    use crate::providers::{ApiCredentials, ModelConfig, Provider, SecretString};
    use std::collections::HashMap;

    #[test]
    fn builds_gemini_request_and_strips_unsupported_schema_keywords() {
        let creds = ApiCredentials::new(Provider::Gemini, SecretString::new("AIza-1"), "");
        let model = ModelConfig {
            provider: Provider::Gemini,
            model_id: "gemini-2.5-pro".into(),
            context_window: 1_000_000,
            max_output_tokens: 65_536,
            supports_vision: true,
            supports_video: true,
            supports_reasoning: true,
        };
        let tool = LoadedTool {
            name: "read_files".into(),
            source: "builtin".into(),
            permission: PermissionPolicyDecision::Allow,
            description: "Read files".into(),
            input_schema: json!({
                "$schema": "http://json-schema.org/draft-07/schema#",
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "paths": { "type": "array", "default": [] }
                }
            }),
        };
        let msg = SessionMessage {
            id: "m1".into(),
            role: MessageRole::User,
            kind: MessageKind::Message,
            timestamp: "2026-12-09T10:00:00Z".into(),
            provider: None,
            model: None,
            feedback: None,
            feedback_updated_at: None,
            usage: None,
            work_spans: None,
            cited_source_indices: None,
            compaction: None,
            content: vec![ContentBlock::Text { text: "Hi".into() }],
        };

        let req = build_request(
            &ChatRequestParams {
                creds: &creds,
                model: &model,
                system_prompt: "=== MASTER ===",
                tools: &[tool],
                messages: &[msg],
                media_base64: &HashMap::new(),
                reasoning_effort: ReasoningEffort::Medium,
            },
            &ProviderCapabilities::for_provider(Provider::Gemini, None, true),
        )
        .unwrap();

        assert_eq!(
            req.url,
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-pro:streamGenerateContent?alt=sse"
        );
        assert_eq!(
            req.body["generationConfig"]["thinkingConfig"]["includeThoughts"],
            true
        );
        let decl_params = &req.body["tools"][0]["functionDeclarations"][0]["parameters"];
        assert!(decl_params.get("$schema").is_none());
        assert!(decl_params.get("additionalProperties").is_none());
        assert!(decl_params["properties"]["paths"].get("default").is_none());
    }

    #[test]
    fn parses_gemini_thoughts_signature_and_usage() {
        let deltas = stream::parse_sse_data(
            r#"{"candidates":[{"content":{"parts":[{"thought":true,"text":"Thinking","thoughtSignature":"sig_g1"},{"text":"Answer"}]}}],"usageMetadata":{"promptTokenCount":500,"candidatesTokenCount":40,"thoughtsTokenCount":12}}"#,
        )
        .unwrap();
        assert_eq!(
            deltas,
            vec![
                NormalizedStreamDelta::ReasoningSignature {
                    key: "gemini_thought_signature".into(),
                    value: "sig_g1".into(),
                },
                NormalizedStreamDelta::ThinkingDelta {
                    text: "Thinking".into(),
                },
                NormalizedStreamDelta::TextDelta {
                    text: "Answer".into(),
                },
                NormalizedStreamDelta::Usage {
                    input_tokens: Some(500),
                    output_tokens: Some(52),
                },
            ]
        );
    }
}
