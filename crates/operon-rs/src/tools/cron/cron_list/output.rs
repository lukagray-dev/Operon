//! Serialize successful cron_list results as structured tool text.

use crate::cron::jobs::JobView;

pub(super) fn format(jobs: &[JobView]) -> String {
    serde_json::to_string(jobs).expect("Schedule output contains serializable fields")
}
