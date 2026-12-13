//! Raw-text output formatting for `memory_write`.

/// Per-file memory write outcome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MemoryWriteStatus {
    /// Write succeeded (`[OK] <file> (...)`).
    Ok {
        /// Memory filename.
        file: String,
        /// Detail string.
        detail: String,
    },
    /// Write failed (`=== [FAILED] <file>: ... ===`).
    Failed {
        /// Memory filename.
        file: String,
        /// Error explanation.
        reason: String,
    },
}

/// Formats memory write results (`=== Wrote N memory file(s) ===`).
#[must_use]
pub fn format_memory_write_results(statuses: &[MemoryWriteStatus]) -> String {
    let ok_count = statuses
        .iter()
        .filter(|s| matches!(s, MemoryWriteStatus::Ok { .. }))
        .count();
    let total = statuses.len();
    let failed = total - ok_count;

    let mut lines = Vec::with_capacity(total + 1);
    if failed == 0 {
        lines.push(format!("=== Wrote {ok_count} memory file(s) ==="));
    } else if ok_count == 0 {
        lines.push(format!(
            "=== Failed all {total} memory write operation(s) ==="
        ));
    } else {
        lines.push(format!(
            "=== Partially wrote {ok_count} of {total} memory file(s); {failed} failed ==="
        ));
    }

    for status in statuses {
        match status {
            MemoryWriteStatus::Ok { file, detail } => {
                lines.push(format!("[OK] {file} ({detail})"));
            }
            MemoryWriteStatus::Failed { file, reason } => {
                lines.push(format!("=== [FAILED] {file}: {reason} ==="));
            }
        }
    }

    lines.join("\n")
}
