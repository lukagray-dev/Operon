//! `ModelSpec`, `ModelConfig`, and `ModelCatalogEntry` metadata types.
//!
//! What this file does:
//! - Defines `ModelSpec` matching entries inside `providers/data/models.json`.
//! - Defines `ModelCatalogEntry` matching `apps/ui/src/ts/shared/types.ts` 1:1.
//! - Defines `ModelConfig` representing the resolved runtime model parameters for a turn.
//!
//! How it connects:
//! - Used by `providers::catalog`, `providers::discovery`, `context::token_tracker`,
//!   and `session::runner::http`.

use serde::{Deserialize, Serialize};

use super::provider::Provider;

/// Default fallback context window when neither the live provider nor `models.json`
/// reports a limit.
pub const DEFAULT_FALLBACK_CONTEXT_WINDOW: u64 = 128_000;

/// Default fallback maximum output tokens when neither the live provider nor
/// `models.json` reports a limit.
pub const DEFAULT_FALLBACK_MAX_OUTPUT_TOKENS: u64 = 8_192;

/// Static model specification deserialized from `providers/data/models.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelSpec {
    /// Maximum input/total context window in tokens.
    pub context_window: u64,
    /// Maximum completion output tokens supported by the model.
    #[serde(default = "default_max_output_tokens")]
    pub max_output_tokens: u64,
    /// Whether the model accepts image inputs.
    #[serde(default)]
    pub supports_vision: bool,
    /// Whether the model accepts video inputs.
    #[serde(default)]
    pub supports_video: bool,
}

const fn default_max_output_tokens() -> u64 {
    DEFAULT_FALLBACK_MAX_OUTPUT_TOKENS
}

impl Default for ModelSpec {
    fn default() -> Self {
        Self {
            context_window: DEFAULT_FALLBACK_CONTEXT_WINDOW,
            max_output_tokens: DEFAULT_FALLBACK_MAX_OUTPUT_TOKENS,
            supports_vision: false,
            supports_video: false,
        }
    }
}

/// UI-facing model entry returned by `provider.list` and `provider.discover`.
///
/// Matches `ModelCatalogEntry` in `apps/ui/src/ts/shared/types.ts` 1:1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelCatalogEntry {
    /// Canonical model ID passed to the provider API (e.g. `"gemini-2.5-pro"`).
    pub id: String,
    /// Human-readable label shown in dropdowns and discovery cards.
    pub label: String,
    /// Provider identifier string (e.g. `"gemini"`).
    pub provider: String,
    /// Maximum context window size in tokens.
    pub context_window: u64,
    /// Whether the model supports vision/image inputs.
    pub supports_vision: bool,
    /// Whether the model supports reasoning/thinking mode.
    pub supports_reasoning: bool,
}

/// Fully resolved model configuration used by `SessionRunner` and `TokenTracker`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelConfig {
    /// Selected provider.
    pub provider: Provider,
    /// Selected model identifier.
    pub model_id: String,
    /// Effective context window limit in tokens.
    pub context_window: u64,
    /// Effective maximum output tokens per turn.
    pub max_output_tokens: u64,
    /// Whether image inputs can be sent.
    pub supports_vision: bool,
    /// Whether video inputs can be sent.
    pub supports_video: bool,
    /// Whether reasoning/thinking parameters are supported.
    pub supports_reasoning: bool,
}
