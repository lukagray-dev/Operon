//! Atomic single-file executor for `edit_file` enforcing `ReadLedger` + 4-pass fuzzy
//! matching (no case-insensitive fallback) + all-or-nothing hunk commits.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use crate::config::atomic::{PathLockRegistry, write_bytes_under_guard};
use crate::config::paths::OperonPaths;
use crate::policy::path_guard::resolve_fs_target_path;
use crate::session::store::activity::FileOutcome;
use crate::tools::dispatcher::ReadLedger;
use crate::tools::fs::shared::binary::is_binary_file_bytes;
use crate::tools::fs::shared::seek_sequence::apply_sequential_edits_with_options;
use crate::tools::fs::shared::similarity::suggest_similar_files;

use super::args::EditFileArgs;
use super::output::{FileEditReport, format_edit_reports};

/// Outcome of executing `edit_file`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditFileExecution {
    /// Raw-text report matching `docs/TOOLS-AND-RESEARCH.md` §2.6.
    pub content: String,
    /// `true` if any hunk or pre-check failed (`disk unmodified`).
    pub is_error: bool,
    /// Single descriptor for the target file.
    pub file_outcomes: Vec<FileOutcome>,
}

/// Applies `args.edits` atomically to `args.path` after checking `ledger`.
pub async fn execute(
    paths: &OperonPaths,
    locks: &Arc<PathLockRegistry>,
    session_dir: &std::path::Path,
    workspace_dir: Option<&str>,
    args: &EditFileArgs,
    ledger: &ReadLedger,
) -> EditFileExecution {
    let mut file = FileOutcome::new(&args.path, "edit");
    let total_hunks = args.edits.len();

    let search_root: Option<PathBuf> = workspace_dir
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|ws| paths.expand_tilde(ws).ok());

    let fail_report = |mut file: FileOutcome, file_error: String| {
        let report = FileEditReport {
            path: args.path.clone(),
            total_hunks,
            applied_hunks: 0,
            failed_hunks: total_hunks,
            file_error: Some(file_error),
            hunks: Vec::new(),
        };
        let content = format_edit_reports(std::slice::from_ref(&report));
        file.diagnostic = Some(content.clone());
        EditFileExecution {
            file_outcomes: vec![file],
            content,
            is_error: true,
        }
    };

    let resolved = match resolve_fs_target_path(paths, workspace_dir, &args.path) {
        Ok(p) => p,
        Err(err) => return fail_report(file, err.to_string()),
    };

    // Lock before reading the baseline so a concurrent Operon edit cannot
    // invalidate either the recorded diff or this operation's input.
    let lock = locks.lock_for(&resolved);
    let _guard = lock.lock().await;
    file.resolved_path = Some(resolved.to_string_lossy().into_owned());

    if !resolved.exists() {
        let root_for_hints = search_root
            .as_deref()
            .or_else(|| resolved.parent())
            .unwrap_or(&resolved);
        let suggestions = suggest_similar_files(root_for_hints, &args.path, 5);
        let hint = if suggestions.is_empty() {
            "File does not exist. Use `write_file` to create new files.".to_string()
        } else {
            format!(
                "File does not exist at '{}'. Did you mean: {}?",
                resolved.display(),
                suggestions.join(", ")
            )
        };
        return fail_report(file, hint);
    }

    if resolved.is_dir() {
        return fail_report(file, "Target path is a directory, not a file.".to_string());
    }

    // Enforce active-window ReadLedger check before modifying existing files.
    if !ledger.has_read(&resolved) {
        return fail_report(
            file,
            format!(
                "File '{}' has not been read in the active context window. Call `read_file` on '{}' first before editing.",
                args.path, args.path
            ),
        );
    }

    let bytes = match fs::read(&resolved) {
        Ok(b) => b,
        Err(err) => return fail_report(file, format!("Failed to read file: {err}")),
    };

    if is_binary_file_bytes(&resolved, &bytes) {
        return fail_report(file, "Cannot edit a binary file.".to_string());
    }

    let Ok(original_text) = String::from_utf8(bytes) else {
        return fail_report(file, "File is not valid UTF-8 text.".to_string());
    };

    // Disable case-insensitive fuzzy passes (5 & 6) for code edits so identifier casing
    // mismatches fail loudly instead of silently modifying the wrong symbol.
    let outcome =
        apply_sequential_edits_with_options(&args.path, &original_text, &args.edits, false);

    // Strictly atomic per file: write to disk ONLY when every hunk succeeded.
    if outcome.failed_count > 0 {
        let report = FileEditReport {
            path: args.path.clone(),
            total_hunks,
            applied_hunks: 0,
            failed_hunks: outcome.failed_count,
            file_error: None,
            hunks: outcome.hunk_results,
        };
        let content = format_edit_reports(std::slice::from_ref(&report));
        file.diagnostic = Some(content.clone());
        return EditFileExecution {
            file_outcomes: vec![file],
            content,
            is_error: true,
        };
    }

    if outcome.applied_count > 0
        && let Err(err) =
            write_bytes_under_guard(&resolved, outcome.updated_text.as_bytes().to_vec()).await
    {
        let report = FileEditReport {
            path: args.path.clone(),
            total_hunks,
            applied_hunks: 0,
            failed_hunks: total_hunks,
            file_error: Some(format!("Atomic write failed: {err}")),
            hunks: outcome.hunk_results,
        };
        let content = format_edit_reports(std::slice::from_ref(&report));
        file.diagnostic = Some(content.clone());
        return EditFileExecution {
            file_outcomes: vec![file],
            content,
            is_error: true,
        };
    }

    file.capture(session_dir, Some(&original_text), &outcome.updated_text);
    let report = FileEditReport {
        path: args.path.clone(),
        total_hunks,
        applied_hunks: outcome.applied_count,
        failed_hunks: 0,
        file_error: None,
        hunks: outcome.hunk_results,
    };

    EditFileExecution {
        file_outcomes: vec![file],
        content: format_edit_reports(&[report]),
        is_error: false,
    }
}
