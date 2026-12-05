//! `read_files` tool module: Batch UTF-8 reader with `#start-end` / `#start-EOF` ranges, binary guard, 1,000-line cap, and fuzzy missing-file hints.
//!
//! How it connects:
//! - Registered by `tools::dispatcher::register` and invoked by `tools::dispatcher::dispatch`.

pub mod args;
pub mod error;
pub mod executor;
pub mod output;

#[cfg(test)]
mod tests;
