//! Grounded internet tools (`web_search` and `web_fetch`) shared by Operon Work and AI Research mode.
//!
//! How it connects:
//! - In AI Research mode (`mode == "research"`), `session::runner::citations` tracks returned URLs in `session.sources`.

pub mod web_fetch;
pub mod web_search;
