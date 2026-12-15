//! Atomic executor for `write_file` (`create` / `overwrite` / `append`).

use std::fs;
use std::sync::Arc;

use crate::config::atomic::{PathLockRegistry, write_bytes_under_guard};
use crate::config::paths::OperonPaths;
use crate::policy::path_guard::resolve_fs_target_path;
use crate::session::store::activity::FileOutcome;
use crate::tools::fs::shared::binary::format_human_size;

use super::args::{WriteFileArgs, WriteFileMode};
use super::output::{WriteOpStatus, format_write_results};

/// Outcome of executing `write_file`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteFileExecution {
    /// Formatted raw-text summary.
    pub content: String,
    /// `true` if any operation in the batch failed.
    pub is_error: bool,
    /// One descriptor per input, including repeated entries and failures.
    pub file_outcomes: Vec<FileOutcome>,
}

/// Executes all write operations atomically using `PathLockRegistry` + `write_bytes_under_guard`.
pub async fn execute(
    paths: &OperonPaths,
    locks: &Arc<PathLockRegistry>,
    session_dir: &std::path::Path,
    workspace_dir: Option<&str>,
    args: &WriteFileArgs,
) -> WriteFileExecution {
    let mut statuses = Vec::with_capacity(args.operations.len());
    let mut any_failed = false;

    let mut file_outcomes = Vec::with_capacity(args.operations.len());
    for op in &args.operations {
        file_outcomes.push(FileOutcome::new(
            &op.path,
            match op.mode {
                WriteFileMode::Create => "create",
                WriteFileMode::Overwrite => "overwrite",
                WriteFileMode::Append => "append",
            },
        ));
        let file = file_outcomes.last_mut().expect("just inserted");
        let resolved = match resolve_fs_target_path(paths, workspace_dir, &op.path) {
            Ok(p) => p,
            Err(err) => {
                any_failed = true;
                statuses.push(WriteOpStatus::Failed {
                    path: op.path.clone(),
                    reason: err.to_string(),
                });
                continue;
            }
        };

        // Lock before reading the baseline so a concurrent Operon edit cannot
        // invalidate either the recorded diff or this operation's input.
        let lock = locks.lock_for(&resolved);
        let _guard = lock.lock().await;
        file.resolved_path = Some(resolved.to_string_lossy().into_owned());
        if resolved.is_dir() {
            any_failed = true;
            statuses.push(WriteOpStatus::Failed {
                path: op.path.clone(),
                reason: "Target path is an existing directory, not a file.".to_string(),
            });
            continue;
        }

        match op.mode {
            WriteFileMode::Create => {
                if resolved.exists() {
                    any_failed = true;
                    let existing_lines = fs::read_to_string(&resolved)
                        .map(|s| s.lines().count())
                        .unwrap_or(0);
                    statuses.push(WriteOpStatus::Failed {
                        path: op.path.clone(),
                        reason: format!(
                            "File already exists ({existing_lines} lines). Use edit_file to patch specific lines or write_file with mode=\"overwrite\" to replace it."
                        ),
                    });
                    continue;
                }

                let bytes = op.content.as_bytes().to_vec();
                let line_count = op.content.lines().count();
                let size_str = format_human_size(bytes.len() as u64);

                if let Err(err) = write_bytes_under_guard(&resolved, bytes).await {
                    any_failed = true;
                    statuses.push(WriteOpStatus::Failed {
                        path: op.path.clone(),
                        reason: err.to_string(),
                    });
                } else {
                    file.capture(session_dir, Some(""), &op.content);
                    statuses.push(WriteOpStatus::Ok {
                        path: op.path.clone(),
                        detail: format!("created: {line_count} lines, {size_str}"),
                    });
                }
            }

            WriteFileMode::Overwrite => {
                let existed = resolved.exists();
                let previous = if !existed {
                    Some(String::new())
                } else if resolved.metadata().is_ok_and(|meta| {
                    meta.is_file()
                        && meta.len() <= crate::session::store::activity::MAX_SNAPSHOT_BYTES as u64
                }) {
                    fs::read_to_string(&resolved).ok()
                } else {
                    None
                };
                let bytes = op.content.as_bytes().to_vec();
                let line_count = op.content.lines().count();
                let size_str = format_human_size(bytes.len() as u64);

                if let Err(err) = write_bytes_under_guard(&resolved, bytes).await {
                    any_failed = true;
                    statuses.push(WriteOpStatus::Failed {
                        path: op.path.clone(),
                        reason: err.to_string(),
                    });
                } else {
                    file.capture(session_dir, previous.as_deref(), &op.content);
                    let verb = if existed { "overwritten" } else { "created" };
                    statuses.push(WriteOpStatus::Ok {
                        path: op.path.clone(),
                        detail: format!("{verb}: {line_count} lines, {size_str}"),
                    });
                }
            }

            WriteFileMode::Append => {
                let mut previous_len = 0;
                let next_content = if resolved.exists() {
                    match fs::read_to_string(&resolved) {
                        Ok(mut existing) => {
                            previous_len = existing.len();
                            if !existing.is_empty()
                                && !existing.ends_with('\n')
                                && !op.content.is_empty()
                                && !op.content.starts_with('\n')
                            {
                                existing.push('\n');
                            }
                            existing.push_str(&op.content);
                            existing
                        }
                        Err(err) => {
                            any_failed = true;
                            statuses.push(WriteOpStatus::Failed {
                                path: op.path.clone(),
                                reason: format!(
                                    "Cannot append to non-UTF8 or unreadable file: {err}"
                                ),
                            });
                            continue;
                        }
                    }
                } else {
                    op.content.clone()
                };

                let added_lines = op.content.lines().count();
                let total_lines = next_content.lines().count();
                let bytes = next_content.as_bytes().to_vec();

                if let Err(err) = write_bytes_under_guard(&resolved, bytes).await {
                    any_failed = true;
                    statuses.push(WriteOpStatus::Failed {
                        path: op.path.clone(),
                        reason: err.to_string(),
                    });
                } else {
                    file.capture(
                        session_dir,
                        Some(&next_content[..previous_len]),
                        &next_content,
                    );
                    statuses.push(WriteOpStatus::Ok {
                        path: op.path.clone(),
                        detail: format!(
                            "appended: +{added_lines} lines, total {total_lines} lines"
                        ),
                    });
                }
            }
        }
    }

    for (file, status) in file_outcomes.iter_mut().zip(&statuses) {
        if let WriteOpStatus::Failed { reason, .. } = status {
            file.diagnostic = Some(reason.clone());
        }
    }
    WriteFileExecution {
        file_outcomes,
        content: format_write_results(&statuses),
        is_error: any_failed,
    }
}
