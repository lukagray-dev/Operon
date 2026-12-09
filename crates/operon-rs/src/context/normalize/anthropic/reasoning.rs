//! Anthropic extended thinking configuration mapping from `ReasoningEffort`.

use serde_json::{Value, json};

use crate::context::types::ReasoningEffort;

/// Maps [`ReasoningEffort`] to Anthropic's `thinking` object and ensures `max_tokens`
/// always exceeds `budget_tokens` as required by the Messages API.
#[must_use]
pub fn resolve_anthropic_thinking(
    supports_reasoning: bool,
    effort: ReasoningEffort,
    base_max_tokens: u64,
) -> (Option<Value>, u64) {
    if !supports_reasoning {
        return (None, base_max_tokens.max(1));
    }

    let budget = match effort {
        ReasoningEffort::Off => return (None, base_max_tokens.max(1)),
        ReasoningEffort::Low => 2_048_u64,
        ReasoningEffort::Medium => 8_192_u64,
        ReasoningEffort::High => 16_384_u64,
    };

    let effective_max = base_max_tokens.max(budget + 4_096);
    let thinking = json!({
        "type": "enabled",
        "budget_tokens": budget,
    });
    (Some(thinking), effective_max)
}
