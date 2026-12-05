//! `browser_click` tool module: Click, focus, or toggle an interactive `[eN]` element ref with optional `press_enter`.
//!
//! How it connects:
//! - Registered by `tools::dispatcher::register` and invoked by `tools::dispatcher::dispatch`.

pub mod args;
pub mod error;
pub mod executor;
pub mod output;

#[cfg(test)]
mod tests;
