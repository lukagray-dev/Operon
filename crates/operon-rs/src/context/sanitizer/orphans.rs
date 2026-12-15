//! Orphaned `tool_use` and `tool_result` pruning (zero I/O).
//!
//! What this file does:
//! - Guarantees that every `ContentBlock::ToolUse` sent to an LLM API has a matching
//!   `ContentBlock::ToolResult`, and vice versa.
//! - Prevents HTTP 400 errors from OpenAI, Anthropic, and Gemini when a previous turn
//!   was cancelled or crashed between tool invocation and tool result persistence.
//!
//! How it connects:
//! - Called first inside `context::sanitizer::sanitize_for_provider`.

use std::collections::HashSet;

use crate::context::types::{ContentBlock, MessageKind, MessageRole, SessionMessage};

/// Removes unmatched `ToolUse` and `ToolResult` blocks from `messages`.
///
/// Any message whose `content` becomes completely empty after pruning is dropped
/// (except explicit user messages that somehow only had valid content already).
#[must_use]
pub fn drop_orphan_tool_blocks(messages: &[SessionMessage]) -> Vec<SessionMessage> {
    // Pass 1: Collect every `tool_use` ID and every `tool_result` ID in the slice.
    let mut use_ids: HashSet<String> = HashSet::new();
    let mut result_ids: HashSet<String> = HashSet::new();

    for msg in messages {
        for block in &msg.content {
            match block {
                ContentBlock::ToolUse { id, .. } if !id.trim().is_empty() => {
                    use_ids.insert(id.clone());
                }
                ContentBlock::ToolResult { tool_use_id, .. } if !tool_use_id.trim().is_empty() => {
                    result_ids.insert(tool_use_id.clone());
                }
                _ => {}
            }
        }
    }

    // Only IDs present on BOTH sides form a valid tool-call round-trip.
    let paired_ids: HashSet<&str> = use_ids
        .iter()
        .filter(|id| result_ids.contains(id.as_str()))
        .map(String::as_str)
        .collect();

    // Pass 2: Filter out unmatched tool blocks while keeping all other blocks intact.
    let mut cleaned = Vec::with_capacity(messages.len());
    for msg in messages {
        let mut next = msg.clone();
        next.content.retain(|block| match block {
            ContentBlock::ToolUse { id, .. } => paired_ids.contains(id.as_str()),
            ContentBlock::ToolResult { tool_use_id, .. } => {
                paired_ids.contains(tool_use_id.as_str())
            }
            _ => true,
        });

        // Drop assistant/tool messages that became completely empty after pruning
        // (for instance, a cancelled turn that only saved an orphan `tool_use`).
        let keep = !next.content.is_empty()
            || matches!(
                (next.role, next.kind),
                (MessageRole::User, MessageKind::Message)
            );
        if keep {
            cleaned.push(next);
        }
    }

    cleaned
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(
        id: &str,
        role: MessageRole,
        kind: MessageKind,
        content: Vec<ContentBlock>,
    ) -> SessionMessage {
        SessionMessage {
            id: id.into(),
            role,
            kind,
            timestamp: "2026-12-09T10:00:00Z".into(),
            provider: None,
            model: None,
            feedback: None,
            feedback_updated_at: None,
            usage: None,
            work_spans: None,
            cited_source_indices: None,
            compaction: None,
            content,
        }
    }

    #[test]
    fn drops_unpaired_tool_use_and_orphan_tool_result_while_preserving_pairs() {
        let input = vec![
            msg(
                "m1",
                MessageRole::User,
                MessageKind::Message,
                vec![ContentBlock::Text {
                    text: "Check Cargo.toml".into(),
                }],
            ),
            msg(
                "m2",
                MessageRole::Assistant,
                MessageKind::Message,
                vec![
                    ContentBlock::Text {
                        text: "Reading...".into(),
                    },
                    ContentBlock::ToolUse {
                        id: "call_paired".into(),
                        name: "read_files".into(),
                        input: serde_json::json!({}),
                        permission: None,
                        subagent_session_id: None,
                    },
                    ContentBlock::ToolUse {
                        id: "call_orphan".into(),
                        name: "run_command".into(),
                        input: serde_json::json!({}),
                        permission: None,
                        subagent_session_id: None,
                    },
                ],
            ),
            msg(
                "m3",
                MessageRole::Tool,
                MessageKind::ToolResult,
                vec![
                    ContentBlock::ToolResult {
                        tool_use_id: "call_paired".into(),
                        name: "read_files".into(),
                        content: "ok".into(),
                        is_error: false,
                        duration_ms: None,
                        file_outcomes: Vec::new(),
                        assigned_source_indices: None,
                    },
                    ContentBlock::ToolResult {
                        tool_use_id: "call_stray".into(),
                        name: "grep_search".into(),
                        content: "stray".into(),
                        is_error: false,
                        duration_ms: None,
                        file_outcomes: Vec::new(),
                        assigned_source_indices: None,
                    },
                ],
            ),
        ];

        let out = drop_orphan_tool_blocks(&input);
        assert_eq!(out.len(), 3);
        // `call_orphan` was removed from assistant message `m2`.
        assert_eq!(out[1].content.len(), 2);
        // `call_stray` was removed from tool message `m3`.
        assert_eq!(out[2].content.len(), 1);
        match &out[2].content[0] {
            ContentBlock::ToolResult { tool_use_id, .. } => assert_eq!(tool_use_id, "call_paired"),
            other => panic!("unexpected block: {other:?}"),
        }
    }
}
