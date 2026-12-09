//! OpenAI Chat Completions wire adapter with per-provider dialect rules covering
//! all 11 OpenAI-compatible UI providers.

pub mod messages;
pub mod stream;
pub mod tools;

use serde_json::{Value, json};

use crate::context::normalize::{ChatRequestParams, ProviderChatRequest};
use crate::context::types::ReasoningEffort;
use crate::error::{OperonError, Result};
use crate::providers::{Provider, ProviderCapabilities};

/// Provider-specific wire quirks within `WireFamily::OpenAiCompatible`.
#[derive(Debug, Clone, Copy)]
struct OpenAiCompatDialect {
    use_max_completion_tokens: bool,
    reasoning_style: OpenAiReasoningStyle,
    include_stream_usage: bool,
    send_openrouter_headers: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OpenAiReasoningStyle {
    None,
    /// Top-level `"reasoning_effort": "low"|"medium"|"high"`.
    ReasoningEffortField,
    /// OpenRouter `"reasoning": { "effort": "low"|"medium"|"high" }`.
    OpenRouterReasoningObj,
}

impl OpenAiCompatDialect {
    fn for_provider(provider: Provider, model_id: &str, supports_reasoning: bool) -> Self {
        let lower = model_id.trim().to_ascii_lowercase();
        let is_openai_reasoning = lower.starts_with("o1")
            || lower.starts_with("o3")
            || lower.starts_with("o4")
            || lower.starts_with("gpt-5");

        match provider {
            Provider::OpenAi => Self {
                use_max_completion_tokens: is_openai_reasoning,
                reasoning_style: if supports_reasoning && is_openai_reasoning {
                    OpenAiReasoningStyle::ReasoningEffortField
                } else {
                    OpenAiReasoningStyle::None
                },
                include_stream_usage: true,
                send_openrouter_headers: false,
            },
            Provider::OpenRouter => Self {
                use_max_completion_tokens: false,
                reasoning_style: if supports_reasoning {
                    OpenAiReasoningStyle::OpenRouterReasoningObj
                } else {
                    OpenAiReasoningStyle::None
                },
                include_stream_usage: true,
                send_openrouter_headers: true,
            },
            Provider::Groq => Self {
                use_max_completion_tokens: false,
                reasoning_style: if supports_reasoning {
                    OpenAiReasoningStyle::ReasoningEffortField
                } else {
                    OpenAiReasoningStyle::None
                },
                include_stream_usage: true,
                send_openrouter_headers: false,
            },
            Provider::DeepSeek
            | Provider::Mistral
            | Provider::Moonshot
            | Provider::Qwen
            | Provider::Nvidia
            | Provider::HuggingFace
            | Provider::Ollama => Self {
                use_max_completion_tokens: false,
                reasoning_style: OpenAiReasoningStyle::None,
                include_stream_usage: true,
                send_openrouter_headers: false,
            },
            Provider::Custom | Provider::Gemini | Provider::Anthropic => Self {
                use_max_completion_tokens: false,
                reasoning_style: OpenAiReasoningStyle::None,
                include_stream_usage: false,
                send_openrouter_headers: false,
            },
        }
    }
}

/// Builds an OpenAI-compatible `POST /chat/completions` streaming request.
pub fn build_request(
    params: &ChatRequestParams<'_>,
    caps: &ProviderCapabilities,
) -> Result<ProviderChatRequest> {
    let base = params.creds.base_url.trim_end_matches('/');
    if base.is_empty() {
        return Err(OperonError::Validation(format!(
            "provider '{}' requires a non-empty base_url",
            params.creds.provider.id()
        )));
    }
    if params.creds.provider.requires_api_key() && params.creds.api_key.is_empty() {
        return Err(OperonError::Provider {
            provider: params.creds.provider.id().to_string(),
            status: None,
            message: "API key is not configured for this provider".to_string(),
        });
    }

    let url = if base.ends_with("/chat/completions") {
        base.to_string()
    } else {
        format!("{base}/chat/completions")
    };

    let dialect = OpenAiCompatDialect::for_provider(
        params.creds.provider,
        &params.model.model_id,
        caps.supports_reasoning,
    );

    let wire_messages = messages::build_openai_messages(
        params.system_prompt,
        params.messages,
        params.media_base64,
        caps.supports_vision,
    );

    let mut body = serde_json::Map::new();
    body.insert("model".into(), json!(params.model.model_id));
    body.insert("messages".into(), Value::Array(wire_messages));
    body.insert("stream".into(), json!(true));

    if dialect.include_stream_usage {
        body.insert("stream_options".into(), json!({ "include_usage": true }));
    }

    let max_out = params.model.max_output_tokens.max(1);
    if dialect.use_max_completion_tokens {
        body.insert("max_completion_tokens".into(), json!(max_out));
    } else {
        body.insert("max_tokens".into(), json!(max_out));
    }

    if let Some(effort_str) = effort_label(params.reasoning_effort) {
        match dialect.reasoning_style {
            OpenAiReasoningStyle::ReasoningEffortField => {
                body.insert("reasoning_effort".into(), json!(effort_str));
            }
            OpenAiReasoningStyle::OpenRouterReasoningObj => {
                body.insert("reasoning".into(), json!({ "effort": effort_str }));
            }
            OpenAiReasoningStyle::None => {}
        }
    }

    if !params.tools.is_empty() {
        body.insert(
            "tools".into(),
            Value::Array(tools::build_openai_tools(params.tools, caps)),
        );
    }

    let mut headers = vec![
        ("Content-Type".to_string(), "application/json".to_string()),
        ("Accept".to_string(), "text/event-stream".to_string()),
    ];
    let key = params.creds.api_key.expose().trim();
    if !key.is_empty() {
        headers.push(("Authorization".to_string(), format!("Bearer {key}")));
    }
    if dialect.send_openrouter_headers {
        headers.push((
            "HTTP-Referer".to_string(),
            "https://github.com/lukagray-dev/Operon".to_string(),
        ));
        headers.push(("X-Title".to_string(), "Operon".to_string()));
    }

    Ok(ProviderChatRequest {
        url,
        headers,
        body: Value::Object(body),
    })
}

fn effort_label(effort: ReasoningEffort) -> Option<&'static str> {
    match effort {
        ReasoningEffort::Off => None,
        ReasoningEffort::Low => Some("low"),
        ReasoningEffort::Medium => Some("medium"),
        ReasoningEffort::High => Some("high"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use crate::context::normalize::NormalizedStreamDelta;
    use crate::context::types::{ContentBlock, MessageKind, MessageRole, SessionMessage};
    use crate::providers::{ApiCredentials, ModelConfig, SecretString};

    fn sample_model(provider: Provider, id: &str, reasoning: bool) -> ModelConfig {
        ModelConfig {
            provider,
            model_id: id.into(),
            context_window: 128_000,
            max_output_tokens: 8_192,
            supports_vision: true,
            supports_video: false,
            supports_reasoning: reasoning,
        }
    }

    #[test]
    fn builds_provider_specific_dialects_across_openai_compatible_providers() {
        let user_msg = SessionMessage {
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
        let media = HashMap::new();

        // OpenAI o4-mini uses max_completion_tokens + reasoning_effort
        let creds_oai = ApiCredentials::new(Provider::OpenAi, SecretString::new("sk-1"), "");
        let model_oai = sample_model(Provider::OpenAi, "o4-mini", true);
        let req_oai = build_request(
            &ChatRequestParams {
                creds: &creds_oai,
                model: &model_oai,
                system_prompt: "sys",
                tools: &[],
                messages: std::slice::from_ref(&user_msg),
                media_base64: &media,
                reasoning_effort: ReasoningEffort::High,
            },
            &ProviderCapabilities::for_provider(Provider::OpenAi, None, true),
        )
        .unwrap();
        assert_eq!(req_oai.body["reasoning_effort"], "high");
        assert!(req_oai.body.get("max_completion_tokens").is_some());
        assert_eq!(req_oai.body["stream_options"]["include_usage"], true);

        // OpenRouter uses `reasoning: { effort }` + X-Title header
        let creds_or = ApiCredentials::new(Provider::OpenRouter, SecretString::new("sk-or-1"), "");
        let model_or = sample_model(Provider::OpenRouter, "deepseek/deepseek-r1", true);
        let req_or = build_request(
            &ChatRequestParams {
                creds: &creds_or,
                model: &model_or,
                system_prompt: "sys",
                tools: &[],
                messages: std::slice::from_ref(&user_msg),
                media_base64: &media,
                reasoning_effort: ReasoningEffort::Medium,
            },
            &ProviderCapabilities::for_provider(Provider::OpenRouter, None, true),
        )
        .unwrap();
        assert_eq!(req_or.body["reasoning"]["effort"], "medium");
        assert!(req_or.headers.iter().any(|(k, _)| k == "X-Title"));

        // Ollama does not require API key and uses clean Chat Completions payload
        let creds_ol = ApiCredentials::new(Provider::Ollama, SecretString::default(), "");
        let model_ol = sample_model(Provider::Ollama, "qwen3:8b", true);
        let req_ol = build_request(
            &ChatRequestParams {
                creds: &creds_ol,
                model: &model_ol,
                system_prompt: "sys",
                tools: &[],
                messages: &[user_msg],
                media_base64: &media,
                reasoning_effort: ReasoningEffort::High,
            },
            &ProviderCapabilities::for_provider(Provider::Ollama, None, true),
        )
        .unwrap();
        assert_eq!(req_ol.url, "http://localhost:11434/v1/chat/completions");
        assert!(req_ol.body.get("reasoning_effort").is_none());
    }

    #[test]
    fn parses_deepseek_reasoning_content_and_usage_sse() {
        let d1 = stream::parse_sse_data(
            r#"{"choices":[{"delta":{"reasoning_content":"step 1"}}]}"#,
        )
        .unwrap();
        assert_eq!(
            d1,
            vec![NormalizedStreamDelta::ThinkingDelta {
                text: "step 1".into()
            }]
        );

        let d2 = stream::parse_sse_data(
            r#"{"choices":[],"usage":{"prompt_tokens":321,"completion_tokens":45}}"#,
        )
        .unwrap();
        assert_eq!(
            d2,
            vec![NormalizedStreamDelta::Usage {
                input_tokens: Some(321),
                output_tokens: Some(45)
            }]
        );
    }
}
