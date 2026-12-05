//! Core agent runner and session bundle persistence across Work, Channel, and AI Research modes.
//!
//! How it connects:
//! - Ties together `config`, `providers`, `policy`, `context`, `tools`, `mcp`, and `events`.
//! - Driven by `operon-bridge` (for UI surfaces), `channels::router` (WhatsApp/Telegram), and `cron::scheduler`.

pub mod lifecycle;
pub mod runner;
pub mod store;
