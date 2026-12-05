//! `browser_scroll` tool module: Scroll browser viewport or a scrollable `[eN]` container (`up`, `down`, `top`, `bottom`).
//!
//! How it connects:
//! - Registered by `tools::dispatcher::register` and invoked by `tools::dispatcher::dispatch`.

pub mod args;
pub mod error;
pub mod executor;
pub mod output;

#[cfg(test)]
mod tests;
