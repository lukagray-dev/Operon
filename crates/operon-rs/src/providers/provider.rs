//! `Provider` enum and wire-family classification across all 13 UI-supported providers.
//!
//! What this file does:
//! - Defines `Provider` (all 13 providers from `apps/ui/src/ts/settings/main-content/models/types.ts`)
//!   and `WireFamily` (`OpenAiCompatible`, `Anthropic`, `Gemini`).
//! - Provides canonical IDs, display labels, default base URLs, and API key requirements.
//!
//! How it connects:
//! - Shared across `providers`, `context::normalize`, `config::schema::profile`, and `session::runner`
//!   so no duplicate provider enums exist anywhere in `operon-rs`.

use serde::{Deserialize, Serialize};
use std::fmt;

/// Underlying HTTP/SSE wire protocol family used by an LLM provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WireFamily {
    /// OpenAI Chat Completions (`/chat/completions` & `/models`) compatible API.
    OpenAiCompatible,
    /// Anthropic Messages API (`/v1/messages` & `/v1/models`).
    Anthropic,
    /// Google Gemini REST API (`/v1beta/models/*:streamGenerateContent`).
    Gemini,
}

/// Canonical BYOK / local LLM provider identifier supported by Operon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    /// Google Gemini REST API.
    Gemini,
    /// Anthropic Messages API.
    Anthropic,
    /// OpenAI Platform API.
    #[serde(rename = "openai")]
    OpenAi,
    /// OpenRouter aggregator (OpenAI-compatible).
    #[serde(rename = "openrouter")]
    OpenRouter,
    /// Groq Cloud (OpenAI-compatible).
    Groq,
    /// DeepSeek API (OpenAI-compatible).
    #[serde(rename = "deepseek")]
    DeepSeek,
    /// Mistral AI API (OpenAI-compatible).
    Mistral,
    /// Moonshot AI / Kimi (OpenAI-compatible).
    Moonshot,
    /// Alibaba Qwen DashScope compatible API.
    Qwen,
    /// NVIDIA NIM API (OpenAI-compatible).
    Nvidia,
    /// Hugging Face Inference Router (OpenAI-compatible).
    #[serde(rename = "huggingface")]
    HuggingFace,
    /// Local Ollama OpenAI-compatible server.
    Ollama,
    /// User-defined OpenAI-compatible endpoint.
    Custom,
}

/// Ordered list of all 13 supported providers matching the UI Settings list.
pub const SUPPORTED_PROVIDERS: &[Provider] = &[
    Provider::Gemini,
    Provider::Anthropic,
    Provider::OpenAi,
    Provider::OpenRouter,
    Provider::Groq,
    Provider::DeepSeek,
    Provider::Mistral,
    Provider::Moonshot,
    Provider::Qwen,
    Provider::Nvidia,
    Provider::HuggingFace,
    Provider::Ollama,
    Provider::Custom,
];

