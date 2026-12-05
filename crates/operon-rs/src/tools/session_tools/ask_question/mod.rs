//! `ask_question` tool module: Always-allowed interactive clarification prompt (suspends turn via `events::session::SessionEvent::AskQuestion`).
//!
//! How it connects:
//! - Registered by `tools::dispatcher::register` and invoked by `tools::dispatcher::dispatch`.

pub mod args;
pub mod error;
pub mod executor;
pub mod output;

#[cfg(test)]
mod tests;
