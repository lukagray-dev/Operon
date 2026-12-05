//! `memory_search` tool module: Regex/keyword search across active role's `*.md` memory files (reuses `tools::fs::grep_search`).
//!
//! How it connects:
//! - Registered by `tools::dispatcher::register` and invoked by `tools::dispatcher::dispatch`.

pub mod args;
pub mod error;
pub mod executor;
pub mod output;

#[cfg(test)]
mod tests;
