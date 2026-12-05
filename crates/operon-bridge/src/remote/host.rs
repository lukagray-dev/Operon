//! Desktop / VS Code Remote Control host listener.
//!
//! What this file does:
//! - Maintains an outbound authenticated WebSocket connection from the desktop
//!   `operon` daemon to the stateless relay so Mobile can reach it behind NAT.
//! - Receives remote JSON-RPC 2.0 requests, dispatches them through the local
//!   `RpcRouter` against `operon-rs`, and streams events/approval cards back.
//!
//! How it connects:
//! - Uses `operon_rs::sync::oauth` for Google ID token auth and `lib::RpcRouter`
//!   for request execution.
