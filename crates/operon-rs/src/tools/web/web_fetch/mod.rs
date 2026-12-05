//! `web_fetch` tool module: HTTP(S) webpage fetcher with loopback/link-local SSRF guard and HTML-to-Markdown extraction.
//!
//! How it connects:
//! - Registered by `tools::dispatcher::register` and invoked by `tools::dispatcher::dispatch`.

pub mod args;
pub mod error;
pub mod executor;
pub mod output;

#[cfg(test)]
mod tests;
