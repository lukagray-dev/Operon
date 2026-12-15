//! Anthropic Messages API wire adapter (`POST /v1/messages`).

pub mod messages;
pub mod reasoning;
pub mod stream;
pub mod tools;

use serde_json::{Value, json};

use crate::context::normalize::{ChatRequestParams, ProviderChatRequest};
use crate::error::{OperonError, Result};
use crate::providers::ProviderCapabilities;

/// Builds a streaming Anthropic `POST /v1/messages` request.
pub fn build_request(
    params: &ChatRequestParams<'_>,
    caps: &ProviderCapabilities,
) -> Result<ProviderChatRequest> {
    let key = params.creds.api_key.expose().trim();
    if key.is_empty() {
        return Err(OperonError::Provider {
            provider: "anthropic".into(),
            status: None,
            message: "Anthropic API key is not configured".into(),
        });
    }

    let base = params.creds.base_url.trim_end_matches('/');
    let url = if base.ends_with("/v1") {
        format!("{base}/messages")
    } else {
        format!("{base}/v1/messages")
    };

    let wire_messages = messages::build_anthropic_messages(
        params.messages,
        params.media_base64,
        caps.supports_vision,
    );

    let (thinking_cfg, max_tokens) = reasoning::resolve_anthropic_thinking(
        caps.supports_reasoning,
        params.reasoning_effort,
        params.model.max_output_tokens,
    );

    let mut body = serde_json::Map::new();
    body.insert("model".into(), json!(params.model.model_id));
    body.insert("max_tokens".into(), json!(max_tokens));
    body.insert("stream".into(), json!(true));
    body.insert("messages".into(), Value::Array(wire_messages));

    if !params.system_prompt.trim().is_empty() {
        body.insert("system".into(), json!(params.system_prompt));
    }
    if let Some(thinking) = thinking_cfg {
        body.insert("thinking".into(), thinking);
    }
    if !params.tools.is_empty() {
        body.insert(
            "tools".into(),
            Value::Array(tools::build_anthropic_tools(params.tools, caps)),
        );
    }

    let headers = vec![
        ("Content-Type".to_string(), "application/json".to_string()),
        ("Accept".to_string(), "text/event-stream".to_string()),
        ("x-api-key".to_string(), key.to_string()),
        ("anthropic-version".to_string(), "2023-06-01".to_string()),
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
    use crate::context::normalize::NormalizedStreamDelta;
    use crate::context::types::{
        ContentBlock, MessageKind, MessageRole, ReasoningEffort, SessionMessage,
    };
    use crate::providers::{ApiCredentials, ModelConfig, Provider, SecretString};
    use std::collections::HashMap;

    #[test]
    fn builds_anthropic_request_with_folded_timestamp_and_thinking_budget() {
        let creds = ApiCredentials::new(Provider::Anthropic, SecretString::new("sk-ant-1"), "");
        let model = ModelConfig {
            provider: Provider::Anthropic,
            model_id: "claude-sonnet-4-6".into(),
            context_window: 200_000,
            max_output_tokens: 8_192,
            supports_vision: true,
            supports_video: false,
            supports_reasoning: true,
        };
        let msgs = vec![
            SessionMessage {
                id: "m0".into(),
                role: MessageRole::System,
                kind: MessageKind::TurnTimestamp,
                timestamp: "2026-12-09T10:00:00Z".into(),
                provider: None,
                model: None,
                feedback: None,
                feedback_updated_at: None,
                usage: None,
                work_spans: None,
                cited_source_indices: None,
                compaction: None,
                content: vec![ContentBlock::Text {
                    text: "> Date & Time: 2026-12-09 | 15:30:00 IST".into(),
                }],
            },
            SessionMessage {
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
                content: vec![ContentBlock::Text {
                    text: "Explain Cargo.toml".into(),
                }],
            },
        ];

        let req = build_request(
            &ChatRequestParams {
                creds: &creds,
                model: &model,
                system_prompt: "=== MASTER ===",
                tools: &[],
                messages: &msgs,
                media_base64: &HashMap::new(),
                reasoning_effort: ReasoningEffort::High,
            },
            &ProviderCapabilities::for_provider(Provider::Anthropic, None, true),
        )
        .unwrap();

        assert_eq!(req.url, "https://api.anthropic.com/v1/messages");
        assert_eq!(req.body["thinking"]["type"], "enabled");
        assert!(req.body["max_tokens"].as_u64().unwrap() > 16_384);
        assert_eq!(req.body["messages"].as_array().unwrap().len(), 1);
        assert_eq!(
            req.body["messages"][0]["content"].as_array().unwrap().len(),
            2
        );
    }

    #[test]
    fn parses_anthropic_thinking_signature_and_usage_events() {
        let d_start = stream::parse_sse_event(
            Some("message_start"),
            r#"{"type":"message_start","message":{"usage":{"input_tokens":100,"cache_read_input_tokens":50}}}"#,
        )
        .unwrap();
        assert_eq!(
            d_start,
            vec![NormalizedStreamDelta::Usage {
                input_tokens: Some(150),
                output_tokens: None
            }]
        );

        let d_sig = stream::parse_sse_event(
            Some("content_block_delta"),
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"EqQB_sig"}}"#,
        )
        .unwrap();
        assert_eq!(
            d_sig,
            vec![NormalizedStreamDelta::ReasoningSignature {
                key: "anthropic_signature".into(),
                value: "EqQB_sig".into()
            }]
        );
    }
}
