//! Reverse-RPC implementation of `operon_rs::tools::browser::BrowserHost`.
//!
//! What this file does:
//! - Implements `BrowserHost` so `operon-rs`'s 6 `browser_*` tools can execute
//!   against either:
//!   1. `apps/chrome` (`background.js` over Native Messaging reverse-RPC), or
//!   2. Desktop Chrome DevTools Protocol (CDP) / an attached Chrome extension.
//! - Generates a reverse-RPC request ID, registers a `oneshot::Sender` inside
//!   `BridgeState::pending_reverse_calls`, sends `browser.call` over `RpcSink`,
//!   and resolves when `browser.result` returns from the browser host.
//!
//! How it connects:
//! - Passed into `operon-rs` on non-mobile Desktop/Chrome sessions; omitted on Mobile.
