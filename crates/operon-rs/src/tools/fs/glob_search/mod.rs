//! `glob_search` tool module: `.gitignore`-aware filename glob search powered by `globset` + `ignore` (`/` normalized paths).
//!
//! How it connects:
//! - Registered by `tools::dispatcher::register` and invoked by `tools::dispatcher::dispatch`.

pub mod args;
pub mod error;
pub mod executor;
pub mod output;

#[cfg(test)]
mod tests;
