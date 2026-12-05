//! Atomic JSON load/save helpers with cross-OS `allowed_directories` preservation.
//!
//! What this file does:
//! - Preserves entries from other OS machines in `allowed_directories` verbatim when saving `permissions.json`.
//!
//! How it connects:
//! - Uses `config::atomic` and `config::schema`; called by `policy::approval`, `mcp::registry`, and `operon-bridge` settings handlers.
