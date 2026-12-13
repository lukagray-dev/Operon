//! Atomic executor for `write_file` (`create` / `overwrite` / `append`).

use std::fs;
use std::sync::Arc;

use crate::config::atomic::{PathLockRegistry, write_bytes_locked};
use crate::config::paths::OperonPaths;
use crate::policy::path_guard::resolve_fs_target_path;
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
}

/// Executes all write operations atomically using `PathLockRegistry` + `write_bytes_locked`.
pub async fn execute(
    paths: &OperonPaths,
    locks: &Arc<PathLockRegistry>,
    workspace_dir: Option<&str>,
    args: &WriteFileArgs,
) -> WriteFileExecution {
    let mut statuses = Vec::with_capacity(args.operations.len());
    let mut any_failed = false;

    for op in &args.operations {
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

                if let Err(err) = write_bytes_locked(locks, &resolved, bytes).await {
                    any_failed = true;
                    statuses.push(WriteOpStatus::Failed {
                        path: op.path.clone(),
                        reason: err.to_string(),
                    });
                } else {
                    statuses.push(WriteOpStatus::Ok {
                        path: op.path.clone(),
                        detail: format!("created: {line_count} lines, {size_str}"),
                    });
                }
            }

            WriteFileMode::Overwrite => {
                let existed = resolved.exists();
                let bytes = op.content.as_bytes().to_vec();
                let line_count = op.content.lines().count();
                let size_str = format_human_size(bytes.len() as u64);

                if let Err(err) = write_bytes_locked(locks, &resolved, bytes).await {
                    any_failed = true;
                    statuses.push(WriteOpStatus::Failed {
                        path: op.path.clone(),
                        reason: err.to_string(),
                    });
                } else {
                    let verb = if existed { "overwritten" } else { "created" };
                    statuses.push(WriteOpStatus::Ok {
                        path: op.path.clone(),
                        detail: format!("{verb}: {line_count} lines, {size_str}"),
                    });
                }
            }

            WriteFileMode::Append => {
                let next_content = if resolved.exists() {
                    match fs::read_to_string(&resolved) {
                        Ok(mut existing) => {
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
                                reason: format!("Cannot append to non-UTF8 or unreadable file: {err}"),
                            });
                            continue;
                        }
                    }
                } else {
                    op.content.clone()
                };

                let added_lines = op.content.lines().count();
                let total_lines = next_content.lines().count();
                let bytes = next_content.into_bytes();

                if let Err(err) = write_bytes_locked(locks, &resolved, bytes).await {
                    any_failed = true;
                    statuses.push(WriteOpStatus::Failed {
                        path: op.path.clone(),
                        reason: err.to_string(),
                    });
                } else {
                    statuses.push(WriteOpStatus::Ok {
                        path: op.path.clone(),
                        detail: format!("appended: +{added_lines} lines, total {total_lines} lines"),
                    });
                }
            }
        }
    }

    WriteFileExecution {
        content: format_write_results(&statuses),
        is_error: any_failed,
    }
}
