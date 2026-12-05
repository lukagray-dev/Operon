//! Scheduled jobs and heartbeats (`config/cron.json`) for non-mobile hosts.
//!
//! How it connects:
//! - Runs `Work` sessions via `session::runner` and delivers outputs via `channels::router`.

pub mod delivery;
pub mod scheduler;
