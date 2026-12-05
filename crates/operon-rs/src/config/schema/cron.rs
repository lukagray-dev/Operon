//! Schema for `~/.operon/config/cron.json` (scheduled jobs, heartbeats, `last_run_at`, `delivery`).
//!
//! How it connects:
//! - Read and updated (`last_run_at`, `last_status`) by `cron::scheduler`.