impl Provider {
    /// Parses a provider identifier string (case-insensitive).
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        match id.trim().to_ascii_lowercase().as_str() {
            "gemini" | "google" => Some(Self::Gemini),
            "anthropic" => Some(Self::Anthropic),
            "openai" => Some(Self::OpenAi),
            "openrouter" => Some(Self::OpenRouter),
            "groq" => Some(Self::Groq),
            "deepseek" => Some(Self::DeepSeek),
            "mistral" => Some(Self::Mistral),
            "moonshot" => Some(Self::Moonshot),
            "qwen" => Some(Self::Qwen),
            "nvidia" => Some(Self::Nvidia),
            "huggingface" => Some(Self::HuggingFace),
            "ollama" => Some(Self::Ollama),
            "custom" => Some(Self::Custom),
            _ => None,
        }
    }

    /// Canonical lowercase JSON identifier matching `apps/ui` and `profile.json`.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Gemini => "gemini",
            Self::Anthropic => "anthropic",
            Self::OpenAi => "openai",
            Self::OpenRouter => "openrouter",
            Self::Groq => "groq",
            Self::DeepSeek => "deepseek",
            Self::Mistral => "mistral",
            Self::Moonshot => "moonshot",
            Self::Qwen => "qwen",
            Self::Nvidia => "nvidia",
            Self::HuggingFace => "huggingface",
            Self::Ollama => "ollama",
            Self::Custom => "custom",
        }
    }

    /// Human-readable display label shown in Settings and `provider.list`.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Gemini => "Google Gemini",
            Self::Anthropic => "Anthropic",
            Self::OpenAi => "OpenAI",
            Self::OpenRouter => "OpenRouter",
            Self::Groq => "Groq",
            Self::DeepSeek => "DeepSeek",
            Self::Mistral => "Mistral",
            Self::Moonshot => "Moonshot",
            Self::Qwen => "Qwen",
            Self::Nvidia => "NVIDIA NIM",
            Self::HuggingFace => "Hugging Face",
            Self::Ollama => "Ollama (Local)",
            Self::Custom => "Custom OpenAI-Compatible",
        }
    }

    /// Default API base URL seeded into `profile.json` on first boot.
    #[must_use]
    pub const fn default_base_url(self) -> &'static str {
        match self {
            Self::Gemini => "https://generativelanguage.googleapis.com",
            Self::Anthropic => "https://api.anthropic.com",
            Self::OpenAi => "https://api.openai.com/v1",
            Self::OpenRouter => "https://openrouter.ai/api/v1",
            Self::Groq => "https://api.groq.com/openai/v1",
            Self::DeepSeek => "https://api.deepseek.com/v1",
            Self::Mistral => "https://api.mistral.ai/v1",
            Self::Moonshot => "https://api.moonshot.cn/v1",
            Self::Qwen => "https://dashscope.aliyuncs.com/compatible-mode/v1",
            Self::Nvidia => "https://integrate.api.nvidia.com/v1",
            Self::HuggingFace => "https://api-inference.huggingface.co/v1",
            Self::Ollama => "http://localhost:11434/v1",
            Self::Custom => "",
        }
    }

    /// Whether this provider normally requires a non-empty API key.
    #[must_use]
    pub const fn requires_api_key(self) -> bool {
        !matches!(self, Self::Ollama | Self::Custom)
    }

    /// Wire protocol family used for HTTP `/models` discovery and streaming turns.
    #[must_use]
    pub const fn wire_family(self) -> WireFamily {
        match self {
            Self::Gemini => WireFamily::Gemini,
            Self::Anthropic => WireFamily::Anthropic,
            Self::OpenAi
            | Self::OpenRouter
            | Self::Groq
            | Self::DeepSeek
            | Self::Mistral
            | Self::Moonshot
            | Self::Qwen
            | Self::Nvidia
            | Self::HuggingFace
            | Self::Ollama
            | Self::Custom => WireFamily::OpenAiCompatible,
        }
    }
}

impl fmt::Display for Provider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.id())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_thirteen_providers_roundtrip_ids_and_wire_families() {
        assert_eq!(SUPPORTED_PROVIDERS.len(), 13);
        for &provider in SUPPORTED_PROVIDERS {
            let parsed = Provider::from_id(provider.id()).expect("known provider");
            assert_eq!(parsed, provider);
            let json = serde_json::to_string(&provider).expect("serialize provider");
            assert_eq!(json, format!("\"{}\"", provider.id()));
            let back: Provider = serde_json::from_str(&json).expect("deserialize provider");
            assert_eq!(back, provider);
        }
        assert_eq!(Provider::Gemini.wire_family(), WireFamily::Gemini);
        assert_eq!(Provider::Anthropic.wire_family(), WireFamily::Anthropic);
        assert_eq!(
            Provider::OpenRouter.wire_family(),
            WireFamily::OpenAiCompatible
        );
        assert!(!Provider::Ollama.requires_api_key());
        assert!(Provider::OpenAi.requires_api_key());
    }
}
