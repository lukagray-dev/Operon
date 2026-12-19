//! Format cron_list failures for the model's next tool turn.

use crate::error::OperonError;
use crate::tools::dispatcher::dispatch::format_tool_error;

pub(super) fn format(error: &OperonError) -> String {
    format_tool_error(
        "SCHEDULE",
        "cron_list",
        &error.to_string(),
        "Schedule on this device",
        "Check the job ID, recurrence, time zone, and workspace permissions.",
    )
}
