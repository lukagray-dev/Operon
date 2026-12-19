//! Serialize successful cron_edit results as structured tool text.

use crate::cron::jobs::JobView;

pub(super) fn format(job: &JobView) -> String {
    serde_json::to_string(job).expect("Schedule output contains serializable fields")
}
