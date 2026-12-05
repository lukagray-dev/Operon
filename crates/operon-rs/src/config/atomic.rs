//! Crash-safe atomic file writer and per-file async mutex lock registry.
//!
//! What this file does:
//! - Implements write-to-`.tmp-<uuid>` -> `sync_all()` -> `std::fs::rename` so concurrent readers
//!   (Desktop, VS Code, Chrome) never observe torn or half-written JSON/Markdown files.
//! - Maintains an in-process per-path `tokio::sync::Mutex` so concurrent subagents/cron never clobber.
//!
//! How it connects:
//! - Called by `config::loader::persistence`, `session::store`, `sync::drive`, and `tools::fs::{write_file, edit_file}`.
