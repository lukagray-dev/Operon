//! Configuration, permissions, memory, MCP, channels, and cron RPC handlers (`settings.*`).
//!
//! What this file does:
//! - Exposes typed read/write RPC endpoints over `operon_rs::config` and
//!   `operon_rs::tools::memory` (`settings.get`, `settings.save_app`,
//!   `settings.save_profile`, `settings.save_permissions`, `settings.save_channels`,
//!   `settings.save_mcp`, `settings.save_cron`, `settings.memory_*`).
//!
//! How it connects:
//! - Delegates all atomic JSON/Markdown I/O and cross-OS path preservation to `operon-rs`.
