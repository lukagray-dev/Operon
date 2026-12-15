//! Atomic executor for `edit_file` enforcing `ReadLedger` + 6-pass fuzzy matching.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use crate::config::atomic::{PathLockRegistry, write_bytes_under_guard};
use crate::config::paths::OperonPaths;
use crate::policy::path_guard::resolve_fs_target_path;
use crate::session::store::activity::FileOutcome;
use crate::tools::dispatcher::ReadLedger;
use crate::tools::fs::shared::binary::is_binary_file_bytes;
use crate::tools::fs::shared::seek_sequence::apply_sequential_edits;
use crate::tools::fs::shared::similarity::suggest_similar_files;

use super::args::EditFileArgs;
use super::output::{FileEditReport, format_edit_reports};

/// Outcome of executing `edit_file`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditFileExecution {
    /// Raw-text report matching `docs/TOOLS-AND-RESEARCH.md` §2.6.
    pub content: String,
    /// `true` if any operation or hunk failed (`is_error` matrix).
    pub is_error: bool,
    /// One descriptor per input, including repeated entries and failures.
    pub file_outcomes: Vec<FileOutcome>,
}

/// Applies `args.operations` after checking `ledger` and using atomic writes per file.
pub async fn execute(
    paths: &OperonPaths,
    locks: &Arc<PathLockRegistry>,
    session_dir: &std::path::Path,
    workspace_dir: Option<&str>,
    args: &EditFileArgs,
    ledger: &ReadLedger,
) -> EditFileExecution {
    let mut reports = Vec::with_capacity(args.operations.len());
    let mut any_failed = false;

    let search_root: Option<PathBuf> = workspace_dir
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|ws| paths.expand_tilde(ws).ok());

    let mut file_outcomes = Vec::with_capacity(args.operations.len());
    for op in &args.operations {
        file_outcomes.push(FileOutcome::new(&op.path, "edit"));
        let file = file_outcomes.last_mut().expect("just inserted");
        let resolved = match resolve_fs_target_path(paths, workspace_dir, &op.path) {
            Ok(p) => p,
            Err(err) => {
                any_failed = true;
                reports.push(FileEditReport {
                    path: op.path.clone(),
                    total_hunks: op.edits.len(),
                    applied_hunks: 0,
                    failed_hunks: op.edits.len(),
                    file_error: Some(err.to_string()),
                    hunks: Vec::new(),
                });
                continue;
            }
        };

        // Lock before reading the baseline so a concurrent Operon edit cannot
        // invalidate either the recorded diff or this operation's input.
        let lock = locks.lock_for(&resolved);
        let _guard = lock.lock().await;
        file.resolved_path = Some(resolved.to_string_lossy().into_owned());
        if !resolved.exists() {
            any_failed = true;
            let root_for_hints = search_root
                .as_deref()
                .or_else(|| resolved.parent())
                .unwrap_or(&resolved);
            let suggestions = suggest_similar_files(root_for_hints, &op.path, 5);
            let hint = if suggestions.is_empty() {
                "File does not exist. Use `write_file` with mode=\"create\" for new files."
                    .to_string()
            } else {
                format!(
                    "File does not exist at '{}'. Did you mean: {}?",
                    resolved.display(),
                    suggestions.join(", ")
                )
            };
            reports.push(FileEditReport {
                path: op.path.clone(),
                total_hunks: op.edits.len(),
                applied_hunks: 0,
                failed_hunks: op.edits.len(),
                file_error: Some(hint),
                hunks: Vec::new(),
            });
            continue;
        }

        if resolved.is_dir() {
            any_failed = true;
            reports.push(FileEditReport {
                path: op.path.clone(),
                total_hunks: op.edits.len(),
                applied_hunks: 0,
                failed_hunks: op.edits.len(),
                file_error: Some("Target path is a directory, not a file.".to_string()),
                hunks: Vec::new(),
            });
            continue;
        }

        // Enforce active-window ReadLedger check before modifying existing files.
        if !ledger.has_read(&resolved) {
            any_failed = true;
            reports.push(FileEditReport {
                path: op.path.clone(),
                total_hunks: op.edits.len(),
                applied_hunks: 0,
                failed_hunks: op.edits.len(),
                file_error: Some(format!(
                    "File '{}' has not been read in the active context window. Call `read_files` on '{}' first before editing.",
                    op.path, op.path
                )),
                hunks: Vec::new(),
            });
            continue;
        }

        let bytes = match fs::read(&resolved) {
            Ok(b) => b,
            Err(err) => {
                any_failed = true;
                reports.push(FileEditReport {
                    path: op.path.clone(),
                    total_hunks: op.edits.len(),
                    applied_hunks: 0,
                    failed_hunks: op.edits.len(),
                    file_error: Some(format!("Failed to read file: {err}")),
                    hunks: Vec::new(),
                });
                continue;
            }
        };

        if is_binary_file_bytes(&resolved, &bytes) {
            any_failed = true;
            reports.push(FileEditReport {
                path: op.path.clone(),
                total_hunks: op.edits.len(),
                applied_hunks: 0,
                failed_hunks: op.edits.len(),
                file_error: Some("Cannot edit a binary file.".to_string()),
                hunks: Vec::new(),
            });
            continue;
        }

        let Ok(original_text) = String::from_utf8(bytes) else {
            any_failed = true;
            reports.push(FileEditReport {
                path: op.path.clone(),
                total_hunks: op.edits.len(),
                applied_hunks: 0,
                failed_hunks: op.edits.len(),
                file_error: Some("File is not valid UTF-8 text.".to_string()),
                hunks: Vec::new(),
            });
            continue;
        };

        let outcome = apply_sequential_edits(&op.path, &original_text, &op.edits);
        if outcome.failed_count > 0 {
            any_failed = true;
        }

        // Only write to disk if at least 1 hunk succeeded (`0` applied leaves disk untouched).
        if outcome.applied_count > 0
            && let Err(err) =
                write_bytes_under_guard(&resolved, outcome.updated_text.as_bytes().to_vec()).await
        {
            any_failed = true;
            reports.push(FileEditReport {
                path: op.path.clone(),
                total_hunks: op.edits.len(),
                applied_hunks: 0,
                failed_hunks: op.edits.len(),
                file_error: Some(format!("Atomic write failed: {err}")),
                hunks: outcome.hunk_results,
            });
            continue;
        }

        if outcome.applied_count > 0 {
            file.capture(session_dir, Some(&original_text), &outcome.updated_text);
            if outcome.failed_count > 0 {
                file.status = "partial".into();
            }
        }
        reports.push(FileEditReport {
            path: op.path.clone(),
            total_hunks: op.edits.len(),
            applied_hunks: outcome.applied_count,
            failed_hunks: outcome.failed_count,
            file_error: None,
            hunks: outcome.hunk_results,
        });
    }

    for (file, report) in file_outcomes.iter_mut().zip(&reports) {
        if file.status != "ok" {
            file.diagnostic = Some(format_edit_reports(std::slice::from_ref(report)));
        }
    }
    EditFileExecution {
        file_outcomes,
        content: format_edit_reports(&reports),
        is_error: any_failed,
    }
}
