//! `run_command` tool module: Stateless OS subprocess runner (`CI=true`, `GIT_TERMINAL_PROMPT=0`, `NO_COLOR=1`, 10k-char cap, 1..=300s timeout).
//!
//! How it connects:
//! - Registered by `tools::dispatcher::register` and invoked by `tools::dispatcher::dispatch`.

pub mod args;
pub mod error;
pub mod executor;
pub mod output;

#[cfg(test)]
mod tests;
