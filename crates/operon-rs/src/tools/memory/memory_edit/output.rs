//! Raw-text output formatting for `memory_edit`.

use crate::tools::fs::edit_file::output::{FileEditReport, format_edit_reports};

/// Formats memory edit reports matching `docs/TOOLS-AND-RESEARCH.md` §3.4.5.
#[must_use]
pub fn format_memory_edit_reports(reports: &[FileEditReport]) -> String {
    let raw = format_edit_reports(reports);
    if let Some(rest) = raw.strip_prefix("=== Applied ") {
        let count = reports.len();
        if reports
            .iter()
            .all(|r| r.file_error.is_none() && r.failed_hunks == 0)
        {
            let mut lines = raw.lines().collect::<Vec<_>>();
            if !lines.is_empty() {
                let header = format!("=== Edited {count} memory file(s) ===");
                lines[0] = &header;
                return lines.join("\n");
            }
        }
        return format!("=== Applied {rest}");
    }
    raw
}
