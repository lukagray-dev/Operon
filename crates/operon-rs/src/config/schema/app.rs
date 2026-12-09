//! Schema for `~/.operon/config/config.json` (UI fonts/themes/orb preferences, `workspace.default_dir`, sync flags, and `behavior` defaults).
//!
//! How it connects:
//! - Supplies `ui` font selections to `operon-bridge` -> UI, default workspace fallbacks to `session::runner::prompt`,
//!   and `max_media_sync_bytes` (10 MB) to `sync::drive`.
