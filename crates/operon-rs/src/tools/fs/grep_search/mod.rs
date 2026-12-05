//! `grep_search` tool module: Shared Rust regex content search engine with `.gitignore` awareness and context lines.
//!
//! How it connects:
//! - Registered by `tools::dispatcher::register` and invoked by `tools::dispatcher::dispatch`.
//! - Also reused directly by `tools::memory::memory_search` scoped to `memory/{owner|guest}/`.

pub mod args;
pub mod error;
pub mod executor;
pub mod output;

#[cfg(test)]
mod tests;
