//! Core agent runner and session bundle persistence across Work, Connector, and AI Research modes.
//!
//! How it connects:
//! - Ties together `config`, `providers`, `policy`, `context`, `tools`, `mcp`, and `events`.
//! - Driven by `operon-bridge` (for UI surfaces), `mcp::inbound` (external MCP connectors), and `cron::scheduler`.

pub mod lifecycle;
pub mod runner;
pub mod store;
