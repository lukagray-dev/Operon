//! Thin JSON-RPC 2.0 method handlers bridging frontend requests to `operon-rs`.
//!
//! What this module does:
//! - Routes dot-namespaced methods (`system.*`, `session.*`, `approval.*`,
//!   `settings.*`, `provider.*`, `sync.*`, `remote.*`, `browser.result`).
//! - Deserializes typed request params, invokes `operon-rs`, and maps `OperonError`
//!   into structured JSON-RPC errors without embedding domain or storage logic here.
//!
//! How it connects:
//! - Invoked concurrently (`tokio::spawn`) by `RpcRouter` in `lib.rs` and `bin/operon.rs`.
//! - Calls into `operon_rs` and reads/updates per-session handles in `BridgeState`.

pub mod approval;
pub mod provider;
pub mod session;
pub mod settings;
pub mod sync;
