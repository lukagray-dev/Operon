//! Pure non-destructive sliding-bookmark compaction algorithm (zero I/O).
//!
//! What this file does:
//! - Identifies the exact active slice `messages[active_from_message_index .. latest_user_turn_start]`
//!   to summarize before answering the user's newest message.
//! - Formats a readable transcript for the summarization LLM call and inserts the
//!   resulting `kind: "compaction"` system checkpoint immediately before the newest
//!   user turn, advancing `active_from_message_index` without deleting prior history.
//!
//! How it connects:
//! - Driven by `session::runner::compaction` whenever `token_tracker` crosses `95%`.

use chrono::Utc;
use ulid::Ulid;

use crate::context::types::{
    CompactionRecord, ContentBlock, MessageKind, MessageRole, SessionBundle, SessionMessage,
};

use super::prompt::COMPACTION_INSTRUCTIONS;

/// Slice indices and summarization transcript prepared for a compaction LLM call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompactionPlan {
    /// Start index (`active_from_message_index`).
    pub slice_start: usize,
    /// Index where the new `kind: "compaction"` checkpoint will be inserted
    /// (immediately before the newest user prompt / `turn_timestamp`).
    pub insert_index: usize,
    /// Formatted plain-text history + `COMPACTION_INSTRUCTIONS` prompt.
    pub summarization_prompt: String,
}

/// Finds the start of the latest user turn (including its paired `turn_timestamp`
/// immediately preceding it, if present) and prepares a [`CompactionPlan`].
///
/// Returns `None` if there is nothing prior to the latest user turn to compact.
#[must_use]
pub fn prepare_compaction(
    messages: &[SessionMessage],
    active_from: usize,
) -> Option<CompactionPlan> {
    let start = active_from.min(messages.len());
    let latest_user_idx = messages
        .iter()
        .rposition(|m| m.role == MessageRole::User && m.kind == MessageKind::Message)?;

    // Keep the paired `turn_timestamp` attached to the latest user turn so it stays
    // in the active window after compaction.
    let turn_start = if latest_user_idx > 0
        && messages[latest_user_idx - 1].kind == MessageKind::TurnTimestamp
    {
        latest_user_idx - 1
    } else {
        latest_user_idx
    };

    if turn_start <= start {
        return None;
    }

    let history_slice = &messages[start..turn_start];
    let formatted_history = format_slice_for_summary(history_slice);
    if formatted_history.trim().is_empty() {
        return None;
    }

    let summarization_prompt = build_summarization_prompt(&formatted_history, None);

    Some(CompactionPlan {
        slice_start: start,
        insert_index: turn_start,
        summarization_prompt,
    })
}

/// Prepares a manual `/compact` plan covering the entire active slice
/// `messages[active_from..messages.len()]`, optionally appending user focus instructions.
///
/// Returns `None` if there are no new non-checkpoint, non-timestamp messages to compact.
#[must_use]
pub fn prepare_manual_compaction(
    messages: &[SessionMessage],
    active_from: usize,
    focus_instructions: Option<&str>,
) -> Option<CompactionPlan> {
    let start = active_from.min(messages.len());
    let end = messages.len();
    if start >= end {
        return None;
    }

    let history_slice = &messages[start..end];
    let has_compactable_turn = history_slice
        .iter()
        .any(|m| !matches!(m.kind, MessageKind::Compaction | MessageKind::TurnTimestamp));
    if !has_compactable_turn {
        return None;
    }

    let formatted_history = format_slice_for_summary(history_slice);
    if formatted_history.trim().is_empty() {
        return None;
    }

    let summarization_prompt = build_summarization_prompt(&formatted_history, focus_instructions);

    Some(CompactionPlan {
        slice_start: start,
        insert_index: end,
        summarization_prompt,
    })
}

fn build_summarization_prompt(formatted_history: &str, focus_instructions: Option<&str>) -> String {
    let mut prompt = format!(
        "=== CONVERSATION HISTORY TO COMPACT ===\n\n{formatted_history}\n\n{COMPACTION_INSTRUCTIONS}"
    );
    if let Some(focus) = focus_instructions.map(str::trim).filter(|s| !s.is_empty()) {
        prompt.push_str(&format!(
            "\n\n=== USER COMPACTION FOCUS ===\nPrioritize preserving and highlighting details relevant to the following instructions from the user:\n{focus}"
        ));
    }
    prompt
}

