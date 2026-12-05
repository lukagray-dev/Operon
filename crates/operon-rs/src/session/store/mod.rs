//! Atomic per-session bundle persistence under `~/.operon/sessions/` and `index.json` synchronization.
//!
//! How it connects:
//! - Uses `config::paths` and `config::atomic` for crash-safe updates and SHA-256 `content_hash` maintenance.

pub mod history;
pub mod media;
pub mod research;
pub mod subagent;
pub mod work;
