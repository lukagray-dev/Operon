//! Context-window budget tracking, provider-first usage resolution, and `95%`
//! compaction threshold detection.
//!
//! How it connects:
//! - Uses authoritative provider-reported usage first (from SSE `usage` / `usageMetadata`
//!   or provider `:countTokens` / `count_tokens` APIs when available), falling back to
//!   `bpe-openai` (`o200k_base` / `cl100k_base`) only when a provider omits usage or
//!   when estimating newly appended turn deltas.

pub mod budget;
pub mod estimator;

pub use budget::{ContextBudgetReport, evaluate_budget};
pub use estimator::{count_message_tokens, count_prompt_tokens, count_text_tokens};

use reqwest::Client;
use serde_json::{Value, json};

use crate::context::types::{LoadedTool, MessageUsage, SessionMessage};
use crate::providers::{ApiCredentials, WireFamily};

/// Resolves final [`MessageUsage`] for a completed turn:
/// prefers the provider's authoritative SSE-reported token counts whenever present,
/// falling back to `bpe-openai` only for missing input/output fields.
#[must_use]
pub fn resolve_turn_usage_with_fallback(
    creds: &ApiCredentials,
    model_id: &str,
    provider_usage: Option<MessageUsage>,
    system_prompt: &str,
    loaded_tools: &[LoadedTool],
    sent_messages: &[SessionMessage],
    assistant_output_text: &str,
) -> MessageUsage {
    if let Some(u) = provider_usage
        && u.input_tokens > 0
    {
        let output = if u.output_tokens > 0 {
            u.output_tokens
        } else {
            count_text_tokens(creds.provider, model_id, assistant_output_text)
        };
        return MessageUsage {
            input_tokens: u.input_tokens,
            output_tokens: output,
        };
    }

    let input_tokens = count_prompt_tokens(
        creds.provider,
        model_id,
        system_prompt,
        loaded_tools,
        sent_messages,
    );
    let output_tokens = provider_usage
        .map(|u| u.output_tokens)
        .filter(|&n| n > 0)
        .unwrap_or_else(|| count_text_tokens(creds.provider, model_id, assistant_output_text));

    MessageUsage {
        input_tokens,
        output_tokens,
    }
}

/// Attempts to fetch an exact pre-flight input token count directly from the provider
/// when supported (`Gemini` `:countTokens` or `Anthropic` `/v1/messages/count_tokens`).
///
/// Returns `None` cleanly for providers without a pre-flight counting endpoint or if
/// the HTTP call fails/times out, allowing callers to fall back seamlessly to
/// [`evaluate_budget`].
pub async fn try_fetch_provider_input_tokens(
    client: &Client,
    creds: &ApiCredentials,
    model_id: &str,
    normalized_request_body: &Value,
) -> Option<u64> {
    let key = creds.api_key.expose().trim();
    let base = creds.base_url.trim_end_matches('/');

    match creds.provider.wire_family() {
        WireFamily::Gemini => {
            if key.is_empty() || base.is_empty() {
                return None;
            }
            let resource = if model_id.starts_with("models/") {
                model_id.to_string()
            } else {
                format!("models/{model_id}")
            };
            let url = if base.ends_with("/v1beta") {
                format!("{base}/{resource}:countTokens")
            } else {
                format!("{base}/v1beta/{resource}:countTokens")
            };

            let mut payload = serde_json::Map::new();
            if let Some(contents) = normalized_request_body.get("contents") {
                payload.insert("contents".into(), contents.clone());
            }
            if let Some(sys) = normalized_request_body.get("systemInstruction") {
                payload.insert("systemInstruction".into(), sys.clone());
            }
            if let Some(tools) = normalized_request_body.get("tools") {
                payload.insert("tools".into(), tools.clone());
            }

            let resp = client
                .post(&url)
                .header("x-goog-api-key", key)
                .timeout(std::time::Duration::from_secs(6))
                .json(&Value::Object(payload))
                .send()
                .await
                .ok()?;
            if !resp.status().is_success() {
                return None;
            }
            let data: Value = resp.json().await.ok()?;
            data.get("totalTokens").and_then(Value::as_u64)
        }

        WireFamily::Anthropic => {
            if key.is_empty() || base.is_empty() {
                return None;
            }
            let url = if base.ends_with("/v1") {
                format!("{base}/messages/count_tokens")
            } else {
                format!("{base}/v1/messages/count_tokens")
            };

            let mut payload = serde_json::Map::new();
            payload.insert("model".into(), json!(model_id));
            if let Some(messages) = normalized_request_body.get("messages") {
                payload.insert("messages".into(), messages.clone());
            }
            if let Some(sys) = normalized_request_body.get("system") {
                payload.insert("system".into(), sys.clone());
            }
            if let Some(tools) = normalized_request_body.get("tools") {
                payload.insert("tools".into(), tools.clone());
            }

            let resp = client
                .post(&url)
                .header("x-api-key", key)
                .header("anthropic-version", "2023-06-01")
                .timeout(std::time::Duration::from_secs(6))
                .json(&Value::Object(payload))
                .send()
                .await
                .ok()?;
            if !resp.status().is_success() {
                return None;
            }
            let data: Value = resp.json().await.ok()?;
            data.get("input_tokens").and_then(Value::as_u64)
        }

        WireFamily::OpenAiCompatible => None,
    }
}
