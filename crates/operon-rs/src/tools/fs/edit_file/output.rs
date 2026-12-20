//! Raw-text output formatting for `edit_file` and `memory_edit`.

use crate::tools::fs::shared::seek_sequence::HunkApplyResult;

/// Per-file edit result formatted into `[OK]` or `[FAILED]` blocks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEditReport {
    /// Display path of the target file.
    pub path: String,
    /// Total hunks requested for this file.
    pub total_hunks: usize,
    /// Number of hunks that applied.
    pub applied_hunks: usize,
    /// Number of hunks that failed.
    pub failed_hunks: usize,
    /// File-level failure message (e.g. missing file or unread in `ReadLedger`).
    pub file_error: Option<String>,
    /// Detailed per-hunk diagnostics.
    pub hunks: Vec<HunkApplyResult>,
}

/// Formats batch edit outcomes per `docs/TOOLS-AND-RESEARCH.md` §2.6.
#[must_use]
pub fn format_edit_reports(reports: &[FileEditReport]) -> String {
    let total_files = reports.len();
    let full_ok_files = reports
        .iter()
        .filter(|r| r.file_error.is_none() && r.failed_hunks == 0 && r.applied_hunks > 0)
        .count();
    let any_applied = reports.iter().any(|r| r.applied_hunks > 0);
    let failed_files = total_files - full_ok_files;

    let mut lines = Vec::new();
    if failed_files == 0 {
        lines.push(format!(
            "=== Applied {full_ok_files} of {total_files} edit operation(s) ==="
        ));
    } else if !any_applied {
        lines.push(format!(
            "=== Failed all {total_files} edit operation(s) (disk unmodified) ==="
        ));
    } else {
        lines.push(format!(
            "=== Partially applied {full_ok_files} of {total_files} edit operation(s); {failed_files} failed ==="
        ));
    }

    for report in reports {
        if let Some(err) = &report.file_error {
            lines.push(format!("[FAILED] {}: {err}", report.path));
            continue;
        }

        let hunk_word = if report.total_hunks == 1 {
            "hunk"
        } else {
            "hunks"
        };
        if report.failed_hunks == 0 {
            lines.push(format!(
                "[OK] {} (patched: {} of {} {} applied)",
                report.path, report.applied_hunks, report.total_hunks, hunk_word
            ));
        } else {
            lines.push(format!(
                "[FAILED] {} (patched: {} of {} {} applied; {} failed)",
                report.path,
                report.applied_hunks,
                report.total_hunks,
                hunk_word,
                report.failed_hunks
            ));
        }

        for hunk in &report.hunks {
            match hunk {
                HunkApplyResult::Applied {
                    hunk_index,
                    start_line,
                    end_line,
                    pass,
                } => {
                    if report.failed_hunks > 0 {
                        lines.push(format!(
                            "  - [ROLLED BACK] Hunk {hunk_index} (L{start_line}-L{end_line}): matched ({}); not written — disk unmodified",
                            pass.label()
                        ));
                    } else {
                        lines.push(format!(
                            "  - Hunk {hunk_index} (L{start_line}-L{end_line}): Applied ({})",
                            pass.label()
                        ));
                    }
                }
                HunkApplyResult::Failed {
                    hunk_index,
                    reason,
                    failed_old_string,
                } => {
                    lines.push(format!("  - [FAILED] Hunk {hunk_index}: {reason}"));
                    if let Some(snippet) = failed_old_string {
                        lines.push("  --- Failed old_string ---".to_string());
                        lines.push(format!("  {snippet}"));
                    }
                }
            }
        }
    }

    lines.join("\n")
}
