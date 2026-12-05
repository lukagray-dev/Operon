//! Mobile Remote Cockpit WebSocket client (`remote.*`).
//!
//! What this file does:
//! - Lists paired online Desktop/VS Code instances (`remote.devices`), opens an
//!   authenticated WebSocket connection (`remote.connect`), and proxies remote
//!   Work-mode JSON-RPC 2.0 requests (`session.send`, `approval.respond`, etc.)
//!   to the target host while receiving streamed `SessionEvent` notifications.
//!
//! How it connects:
//! - Authenticates using the Google ID token from `operon_rs::sync::oauth`.
//! - Called by `handlers` when Mobile targets a remote Desktop/VS Code session.
