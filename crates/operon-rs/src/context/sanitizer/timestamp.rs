//! Per-turn `turn_timestamp` builder and wire-folding helpers.
//!
//! What this file does:
//! - Formats lightweight `> Date & Time: YYYY-MM-DD | HH:MM:SS TZ` markers inserted
//!   immediately before every user prompt (`docs/SYSTEM-PROMPT-AND-SESSIONS.md`).
//! - Extracts or folds `turn_timestamp` text into the top of the subsequent `user`
//!   message when targeting Anthropic or Gemini (which enforce strict `user` / `model`
//!   alternation and reject mid-conversation `system` roles).
//!
//! How it connects:
//! - Used by `session::runner` when appending user prompts and by `context::normalize::{anthropic, google}`.

use chrono::{DateTime, Local, Utc};
use ulid::Ulid;

use crate::context::types::{ContentBlock, MessageKind, MessageRole, SessionMessage};

/// Formats a local date (`YYYY-MM-DD`) and time with offset/tz (`HH:MM:SS UTC±HH:MM`)
/// from the current local clock.
#[must_use]
pub fn format_local_date_time(now: DateTime<Local>) -> (String, String) {
    let date = now.format("%Y-%m-%d").to_string();
    let time = now.format("%H:%M:%S %Z").to_string();
    (date, time)
}

/// Formats the exact per-turn system injection string:
/// `> Date & Time: YYYY-MM-DD | HH:MM:SS TZ`.
#[must_use]
pub fn format_turn_timestamp_line(now: DateTime<Local>) -> String {
    let (date, time) = format_local_date_time(now);
    format!("> Date & Time: {date} | {time}")
}

/// Builds a persisted `role: "system"`, `kind: "turn_timestamp"` [`SessionMessage`].
#[must_use]
pub fn build_turn_timestamp_message(now: DateTime<Local>) -> SessionMessage {
    SessionMessage {
        id: format!("msg_{}", Ulid::new()),
        role: MessageRole::System,
        kind: MessageKind::TurnTimestamp,
        timestamp: now
            .with_timezone(&Utc)
            .to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        provider: None,
        model: None,
        feedback: None,
        feedback_updated_at: None,
        usage: None,
        work_spans: None,
        cited_source_indices: None,
        compaction: None,
        content: vec![ContentBlock::Text {
            text: format_turn_timestamp_line(now),
        }],
    }
}

/// Concatenates plain text blocks inside a `turn_timestamp` or `compaction` message.
#[must_use]
pub fn extract_plain_text(msg: &SessionMessage) -> String {
    msg.content
        .iter()
        .filter_map(|b| match b {
            ContentBlock::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Folds `kind: "turn_timestamp"` system messages cleanly into the top of the
/// immediately following `user` turn so Anthropic and Gemini keep strict
/// alternating `user` / `model` roles.
///
/// Also translates any `kind: "compaction"` system checkpoint into a leading
/// `user` context-checkpoint turn if placed mid-history.
#[must_use]
pub fn fold_system_injections_for_strict_roles(messages: &[SessionMessage]) -> Vec<SessionMessage> {
    let mut out: Vec<SessionMessage> = Vec::with_capacity(messages.len());
    let mut pending_prefixes: Vec<String> = Vec::new();

    for msg in messages {
        if msg.role == MessageRole::System {
            let text = extract_plain_text(msg);
            if !text.trim().is_empty() {
                if msg.kind == MessageKind::Compaction {
                    pending_prefixes.push(format!(
                        "=== SESSION COMPACTION CHECKPOINT ===\n{}",
                        text.trim()
                    ));
                } else {
                    pending_prefixes.push(text.trim().to_string());
                }
            }
            continue;
        }

        let mut cloned = msg.clone();
        if cloned.role == MessageRole::User && !pending_prefixes.is_empty() {
            let prefix = pending_prefixes.join("\n\n");
            pending_prefixes.clear();
            cloned
                .content
                .insert(0, ContentBlock::Text { text: prefix });
        }
        out.push(cloned);
    }

    // If a compaction/timestamp somehow sits at the very end with no following user turn,
    // emit it as a synthetic user turn so it is never silently lost.
    if !pending_prefixes.is_empty() {
        out.push(SessionMessage {
            id: format!("msg_{}", Ulid::new()),
            role: MessageRole::User,
            kind: MessageKind::Message,
            timestamp: Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            provider: None,
            model: None,
            feedback: None,
            feedback_updated_at: None,
            usage: None,
            work_spans: None,
            cited_source_indices: None,
            compaction: None,
            content: vec![ContentBlock::Text {
                text: pending_prefixes.join("\n\n"),
            }],
        });
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn turn_timestamp_formats_and_folds_into_next_user_turn() {
        let fixed = Local.with_ymd_and_hms(2026, 12, 9, 14, 30, 5).unwrap();
        let ts_msg = build_turn_timestamp_message(fixed);
        assert_eq!(ts_msg.role, MessageRole::System);
        assert_eq!(ts_msg.kind, MessageKind::TurnTimestamp);
        assert!(extract_plain_text(&ts_msg).starts_with("> Date & Time: 2026-12-09 | 14:30:05"));

        let user_msg = SessionMessage {
            id: "msg_user".into(),
            role: MessageRole::User,
            kind: MessageKind::Message,
            timestamp: "2026-12-09T09:00:05Z".into(),
            provider: None,
            model: None,
            feedback: None,
            feedback_updated_at: None,
            usage: None,
            work_spans: None,
            cited_source_indices: None,
            compaction: None,
            content: vec![ContentBlock::Text {
                text: "Hello Operon".into(),
            }],
        };

        let folded = fold_system_injections_for_strict_roles(&[ts_msg, user_msg]);
        assert_eq!(folded.len(), 1);
        assert_eq!(folded[0].role, MessageRole::User);
        assert_eq!(folded[0].content.len(), 2);
    }
}
