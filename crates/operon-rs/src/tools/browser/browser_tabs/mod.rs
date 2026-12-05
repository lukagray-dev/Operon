//! `browser_tabs` tool module: List open browser tabs, switch active tab, open new HTTP(S) tab, or close a tab.
//!
//! How it connects:
//! - Registered by `tools::dispatcher::register` and invoked by `tools::dispatcher::dispatch`.

pub mod args;
pub mod error;
pub mod executor;
pub mod output;

#[cfg(test)]
mod tests;
