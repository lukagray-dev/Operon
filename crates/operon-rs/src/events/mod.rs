//! Pure-type bidirectional event & command channel definitions.
//!
//! What this module does:
//! - Defines `SessionEvent` (engine -> host/UI) and `SessionCommand` (host/UI -> engine)
//!   passed over `tokio::sync::mpsc` channels with zero I/O or transport coupling.
//!
//! How it connects:
//! - Produced by `session::runner`, `config::watcher`, and `tools::dispatcher`.
//! - Consumed by `operon-bridge` to stream tokens, `work_spans` ticks, `storage.changed`,
//!   `ask_question` prompts, and permission approval cards to all 4 frontends.

pub mod session;
