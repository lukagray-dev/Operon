//! Summarizes `messages[active_from_message_index .. latest_user_turn_start]` and produces the `kind: "compaction"` checkpoint.
//!
//! What this file does:
//! - Preserves full history in `session.messages` while advancing `active_from_message_index`.
//! - Never alters top-level `todos`, `sources`, `PLAN.md`, or `SUMMARY.md`.
