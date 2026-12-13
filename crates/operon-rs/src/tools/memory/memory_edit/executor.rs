//! Executor for `memory_edit` scoped to `~/.operon/memory/` reusing `apply_sequential_edits`.

use std::sync::Arc;

use crate::config::atomic::PathLockRegistry;
use crate::config::paths::OperonPaths;
use crate::tools::fs::edit_file::output::FileEditReport;
use crate::tools::fs::shared::seek_sequence::apply_sequential_edits;
use crate::tools::memory::{read_memory_file, validate_memory_filename, write_memory_file};

use super::args::MemoryEditArgs;
use super::output::format_memory_edit_reports;

/// Outcome of executing `memory_edit`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryEditExecution {
    /// Formatted raw-text summary.
    pub content: String,
    /// `true` if any file or hunk failed.
    pub is_error: bool,
}

/// Applies sequential surgical edits to existing Markdown memory files atomically.
pub async fn execute(
    paths: &OperonPaths,
    locks: &Arc<PathLockRegistry>,
    args: &MemoryEditArgs,
) -> MemoryEditExecution {
    let mut reports = Vec::with_capacity(args.operations.len());
    let mut any_failed = false;

    for op in &args.operations {
        let valid_name = match validate_memory_filename(&op.file) {
            Ok(name) => name,
            Err(err) => {
                any_failed = true;
                reports.push(FileEditReport {
                    path: op.file.clone(),
                    total_hunks: op.edits.len(),
                    applied_hunks: 0,
                    failed_hunks: op.edits.len(),
                    file_error: Some(err.to_string()),
                    hunks: Vec::new(),
                });
                continue;
            }
        };

        let existing = match read_memory_file(paths, locks, &valid_name).await {
            Ok(f) => f,
            Err(err) => {
                any_failed = true;
                reports.push(FileEditReport {
                    path: valid_name,
                    total_hunks: op.edits.len(),
                    applied_hunks: 0,
                    failed_hunks: op.edits.len(),
                    file_error: Some(err.to_string()),
                    hunks: Vec::new(),
                });
                continue;
            }
        };

        let outcome = apply_sequential_edits(&valid_name, &existing.content, &op.edits);
        if outcome.failed_count > 0 {
            any_failed = true;
        }

        if outcome.applied_count > 0
            && let Err(err) =
                write_memory_file(paths, locks, &valid_name, outcome.updated_text).await
        {
            any_failed = true;
            reports.push(FileEditReport {
                path: valid_name,
                total_hunks: op.edits.len(),
                applied_hunks: 0,
                failed_hunks: op.edits.len(),
                file_error: Some(format!("Atomic memory write failed: {err}")),
                hunks: outcome.hunk_results,
            });
            continue;
        }

        reports.push(FileEditReport {
            path: valid_name,
            total_hunks: op.edits.len(),
            applied_hunks: outcome.applied_count,
            failed_hunks: outcome.failed_count,
            file_error: None,
            hunks: outcome.hunk_results,
        });
    }

    MemoryEditExecution {
        content: format_memory_edit_reports(&reports),
        is_error: any_failed,
    }
}
