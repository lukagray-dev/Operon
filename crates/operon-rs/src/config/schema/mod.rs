//! Comment-free `serde_json` schemas (`version: 1`) for all files in `~/.operon/config/` and `index.json`.
//!
//! How it connects:
//! - Loaded and saved via `config::loader::persistence` and synced via `sync::drive`.

pub mod app;
pub mod channels;
pub mod cron;
pub mod index;
pub mod mcp;
pub mod permissions;
pub mod profile;
