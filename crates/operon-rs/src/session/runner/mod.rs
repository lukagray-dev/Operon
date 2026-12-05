//! `SessionRunner` orchestrating the turn loop across Work, Channel, and AI Research sessions.
//!
//! How it connects:
//! - Receives user prompts and `SessionCommand`s from `operon-bridge` / `channels` / `cron`.
//! - Emits `SessionEvent`s over `events::session`.

pub mod citations;
pub mod commands;
pub mod compaction;
pub mod http;
pub mod loop_impl;
pub mod prompt;
pub mod subagent;
pub mod tool_dispatch;
pub mod work_spans;
