//! Self-contained Operon core engine crate (`operon-rs`).
//!
//! What this file does:
//! - Declares every internal subsystem of the Operon engine as Rust modules
//!   (rather than splitting them into dozens of sub-crates).
//! - Exposes the public engine facade and `prelude` consumed by `operon-bridge`
//!   (which wraps this engine in JSON-RPC 2.0 for Desktop, VS Code, Chrome, and Mobile).
//!
//! How subsystems connect (bottom-to-top, acyclic flow):
//! - `error` & `events` & `providers` -> shared primitives (zero internal deps).
//! - `config` & `sync` & `policy` -> `~/.operon/` JSON/MD persistence, Drive sync, and security gates.
//! - `context` -> canonical message types, provider wire adapters, sanitizer, token tracker, compaction.
//! - `tools` & `mcp` -> built-in 21+ tools, 6 browser tools (`BrowserHost`), and MCP client.
//! - `session` -> core `SessionRunner` loop + bundle store for Work, Channel, and AI Research.
//! - `channels` & `cron` -> external WhatsApp/Telegram connectors and scheduled jobs (non-mobile).

pub mod config;
pub mod context;
pub mod error;
pub mod events;
pub mod policy;
pub mod providers;
pub mod session;
pub mod sync;
pub mod tools;

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod channels;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod cron;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod mcp;

