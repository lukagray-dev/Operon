//! Raw-text output formatting helpers for `manage_task`.

use crate::tools::shell::run_command::output::{cap_command_output, merge_streams};
use crate::tools::shell::tasks::{TaskSnapshot, TaskSummary};

/// Formats the list of tracked background tasks for the LLM.
#[must_use]
pub fn format_task_list(summaries: &[TaskSummary]) -> String {
    if summaries.is_empty() {
        return "No background tasks in this session.".to_string();
    }
    let mut lines = vec![format!("=== Background Tasks ({}) ===", summaries.len())];
    for t in summaries {
        let daemon_tag = if t.is_daemon { " [daemon]" } else { "" };
        lines.push(format!(
            "- {} | {}{} | {}ms | cmd='{}'",
            t.id,
            t.status.label(),
            daemon_tag,
            t.elapsed_ms,
            t.command
        ));
    }
    lines.join("\n")
}

/// Formats a point-in-time snapshot of a single background task.
#[must_use]
pub fn format_task_snapshot(heading: &str, snap: &TaskSnapshot) -> String {
    let merged = merge_streams(&snap.stdout, &snap.stderr);
    let output = if merged.trim().is_empty() {
        "(no output captured)".to_string()
    } else {
        cap_command_output(merged.trim())
    };
    format!(
        "=== {heading} (task_id: {}) ===\nStatus: {} | daemon={} | elapsed={}ms | cwd='{}'\nCommand: {}\nOutput:\n{}",
        snap.summary.id,
        snap.summary.status.label(),
        snap.summary.is_daemon,
        snap.summary.elapsed_ms,
        snap.summary.cwd.display(),
        snap.summary.command,
        output
    )
}
