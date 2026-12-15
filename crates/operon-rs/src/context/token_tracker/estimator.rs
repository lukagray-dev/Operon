//! Production BPE token counter backed by `bpe-openai` (`o200k_base` / `cl100k_base`).
//!
//! What this file does:
//! - Caches `bpe_openai::o200k_base()` and `bpe_openai::cl100k_base()` in `OnceLock`
//!   (pure Rust, zero C/Python dependencies, Android-compatible).
//! - Used ONLY as a fallback when:
//!   1. An LLM provider omits `usage` from its streaming/completion response.
//!   2. Computing incremental token deltas for newly appended turns since the last
//!      provider-reported `last_input_tokens` baseline before dispatching a turn.
//!
//! How it connects:
//! - Called by `context::token_tracker::budget` and `session::runner::loop_impl`.

use bpe_openai::Tokenizer;

use crate::context::types::{ContentBlock, LoadedTool, SessionMessage};
use crate::providers::Provider;

/// Conservative per-image token allowance when a provider does not return usage
/// (roughly matches medium/high-res vision tile budgets across major providers).
const FALLBACK_IMAGE_TOKENS: u64 = 1_100;

/// Conservative per-video/binary media attachment token allowance.
const FALLBACK_OTHER_MEDIA_TOKENS: u64 = 2_000;

/// Fixed message framing overhead per turn (role/header tokens).
const PER_MESSAGE_OVERHEAD_TOKENS: u64 = 4;

fn o200k() -> &'static Tokenizer {
    bpe_openai::o200k_base()
}

fn cl100k() -> &'static Tokenizer {
    bpe_openai::cl100k_base()
}

/// Selects the closest BPE tokenizer encoding (`o200k_base` vs `cl100k_base`) for `model_id`.
#[must_use]
pub fn tokenizer_for_model(provider: Provider, model_id: &str) -> &'static Tokenizer {
    let lower = model_id.trim().to_ascii_lowercase();
    if provider == Provider::OpenAi
        && (lower.starts_with("gpt-3.5")
            || (lower.starts_with("gpt-4")
                && !lower.starts_with("gpt-4o")
                && !lower.starts_with("gpt-4.1")
                && !lower.starts_with("gpt-4.5")))
    {
        return cl100k();
    }
    // `o200k_base` is standard for modern OpenAI (`gpt-4o`/`4.1`/`5`/`o1`..`o4`) and closely
    // tracks modern multi-lingual BPE vocabularies across Gemini, Anthropic, DeepSeek, Qwen, etc.
    o200k()
}

/// Counts tokens in raw UTF-8 `text` using the selected pure-Rust BPE tokenizer.
#[must_use]
pub fn count_text_tokens(provider: Provider, model_id: &str, text: &str) -> u64 {
    if text.is_empty() {
        return 0;
    }
    tokenizer_for_model(provider, model_id).count(text) as u64
}

/// Counts tokens across a single [`SessionMessage`] (including text, thinking,
/// tool calls/results, and conservative attachment estimates).
#[must_use]
pub fn count_message_tokens(provider: Provider, model_id: &str, msg: &SessionMessage) -> u64 {
    let tok = tokenizer_for_model(provider, model_id);
    let mut total = PER_MESSAGE_OVERHEAD_TOKENS;

    for block in &msg.content {
        match block {
            ContentBlock::Text { text } => {
                total = total.saturating_add(tok.count(text) as u64);
            }
            ContentBlock::Thinking { text, .. } => {
                total = total.saturating_add(tok.count(text) as u64);
            }
            ContentBlock::ToolUse { name, input, .. } => {
                total = total.saturating_add(tok.count(name) as u64);
                let args = serde_json::to_string(input).unwrap_or_default();
                total = total.saturating_add(tok.count(&args) as u64);
                total = total.saturating_add(8);
            }
            ContentBlock::ToolResult { name, content, .. } => {
                total = total.saturating_add(tok.count(name) as u64);
                total = total.saturating_add(tok.count(content) as u64);
                total = total.saturating_add(6);
            }
            ContentBlock::MediaRef {
                mime_type,
                filename,
                ..
            } => {
                total = total.saturating_add(tok.count(filename) as u64);
                let media_cost = if mime_type.starts_with("image/") {
                    FALLBACK_IMAGE_TOKENS
                } else {
                    FALLBACK_OTHER_MEDIA_TOKENS
                };
                total = total.saturating_add(media_cost);
            }
        }
    }

    total
}

/// Counts total BPE tokens across the full prompt (`system_prompt`, `loaded_tools`,
/// and active `messages` slice).
#[must_use]
pub fn count_prompt_tokens(
    provider: Provider,
    model_id: &str,
    system_prompt: &str,
    loaded_tools: &[LoadedTool],
    messages: &[SessionMessage],
) -> u64 {
    let tok = tokenizer_for_model(provider, model_id);
    let mut total = tok.count(system_prompt) as u64;

    if !loaded_tools.is_empty()
        && let Ok(tools_json) = serde_json::to_string(loaded_tools)
    {
        total = total.saturating_add(tok.count(&tools_json) as u64);
    }

    for msg in messages {
        total = total.saturating_add(count_message_tokens(provider, model_id, msg));
    }

    total
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::types::{MessageKind, MessageRole};

    #[test]
    fn bpe_tokenizer_counts_text_and_messages_deterministically() {
        let count = count_text_tokens(Provider::OpenAi, "gpt-4o", "Hello, Operon world!");
        assert!((4..=8).contains(&count));

        let legacy = count_text_tokens(Provider::OpenAi, "gpt-4", "Hello, Operon world!");
        assert!((4..=8).contains(&legacy));

        let msg = SessionMessage {
            id: "msg_1".into(),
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
                text: "Inspect Cargo.toml and summarize dependencies.".into(),
            }],
        };
        let msg_tokens = count_message_tokens(Provider::Anthropic, "claude-sonnet-4-6", &msg);
        assert!(msg_tokens > count);
    }
}
