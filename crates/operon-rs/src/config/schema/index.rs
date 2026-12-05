//! Schema for `~/.operon/index.json` (lightweight global session manifest for `< 2ms` sidebar load & sync).
//!
//! What this file does:
//! - Tracks `id` (`res_`/`wrk_`/`chn_`), `mode`, `channel`, `role`, `title`, `host`, `workspace_dir`,
//!   timestamps, `message_count`, `pinned`, `archived`, and `content_hash` (`sha256:...`).
//!
//! How it connects:
//! - Updated atomically by `session::store` on create/turn/rollback/fork/delete and diffed by `sync::drive`.
