//! `edit_file` tool module: Multi-hunk surgical `old_string -> new_string` patcher with exact + 6-pass fuzzy line-sequence matching.
//!
//! How it connects:
//! - Registered by `tools::dispatcher::register` and invoked by `tools::dispatcher::dispatch`.
//! - Uses `config::atomic` for crash-safe disk updates.

pub mod args;
pub mod error;
pub mod executor;
pub mod output;

#[cfg(test)]
mod tests;
