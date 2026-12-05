//! `browser_navigate` tool module: Navigate tab to HTTP(S) URL or trigger `back` / `forward` / `reload` (invalidates stale refs).
//!
//! How it connects:
//! - Registered by `tools::dispatcher::register` and invoked by `tools::dispatcher::dispatch`.

pub mod args;
pub mod error;
pub mod executor;
pub mod output;

#[cfg(test)]
mod tests;
