//! Local `~/.operon/` filesystem layout, atomic JSON persistence, bootstrap, and `notify` watcher.
//!
//! What this module does:
//! - Owns every file inside `~/.operon/` except session bundle payloads (handled by `session::store`).
//! - Guarantees crash-safe atomic writes across concurrent Desktop, VS Code, and Chrome processes.
//!
//! How it connects:
//! - Initializes on boot for `session`, `policy`, `sync`, `mcp`, `channels`, and `cron`.
//! - Emits `storage.changed` notifications via `events` when watched files change on disk.

pub mod atomic;
pub mod loader;
pub mod paths;
pub mod schema;
pub mod watcher;
