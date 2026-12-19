//! Scheduled jobs and heartbeats (`config/cron.json`) for non-mobile hosts.
//!
//! How it connects:
//! - Runs `Work` sessions via `session::runner` and delivers outputs via configured MCP connector tools (`mcp::client`).

pub mod delivery;
pub mod jobs;
pub mod scheduler;
