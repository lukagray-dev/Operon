//! `ProviderCapabilities` & wire capability rules.
//!
//! What this file does:
//! - Describes per-provider and per-model runtime capabilities (vision, video, streaming,
//!   reasoning, strict tool schemas, unsupported JSON Schema keywords, and auth style).
//!
//! How it connects:
//! - Checked by `tools::fs::view_media` and `tools::browser::browser_snapshot` before attaching
//!   media, and by `context::normalize` when stripping unsupported JSON Schema keywords.

use super::credentials::AuthStyle;
use super::model::ModelSpec;
use super::provider::{Provider, WireFamily};

/// Runtime capability profile for a provider + model combination.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderCapabilities {
    /// Whether image attachments (`image/png`, `image/jpeg`, etc.) are supported.
    pub supports_vision: bool,
    /// Whether video attachments (`video/mp4`, etc.) are supported.
    pub supports_video: bool,
    /// Whether Server-Sent Events (SSE) streaming is supported.
    pub supports_streaming: bool,
    /// Whether extended reasoning/thinking tokens are supported.
    pub supports_reasoning: bool,
    /// Whether strict JSON Schema tool decoding can be enabled cleanly.
    pub supports_strict_tools: bool,
    /// JSON Schema validation keywords that must be stripped before calling this provider.
    pub strip_schema_keywords: &'static [&'static str],
    /// HTTP authentication header style.
    pub auth_style: AuthStyle,
}

impl ProviderCapabilities {
    /// Resolves capabilities for a provider and optional resolved [`ModelSpec`].
    #[must_use]
    pub fn for_provider(
        provider: Provider,
        spec: Option<&ModelSpec>,
        supports_reasoning: bool,
    ) -> Self {
        let auth_style = match provider.wire_family() {
            WireFamily::OpenAiCompatible => AuthStyle::Bearer,
            WireFamily::Anthropic => AuthStyle::XApiKey,
            WireFamily::Gemini => AuthStyle::GoogleApiKey,
        };

        let strip_schema_keywords: &'static [&'static str] = match provider.wire_family() {
            // Gemini's OpenAPI-subset FunctionDeclaration rejects `$schema`, `additionalProperties`,
            // `default`, and `oneOf`; OpenAI strict mode dislikes unrequested `$schema`.
            WireFamily::Gemini => &["$schema", "additionalProperties", "default", "oneOf"],
            WireFamily::OpenAiCompatible => &["$schema"],
            WireFamily::Anthropic => &["$schema"],
        };

        Self {
            supports_vision: spec.is_some_and(|s| s.supports_vision),
            supports_video: spec.is_some_and(|s| s.supports_video),
            supports_streaming: true,
            supports_reasoning,
            // Only enable OpenAI strict-mode tool decoding on OpenAI proper; other
            // OpenAI-compatible endpoints vary in support for `strict: true` and
            // `additionalProperties: false`.
            supports_strict_tools: matches!(provider, Provider::OpenAi),
            strip_schema_keywords,
            auth_style,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capabilities_reflect_wire_family_and_model_spec() {
        let spec = ModelSpec {
            context_window: 1_000_000,
            max_output_tokens: 65_536,
            supports_vision: true,
            supports_video: true,
        };
        let caps = ProviderCapabilities::for_provider(Provider::Gemini, Some(&spec), true);
        assert!(caps.supports_vision);
        assert!(caps.supports_video);
        assert!(caps.supports_reasoning);
        assert_eq!(caps.auth_style, AuthStyle::GoogleApiKey);
        assert!(caps.strip_schema_keywords.contains(&"additionalProperties"));
    }
}
