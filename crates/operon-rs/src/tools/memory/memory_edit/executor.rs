//! Executor for `memory_edit` scoped to `~/.operon/memory/` reusing `apply_sequential_edits`
//! (6-pass fuzzy matching including case-insensitive prose fallback) with strict per-file atomicity.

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
    /// `true` if any hunk or pre-check failed (`disk unmodified`).
    pub is_error: bool,
}

/// Applies sequential surgical edits to a single existing Markdown memory file atomically.
pub async fn execute(
    paths: &OperonPaths,
    locks: &Arc<PathLockRegistry>,
    args: &MemoryEditArgs,
) -> MemoryEditExecution {
    let total_hunks = args.edits.len();
    let fail = |path: String, file_error: String| {
        let report = FileEditReport {
            path,
            total_hunks,
            applied_hunks: 0,
            failed_hunks: total_hunks,
            file_error: Some(file_error),
            hunks: Vec::new(),
        };
        MemoryEditExecution {
            content: format_memory_edit_reports(&[report]),
            is_error: true,
        }
    };

    let valid_name = match validate_memory_filename(&args.file) {
        Ok(name) => name,
        Err(err) => return fail(args.file.clone(), err.to_string()),
    };

    let existing = match read_memory_file(paths, locks, &valid_name).await {
        Ok(f) => f,
        Err(err) => return fail(valid_name, err.to_string()),
    };

    // Keep all 6 fuzzy passes (including case-insensitive) for natural-language Markdown notes.
    let outcome = apply_sequential_edits(&valid_name, &existing.content, &args.edits);

    // Strictly atomic per file: write to disk ONLY when every hunk succeeded.
    if outcome.failed_count > 0 {
        let report = FileEditReport {
            path: valid_name,
            total_hunks,
            applied_hunks: 0,
            failed_hunks: outcome.failed_count,
            file_error: None,
            hunks: outcome.hunk_results,
        };
        return MemoryEditExecution {
            content: format_memory_edit_reports(&[report]),
            is_error: true,
        };
    }

    if outcome.applied_count > 0
        && let Err(err) = write_memory_file(paths, locks, &valid_name, outcome.updated_text).await
    {
        return fail(valid_name, format!("Atomic memory write failed: {err}"));
    }

    let report = FileEditReport {
        path: valid_name,
        total_hunks,
        applied_hunks: outcome.applied_count,
        failed_hunks: 0,
        file_error: None,
        hunks: outcome.hunk_results,
    };
    MemoryEditExecution {
        content: format_memory_edit_reports(&[report]),
        is_error: false,
    }
}
