//! Streaming `SessionEvent` and `storage.changed` notification pump.
//!
//! What this file does:
//! - Subscribes to `mpsc::Receiver<SessionEvent>` from `operon-rs` session runners
//!   and `config::watcher` filesystem change events.
//! - Serializes each event into a JSON-RPC 2.0 notification (`session.event`,
//!   `storage.changed`) and dispatches it through `transport::RpcSink`.
//!
//! How it connects:
//! - Consumes `operon_rs::events::session::SessionEvent`.
//! - Pushes frames to stdio, Chrome Native Messaging, Tauri Mobile events, or `remote::host`.
