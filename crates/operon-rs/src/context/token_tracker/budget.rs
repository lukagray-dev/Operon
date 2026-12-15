//! Context-window budget evaluation and `95%` compaction threshold detection.
//!
//! What this file does:
//! - Prefers authoritative provider-reported `last_input_tokens` (plus any newly
//!   appended turns counted via `bpe-openai`) when computing active prompt budget.
//! - Falls back to a full `bpe-openai` token count over the active slice when no
//!   prior provider usage baseline exists (e.g., first turn, post-rollback, or
//!   providers that omit `usage`).
//! - Checks whether usage has reached `compaction_threshold_ratio` (`0.95` = `95%`)
//!   of `context_window_limit`.
//!
//! How it connects:
//! - Used by `context::token_tracker` and `session::runner::compaction`.

use crate::context::types::{LoadedTool, MessageRole, SessionContextState, SessionMessage};
use crate::providers::Provider;

use super::estimator::{count_message_tokens, count_prompt_tokens};

/// Computed pre-turn token budget report deciding whether compaction should trigger.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContextBudgetReport {
    /// Authoritative or fallback estimated input tokens for the upcoming turn.
    pub estimated_input_tokens: u64,
    /// Active model's context window ceiling.
    pub context_window_limit: u64,
    /// Computed threshold (`floor(limit * ratio)`).
    pub compaction_threshold_tokens: u64,
    /// Whether `estimated_input_tokens >= compaction_threshold_tokens`.
    pub should_compact: bool,
    /// Whether the estimate incorporates a provider-reported usage baseline.
    pub anchored_by_provider_usage: bool,
}

/// Evaluates whether the active slice `[active_from_message_index..]` has reached
/// the compaction threshold (`95%` by default).
///
/// Strategy:
/// - If `context.last_input_tokens > 0` and there is a completed assistant turn inside
///   the active slice, anchor on `last_input_tokens` (authoritative from the provider)
///   and add ONLY the `bpe-openai` tokens of messages appended after that assistant turn
///   (plus its own output tokens, which now become part of input history!).
/// - Otherwise (turn 1, post-compaction, or provider never reported usage), compute a
///   full `bpe-openai` count over `system_prompt` + `loaded_tools` + active slice.
#[must_use]
pub fn evaluate_budget(
    provider: Provider,
    model_id: &str,
    system_prompt: &str,
    loaded_tools: &[LoadedTool],
    messages: &[SessionMessage],
    context: &SessionContextState,
) -> ContextBudgetReport {
    let start = context.active_from_message_index.min(messages.len());
    let active_slice = &messages[start..];

    let last_asst_rel_idx = active_slice
        .iter()
        .rposition(|m| m.role == MessageRole::Assistant && m.usage.is_some());

    let (estimated_input_tokens, anchored) = if context.last_input_tokens > 0
        && let Some(rel_idx) = last_asst_rel_idx
    {
        let last_asst = &active_slice[rel_idx];
        let baseline = last_asst
            .usage
            .map(|u| u.input_tokens.saturating_add(u.output_tokens))
            .unwrap_or(context.last_input_tokens);

        let mut delta = 0_u64;
        for msg in &active_slice[(rel_idx + 1)..] {
            delta = delta.saturating_add(count_message_tokens(provider, model_id, msg));
        }
        (baseline.saturating_add(delta), true)
    } else {
        (
            count_prompt_tokens(
                provider,
                model_id,
                system_prompt,
                loaded_tools,
                active_slice,
            ),
            false,
        )
    };

    let ratio = if (0.1..=1.0).contains(&context.compaction_threshold_ratio) {
        context.compaction_threshold_ratio
    } else {
        0.95
    };
    let limit = context.context_window_limit.max(1);
    let threshold = ((limit as f64) * ratio).floor() as u64;

    ContextBudgetReport {
        estimated_input_tokens,
        context_window_limit: limit,
        compaction_threshold_tokens: threshold,
        should_compact: estimated_input_tokens >= threshold,
        anchored_by_provider_usage: anchored,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::types::{ContentBlock, MessageKind, MessageUsage};

    fn make_msg(role: MessageRole, text: &str, usage: Option<MessageUsage>) -> SessionMessage {
        SessionMessage {
            id: "msg_test".into(),
            role,
            kind: MessageKind::Message,
            timestamp: "2026-12-09T10:00:00Z".into(),
            provider: None,
            model: None,
            feedback: None,
            feedback_updated_at: None,
            usage,
            work_spans: None,
            cited_source_indices: None,
            compaction: None,
            content: vec![ContentBlock::Text { text: text.into() }],
        }
    }

    #[test]
    fn anchors_on_provider_usage_and_triggers_at_95_percent() {
        let messages = vec![
            make_msg(MessageRole::User, "hi", None),
            make_msg(
                MessageRole::Assistant,
                "hello",
                Some(MessageUsage {
                    input_tokens: 94_000,
                    output_tokens: 800,
                }),
            ),
            make_msg(MessageRole::User, &"expand ".repeat(300), None),
        ];

        let ctx = SessionContextState {
            context_window_limit: 100_000,
            last_input_tokens: 94_000,
            compaction_threshold_ratio: 0.95,
            active_from_message_index: 0,
        };

        let report = evaluate_budget(Provider::OpenAi, "gpt-4o", "sys", &[], &messages, &ctx);
        assert!(report.anchored_by_provider_usage);
        assert_eq!(report.compaction_threshold_tokens, 95_000);
        assert!(report.estimated_input_tokens >= 95_000);
        assert!(report.should_compact);
    }
}
