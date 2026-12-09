//! Provider wire adapters (all 13 UI providers across OpenAI-compat, Anthropic,
//! and Google Gemini) and SSE `StreamAssembler`.
//!
//! How it connects:
//! - Reads `providers::Provider`, `ModelConfig`, `ProviderCapabilities`, and `context::types`.
//! - Strips unsupported JSON Schema keywords before HTTP dispatch.

pub mod anthropic;
pub mod assembler;
pub mod google;
pub mod openai;

use std::collections::HashMap;

use serde_json::Value;

use crate::context::types::{LoadedTool, ReasoningEffort, SessionMessage};
use crate::error::Result;
use crate::providers::{ApiCredentials, ModelConfig, Provider, ProviderCapabilities, WireFamily};

pub use assembler::StreamAssembler;

/// Normalized HTTP request ready for `session::runner::http` SSE streaming.
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderChatRequest {
    /// Target streaming chat endpoint URL.
    pub url: String,
    /// HTTP headers including provider authentication.
    pub headers: Vec<(String, String)>,
    /// Serialized JSON request payload.
    pub body: Value,
}

/// Provider-agnostic incremental delta decoded from a raw SSE event frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NormalizedStreamDelta {
    /// Incremental reasoning / chain-of-thought chunk.
    ThinkingDelta {
        /// Reasoning text delta.
        text: String,
    },
    /// Opaque reasoning signature persisted inside `Thinking.provider_meta`.
    ReasoningSignature {
        /// Provider metadata key (`"anthropic_signature"` or `"gemini_thought_signature"`).
        key: String,
        /// Raw opaque signature string.
        value: String,
    },
    /// Incremental visible Markdown answer chunk.
    TextDelta {
        /// Visible text delta.
        text: String,
    },
    /// Beginning of a streamed tool invocation.
    ToolCallStart {
        /// Tool call index within the streamed choice/message.
        index: usize,
        /// Provider-supplied call ID.
        call_id: String,
        /// Canonical tool name.
        name: String,
    },
    /// Incremental JSON argument string chunk for `ToolCallStart.index`.
    ToolCallArgsDelta {
        /// Matching tool call index.
        index: usize,
        /// Fragment of JSON arguments.
        args_delta: String,
    },
    /// Authoritative token usage reported by the provider.
    Usage {
        /// Prompt/input token count if present in this event.
        input_tokens: Option<u64>,
        /// Output/completion token count if present in this event.
        output_tokens: Option<u64>,
    },
    /// Terminal stream marker.
    Done,
}

/// Input bundle passed to [`build_chat_request`] (pure data, zero filesystem I/O).
#[derive(Debug, Clone)]
pub struct ChatRequestParams<'a> {
    /// Resolved provider credentials & base URL.
    pub creds: &'a ApiCredentials,
    /// Resolved model capabilities & token limits.
    pub model: &'a ModelConfig,
    /// Complete immutable session system prompt.
    pub system_prompt: &'a str,
    /// Active loaded tools (`[]` in Phase 3, populated in Phases 4+).
    pub tools: &'a [LoadedTool],
    /// Sanitized active message slice (`messages[active_from_message_index..]`).
    pub messages: &'a [SessionMessage],
    /// Pre-loaded `<media_id> -> base64` map for `MediaRef` attachments.
    pub media_base64: &'a HashMap<String, String>,
    /// Requested reasoning intensity from the UI footer.
    pub reasoning_effort: ReasoningEffort,
}

/// Recursively strips JSON Schema keywords unsupported by a target provider endpoint.
#[must_use]
pub fn strip_schema_keywords(schema: &Value, strip_keys: &[&str]) -> Value {
    match schema {
        Value::Object(map) => {
            let mut next = serde_json::Map::with_capacity(map.len());
            for (k, v) in map {
                if strip_keys.iter().any(|&banned| banned == k) {
                    continue;
                }
                next.insert(k.clone(), strip_schema_keywords(v, strip_keys));
            }
            Value::Object(next)
        }
        Value::Array(arr) => Value::Array(
            arr.iter()
                .map(|item| strip_schema_keywords(item, strip_keys))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Translates a sanitized conversation slice into a wire-exact [`ProviderChatRequest`]
/// for any of the 13 supported UI providers.
pub fn build_chat_request(params: &ChatRequestParams<'_>) -> Result<ProviderChatRequest> {
    let caps = ProviderCapabilities::for_provider(
        params.creds.provider,
        Some(&crate::providers::ModelSpec {
            context_window: params.model.context_window,
            max_output_tokens: params.model.max_output_tokens,
            supports_vision: params.model.supports_vision,
            supports_video: params.model.supports_video,
        }),
        params.model.supports_reasoning,
    );

    match params.creds.provider.wire_family() {
        WireFamily::OpenAiCompatible => openai::build_request(params, &caps),
        WireFamily::Anthropic => anthropic::build_request(params, &caps),
        WireFamily::Gemini => google::build_request(params, &caps),
    }
}

/// Parses a single SSE frame (`event` + `data`) into zero or more [`NormalizedStreamDelta`]s.
pub fn parse_sse_frame(
    provider: Provider,
    event_name: Option<&str>,
    data: &str,
) -> Result<Vec<NormalizedStreamDelta>> {
    match provider.wire_family() {
        WireFamily::OpenAiCompatible => openai::stream::parse_sse_data(data),
        WireFamily::Anthropic => anthropic::stream::parse_sse_event(event_name, data),
        WireFamily::Gemini => google::stream::parse_sse_data(data),
    }
}