/// Applies the generated compaction summary non-destructively to `bundle`, inserting a
/// `role: "system"`, `kind: "compaction"` checkpoint at `plan.insert_index` and moving
/// `bundle.context.active_from_message_index` forward to that checkpoint.
pub fn apply_compaction_checkpoint(
    bundle: &mut SessionBundle,
    plan: &CompactionPlan,
    summary: String,
    tokens_before: u64,
    tokens_after: u64,
) -> usize {
    let trimmed_summary = summary.trim().to_string();
    let checkpoint = SessionMessage {
        id: format!("msg_{}", Ulid::new()),
        role: MessageRole::System,
        kind: MessageKind::Compaction,
        timestamp: Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        provider: None,
        model: None,
        feedback: None,
        feedback_updated_at: None,
        usage: None,
        work_spans: None,
        cited_source_indices: None,
        compaction: Some(CompactionRecord {
            tokens_before,
            tokens_after,
            summary: Some(trimmed_summary.clone()),
        }),
        content: vec![ContentBlock::Text {
            text: trimmed_summary,
        }],
    };

    let idx = plan.insert_index.min(bundle.messages.len());
    bundle.messages.insert(idx, checkpoint);
    bundle.context.active_from_message_index = idx;
    idx
}

fn format_slice_for_summary(slice: &[SessionMessage]) -> String {
    let mut lines = Vec::new();
    for msg in slice {
        if msg.kind == MessageKind::TurnTimestamp {
            continue;
        }
        let role_label = match (msg.role, msg.kind) {
            (MessageRole::System, MessageKind::Compaction) => "PRIOR COMPACTION SUMMARY",
            (MessageRole::System, _) => "SYSTEM",
            (MessageRole::User, _) => "USER",
            (MessageRole::Assistant, _) => "ASSISTANT",
            (MessageRole::Tool, _) => "TOOL RESULT",
        };
        let mut parts = Vec::new();
        for block in &msg.content {
            match block {
                ContentBlock::Text { text } if !text.trim().is_empty() => {
                    parts.push(text.trim().to_string());
                }
                ContentBlock::Thinking { .. } => {}
                ContentBlock::ToolUse { name, input, .. } => {
                    parts.push(format!("[tool_use {name}: {input}]"));
                }
                ContentBlock::ToolResult {
                    name,
                    content,
                    is_error,
                    ..
                } => {
                    let prefix = if *is_error { "ERROR" } else { "OK" };
                    let snippet: String = content.chars().take(1200).collect();
                    parts.push(format!("[tool_result {name} ({prefix})]:\n{snippet}"));
                }
                ContentBlock::MediaRef {
                    filename,
                    mime_type,
                    ..
                } => {
                    parts.push(format!("[attachment: {filename} ({mime_type})]"));
                }
                _ => {}
            }
        }
        if !parts.is_empty() {
            lines.push(format!("### {role_label}\n{}", parts.join("\n")));
        }
    }
    lines.join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::schema::{HostKind, SessionMode};
    use crate::context::types::{SESSION_BUNDLE_SCHEMA_VERSION, SessionContextState};

    fn make_msg(id: &str, role: MessageRole, kind: MessageKind, text: &str) -> SessionMessage {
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
            content: vec![ContentBlock::Text { text: text.into() }],
        }
    }

    #[test]
    fn sliding_bookmark_compacts_twice_without_losing_history() {
        let mut bundle = SessionBundle {
            version: SESSION_BUNDLE_SCHEMA_VERSION,
            id: "wrk_01".into(),
            title: "Long session".into(),
            mode: SessionMode::Work,
            host: Some(HostKind::Desktop),
            connector_id: None,
            connector_peer_id: None,
            mcp_server_ids: Default::default(),
            parent_session_id: None,
            forked_from: None,
            workspace_dir: None,
            provider: None,
            model: None,
            created_at: "2026-12-09T10:00:00Z".into(),
            updated_at: "2026-12-09T10:00:00Z".into(),
            todos: None,
            context: SessionContextState::default(),
            initial_snapshot: None,
            sources: None,
            messages: vec![
                make_msg(
                    "m0",
                    MessageRole::System,
                    MessageKind::TurnTimestamp,
                    "> ts 1",
                ),
                make_msg(
                    "m1",
                    MessageRole::User,
                    MessageKind::Message,
                    "First prompt",
                ),
                make_msg(
                    "m2",
                    MessageRole::Assistant,
                    MessageKind::Message,
                    "First reply",
                ),
                make_msg(
                    "m3",
                    MessageRole::System,
                    MessageKind::TurnTimestamp,
                    "> ts 2",
                ),
                make_msg(
                    "m4",
                    MessageRole::User,
                    MessageKind::Message,
                    "Latest prompt",
                ),
            ],
        };

        // Compaction #1: compacts m0..m3, inserts checkpoint at index 3, pushes m3/m4 to 4/5.
        let plan1 = prepare_compaction(&bundle.messages, bundle.context.active_from_message_index)
            .expect("compaction plan 1");
        assert_eq!(plan1.slice_start, 0);
        assert_eq!(plan1.insert_index, 3);
        let idx1 =
            apply_compaction_checkpoint(&mut bundle, &plan1, "Checkpoint 1".into(), 190_000, 1_500);
        assert_eq!(idx1, 3);
        assert_eq!(bundle.context.active_from_message_index, 3);
        assert_eq!(bundle.messages.len(), 6);
        assert_eq!(bundle.messages[4].id, "m3");
        assert_eq!(bundle.messages[5].id, "m4");

        // Append another assistant reply + new user turn, then run Compaction #2.
        bundle.messages.push(make_msg(
            "m5",
            MessageRole::Assistant,
            MessageKind::Message,
            "Second reply",
        ));
        bundle.messages.push(make_msg(
            "m6",
            MessageRole::System,
            MessageKind::TurnTimestamp,
            "> ts 3",
        ));
        bundle.messages.push(make_msg(
            "m7",
            MessageRole::User,
            MessageKind::Message,
            "Third prompt",
        ));

        let plan2 = prepare_compaction(&bundle.messages, bundle.context.active_from_message_index)
            .expect("compaction plan 2");
        assert_eq!(plan2.slice_start, 3);
        assert!(
            plan2
                .summarization_prompt
                .contains("PRIOR COMPACTION SUMMARY")
        );
        let idx2 =
            apply_compaction_checkpoint(&mut bundle, &plan2, "Checkpoint 2".into(), 192_000, 1_800);
        assert_eq!(bundle.context.active_from_message_index, idx2);
        // Original messages 0..3 remain untouched in history!
        assert_eq!(bundle.messages[1].id, "m1");
        assert_eq!(bundle.messages[3].kind, MessageKind::Compaction);
        assert_eq!(bundle.messages[idx2].kind, MessageKind::Compaction);
    }

    #[test]
    fn manual_compaction_covers_full_active_slice_and_includes_focus_prompt() {
        let mut messages = vec![
            make_msg(
                "m0",
                MessageRole::System,
                MessageKind::TurnTimestamp,
                "> ts 1",
            ),
            make_msg("m1", MessageRole::User, MessageKind::Message, "Build auth"),
            make_msg(
                "m2",
                MessageRole::Assistant,
                MessageKind::Message,
                "Added login route",
            ),
        ];

        assert!(prepare_manual_compaction(&[], 0, None).is_none());

        let plan = prepare_manual_compaction(&messages, 0, Some("Preserve exact API paths"))
            .expect("manual compaction plan");
        assert_eq!(plan.slice_start, 0);
        assert_eq!(plan.insert_index, messages.len());
        assert!(plan.summarization_prompt.contains("Added login route"));
        assert!(
            plan.summarization_prompt
                .contains("=== USER COMPACTION FOCUS ===")
        );
        assert!(
            plan.summarization_prompt
                .contains("Preserve exact API paths")
        );

        // Applying checkpoint leaves zero new turns after the checkpoint.
        messages.push(make_msg(
            "cmp1",
            MessageRole::System,
            MessageKind::Compaction,
            "Summary 1",
        ));
        assert!(prepare_manual_compaction(&messages, 3, None).is_none());

        // Adding a new turn enables another manual compaction referencing the prior summary.
        messages.push(make_msg(
            "m3",
            MessageRole::User,
            MessageKind::Message,
            "Add OAuth",
        ));
        let plan2 =
            prepare_manual_compaction(&messages, 3, None).expect("second manual compaction plan");
        assert!(
            plan2
                .summarization_prompt
                .contains("PRIOR COMPACTION SUMMARY")
        );
        assert!(plan2.summarization_prompt.contains("Add OAuth"));
    }
}
