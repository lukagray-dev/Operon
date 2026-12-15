//! Raw-text output formatting for `write_file`.

/// Per-operation write summary status line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteOpStatus {
    /// Operation succeeded (`[OK] <path> (...)`).
    Ok {
        /// Display path.
        path: String,
        /// Detail summary (`created: N lines, XKB`, `overwritten: ...`, `appended: +N lines, total M lines`).
        detail: String,
    },
    /// Operation failed (`=== [FAILED] <path>: ... ===`).
    Failed {
        /// Display path.
        path: String,
        /// Actionable diagnostic message.
        reason: String,
    },
}

/// Formats batch `write_file` results into canonical raw text (`docs/TOOLS-AND-RESEARCH.md` §2.5).
#[must_use]
pub fn format_write_results(statuses: &[WriteOpStatus]) -> String {
    let ok_count = statuses
        .iter()
        .filter(|s| matches!(s, WriteOpStatus::Ok { .. }))
        .count();
    let total = statuses.len();
    let failed_count = total - ok_count;

    let mut lines = Vec::with_capacity(total + 1);
    if failed_count == 0 {
        lines.push(format!(
            "=== Applied {ok_count} of {total} write operation(s) ==="
        ));
    } else if ok_count == 0 {
        lines.push(format!(
            "=== Failed all {total} write operation(s) (disk unmodified) ==="
        ));
    } else {
        lines.push(format!(
            "=== Partially applied {ok_count} of {total} write operation(s); {failed_count} failed ==="
        ));
    }

    for status in statuses {
        match status {
            WriteOpStatus::Ok { path, detail } => {
                lines.push(format!("[OK] {path} ({detail})"));
            }
            WriteOpStatus::Failed { path, reason } => {
                lines.push(format!("=== [FAILED] {path}: {reason} ==="));
            }
        }
    }

    lines.join("\n")
}
