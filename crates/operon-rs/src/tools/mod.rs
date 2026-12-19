//! Tool dispatcher, `ReadLedger`, schema registry, and all built-in Work/Research/Browser tools.
//!
//! What this module does:
//! - Implements the 7 `fs_tools`, 14 `global_tools`, and 6 Owner-only `browser_tools`.
//! - Enforces pure raw-text `=== ... ===` outputs, shallow 1B-3B-friendly schemas (no `oneOf` or `default`),
//!   and the 3-part self-correcting error contract (`What failed` / `Context` / `How to fix`).
//!
//! How it connects:
//! - Called by `session::runner::tool_dispatch` after `policy::evaluator` approves execution.
//! - Reuses `config::atomic` for crash-safe writes and `providers::capabilities` for `view_media`.

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod browser;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod cron;
pub mod dispatcher;
pub mod fs;
pub mod memory;
pub mod session_tools;
pub mod shared;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod shell;
pub mod web;
