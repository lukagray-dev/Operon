//! Filesystem watcher (`notify`) with 150ms debounce over `~/.operon/`.
//!
//! What this file does:
//! - Watches `index.json`, `config/`, `memory/`, and `sessions/` so edits made by Desktop,
//!   VS Code, or Chrome propagate immediately to all open UI sidebars.
//!
//! How it connects:
//! - Emits `storage.changed` events through `events::session` to `operon-bridge`.
