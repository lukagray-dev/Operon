//! `subagent` tool module: Schema, validation, and output formatting for spawning an isolated child worker (`sub_<ULID>.json`).
//!
//! How it connects:
//! - Registered by `tools::dispatcher::register` and invoked by `tools::dispatcher::dispatch`.
//! - Actual child loop execution is handled by `session::runner::subagent` (with `subagent` stripped from child `loaded_tools`).

pub mod args;
pub mod error;
pub mod executor;
pub mod output;

#[cfg(test)]
mod tests;
