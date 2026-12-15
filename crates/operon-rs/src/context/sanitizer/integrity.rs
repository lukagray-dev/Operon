//! UI metadata stripping, provider-switch signature hygiene, and turn integrity checks.
//!
//! What this file does:
//! - Strips UI-only fields (`work_spans`, `feedback`, `feedback_updated_at`, `usage`,
//!   `cited_source_indices`, `permission`, `subagent_session_id`, `duration_ms`,
//!   `assigned_source_indices`) before sending messages to any LLM API.
//! - Preserves `Thinking.provider_meta` signatures ONLY when the stored message's
//!   provider matches the active `Provider` (stripping foreign signatures so mid-session
//!   provider switching never triggers API signature validation errors).
//! - Deduplicates repeated `tool_use.id` entries within a slice.
//!
//! How it connects:
//! - Called inside `context::sanitizer::sanitize_for_provider`.

use std::collections::HashSet;

use crate::context::types::{ContentBlock, MessageKind, MessageRole, SessionMessage};
use crate::providers::Provider;

/// Strips UI-only metadata and foreign provider signatures, and deduplicates `tool_use.id`s.
#[must_use]
pub fn clean_messages_for_wire(
    messages: &[SessionMessage],
    active_provider: Provider,
) -> Vec<SessionMessage> {
    let active_id = active_provider.id();
    let mut seen_tool_use_ids: HashSet<String> = HashSet::new();
    let mut out: Vec<SessionMessage> = Vec::with_capacity(messages.len());

    for msg in messages {
        let same_provider = msg
            .provider
            .as_deref()
            .is_some_and(|p| p.eq_ignore_ascii_case(active_id));

        let mut cleaned_blocks = Vec::with_capacity(msg.content.len());
        for block in &msg.content {
            match block {
                ContentBlock::Text { text } => {
                    if !text.is_empty() {
                        cleaned_blocks.push(ContentBlock::Text { text: text.clone() });
                    }
                }
                ContentBlock::Thinking {
                    text,
                    provider_meta,
                } => {
                    // Only keep `provider_meta` (e.g., Anthropic `signature` or Gemini
                    // `thoughtSignature`) when sending back to the SAME provider that created it.
                    let kept_meta = if same_provider {
                        provider_meta.clone()
                    } else {
                        None
                    };
                    if !text.is_empty() || kept_meta.is_some() {
                        cleaned_blocks.push(ContentBlock::Thinking {
                            text: text.clone(),
                            provider_meta: kept_meta,
                        });
                    }
                }
                ContentBlock::ToolUse {
                    id, name, input, ..
                } => {
                    if seen_tool_use_ids.insert(id.clone()) {
                        cleaned_blocks.push(ContentBlock::ToolUse {
                            id: id.clone(),
                            name: name.clone(),
                            input: input.clone(),
                            // Always strip policy audit & subagent ID metadata before LLM dispatch.
                            permission: None,
                            subagent_session_id: None,
                        });
                    }
                }
                ContentBlock::ToolResult {
                    tool_use_id,
                    name,
                    content,
                    is_error,
                    ..
                } => {
                    cleaned_blocks.push(ContentBlock::ToolResult {
                        tool_use_id: tool_use_id.clone(),
                        name: name.clone(),
                        content: content.clone(),
                        is_error: *is_error,
                        duration_ms: None,
                        file_outcomes: Vec::new(),
                        assigned_source_indices: None,
                    });
                }
                ContentBlock::MediaRef {
                    media_id,
                    mime_type,
                    filename,
                    size_bytes,
                } => {
                    cleaned_blocks.push(ContentBlock::MediaRef {
                        media_id: media_id.clone(),
                        mime_type: mime_type.clone(),
                        filename: filename.clone(),
                        size_bytes: *size_bytes,
                    });
                }
            }
        }

        if cleaned_blocks.is_empty() && msg.kind != MessageKind::Message {
            continue;
        }

        let cleaned_msg = SessionMessage {
            id: msg.id.clone(),
            role: msg.role,
            kind: msg.kind,
            timestamp: msg.timestamp.clone(),
            provider: msg.provider.clone(),
            model: msg.model.clone(),
            feedback: None,
            feedback_updated_at: None,
            usage: None,
            work_spans: None,
            cited_source_indices: None,
            compaction: msg.compaction.clone(),
            content: cleaned_blocks,
        };

        // Coalesce consecutive messages sharing the same conversational role (`User`+`User`
        // or `Assistant`+`Assistant`) unless separated by system markers or tool messages.
        if let Some(prev) = out.last_mut()
            && prev.role == cleaned_msg.role
            && prev.kind == MessageKind::Message
            && cleaned_msg.kind == MessageKind::Message
            && matches!(cleaned_msg.role, MessageRole::User | MessageRole::Assistant)
        {
            prev.content.extend(cleaned_msg.content);
        } else {
            out.push(cleaned_msg);
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn strips_ui_metadata_and_foreign_signatures_on_provider_switch() {
        let mut meta = BTreeMap::new();
        meta.insert(
            "anthropic_signature".to_string(),
            serde_json::Value::String("sig_123".to_string()),
        );

        let assistant_msg = SessionMessage {
            id: "msg_1".into(),
            role: MessageRole::Assistant,
            kind: MessageKind::Message,
            timestamp: "2026-12-09T10:00:00Z".into(),
            provider: Some("anthropic".into()),
            model: Some("claude-sonnet-4-6".into()),
            feedback: Some(crate::context::types::MessageFeedbackValue::Like),
            feedback_updated_at: Some("2026-12-09T10:01:00Z".into()),
            usage: Some(crate::context::types::MessageUsage {
                input_tokens: 100,
                output_tokens: 50,
            }),
            work_spans: Some(vec![]),
            cited_source_indices: Some(vec![1]),
            compaction: None,
            content: vec![
                ContentBlock::Thinking {
                    text: "hmm".into(),
                    provider_meta: Some(meta),
                },
                ContentBlock::Text {
                    text: "hello".into(),
                },
            ],
        };

        // Same provider keeps `provider_meta` while stripping UI-only fields.
        let same =
            clean_messages_for_wire(std::slice::from_ref(&assistant_msg), Provider::Anthropic);
        assert!(same[0].feedback.is_none());
        assert!(same[0].work_spans.is_none());
        assert!(same[0].usage.is_none());
        assert!(same[0].cited_source_indices.is_none());
        match &same[0].content[0] {
            ContentBlock::Thinking { provider_meta, .. } => assert!(provider_meta.is_some()),
            _ => panic!("expected thinking block"),
        }

        // Switching to OpenAI strips Anthropic's `provider_meta`.
        let switched = clean_messages_for_wire(&[assistant_msg], Provider::OpenAi);
        match &switched[0].content[0] {
            ContentBlock::Thinking { provider_meta, .. } => assert!(provider_meta.is_none()),
            _ => panic!("expected thinking block"),
        }
    }
}
