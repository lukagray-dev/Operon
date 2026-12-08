//! Session lifecycle and turn-execution RPC handlers (`session.*`).
//!
//! What this file does:
//! - Handles `session.list`, `session.get`, `session.create`, `session.send`,
//!   `session.cancel`, `session.rollback`, `session.fork`, `session.feedback`,
//!   `session.move`, `session.rename`, `session.pin`, `session.archive`,
//!   `session.delete`, `workspace.branches`, and `workspace.checkout`.
//! - Stores each active session's `mpsc::Sender<SessionCommand>` in `BridgeState`
//!   (keyed by `session_id`, zero global statics) so multiple sessions, subagents,
//!   and background jobs never collide.
//!
//! How it connects:
//! - Calls `operon_rs::session::{runner, store}` and connects `host::event_pump`
//!   to stream turn progress back through `transport::RpcSink`.
