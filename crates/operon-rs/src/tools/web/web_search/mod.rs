//! `web_search` tool module: Live DuckDuckGo search (zero API key required) returning ranked titles, URLs, and snippets.
//!
//! How it connects:
//! - Registered by `tools::dispatcher::register` and invoked by `tools::dispatcher::dispatch`.

pub mod args;
pub mod error;
pub mod executor;
pub mod output;

#[cfg(test)]
mod tests;
