//! `browser_snapshot` tool module: Capture readable page text + interactive accessibility tree (`[e1]..[eN]`) + optional screenshot.
//!
//! How it connects:
//! - Registered by `tools::dispatcher::register` and invoked by `tools::dispatcher::dispatch`.

pub mod args;
pub mod error;
pub mod executor;
pub mod output;

#[cfg(test)]
mod tests;
