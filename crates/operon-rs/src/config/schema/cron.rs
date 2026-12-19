//! Schema for `~/.operon/config/cron.json` (scheduled jobs, heartbeats, `last_run_at`, `delivery`).
//!
//! How it connects:
//! - Read and updated (`last_run_at`, `last_status`) by `cron::scheduler`.
//! - Matches `CronConfig` in `apps/ui/src/ts/shared/types.ts` 1:1.

use serde::{Deserialize, Serialize};

use super::index::SessionMode;

/// Current schema version for `config/cron.json`.
pub const CRON_SCHEMA_VERSION: u32 = 1;

/// Delivery destination for scheduled job output via an MCP connector.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CronDeliveryConfig {
    /// Configured MCP connector ID (e.g. `"mcp_telegram"`).
    pub connector_id: String,
    /// Destination peer/channel ID inside the connector.
    pub target_id: String,
}

/// Explicit model for a task. Missing selections follow the Work defaults.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CronModelConfig {
    pub provider: String,
    pub model: String,
}

/// Single scheduled job entry inside `~/.operon/config/cron.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CronJobConfig {
    /// Unique job identifier (e.g., `"cron_morning_brief"`).
    pub id: String,
    /// Human-readable schedule label.
    pub name: String,
    /// Whether this scheduled job is active.
    pub enabled: bool,
    /// Standard 5-field cron expression.
    pub schedule: String,
    /// IANA timezone. Legacy jobs require a timezone before they can execute.
    #[serde(default)]
    pub timezone: Option<String>,
    /// Workspace on this device. An empty value uses Operon's default workspace.
    #[serde(default)]
    pub workspace_dir: Option<String>,
    #[serde(default)]
    pub model_selection: Option<CronModelConfig>,
    /// Most recent isolated session created for this job.
    #[serde(default)]
    pub last_session_id: Option<String>,
    /// Execution mode (`"work"` or `"research"`).
    pub mode: SessionMode,
    /// Prompt dispatched when the cron trigger fires.
    pub prompt: String,
    /// Optional MCP connector output target.
    pub delivery: Option<CronDeliveryConfig>,
    /// ISO-8601 UTC timestamp of the last execution (`null` if never run).
    pub last_run_at: Option<String>,
    /// Status string of the last execution (`"ok"` or error summary; `null` if never run).
    pub last_status: Option<String>,
}

/// Root `~/.operon/config/cron.json` schema.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CronConfig {
    /// Schema version (`1`).
    pub version: u32,
    /// Configured scheduled jobs.
    pub jobs: Vec<CronJobConfig>,
}

impl Default for CronConfig {
    fn default() -> Self {
        Self {
            version: CRON_SCHEMA_VERSION,
            jobs: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cron_config_roundtrips_jobs_cleanly() {
        let cfg = CronConfig {
            version: 1,
            jobs: vec![CronJobConfig {
                id: "cron_daily".into(),
                name: "Daily Summary".into(),
                enabled: true,
                schedule: "0 8 * * *".into(),
                timezone: Some("UTC".into()),
                workspace_dir: None,
                model_selection: None,
                last_session_id: None,
                mode: SessionMode::Work,
                prompt: "Summarize updates.".into(),
                delivery: Some(CronDeliveryConfig {
                    connector_id: "mcp_telegram".into(),
                    target_id: "123456".into(),
                }),
                last_run_at: None,
                last_status: None,
            }],
        };

        let json = serde_json::to_value(&cfg).expect("serialize cron");
        assert_eq!(json["jobs"][0]["mode"], "work");
        let back: CronConfig = serde_json::from_value(json).expect("deserialize cron");
        assert_eq!(back, cfg);
    }
}
