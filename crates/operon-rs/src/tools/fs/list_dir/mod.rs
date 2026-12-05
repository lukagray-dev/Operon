//! `list_dir` tool module: Directory tree listing (`[DIR]`/`[FILE]` + human sizes, depth `1..=10`, 1,000-entry cap).
//!
//! How it connects:
//! - Registered by `tools::dispatcher::register` and invoked by `tools::dispatcher::dispatch`.

pub mod args;
pub mod error;
pub mod executor;
pub mod output;

#[cfg(test)]
mod tests;
