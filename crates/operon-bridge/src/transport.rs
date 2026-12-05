//! Async `RpcSink` transport abstraction across all 4 host surfaces.
//!
//! What this file does:
//! - Defines the `RpcSink` trait for sending JSON-RPC responses, notifications,
//!   and reverse-RPC requests through a single thread-safe writer per connection.
//! - Concrete implementations live in:
//!   - `bin/operon.rs` (`--stdio` newline-delimited JSON and `--native-messaging` 4-byte LE frames).
//!   - `apps/tauri/src-tauri` (`#[cfg(mobile)]` Tauri event emitter `operon:rpc`).
//!   - `remote` (outbound WebSocket connection to the stateless relay).
//!
//! How it connects:
//! - Consumed by `host::event_pump` (to push streaming `SessionEvent`s) and
//!   `host::browser_bridge` (to dispatch reverse `browser.call` requests).
