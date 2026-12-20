//! Atomic executor for `write_file` (create by default, `overwrite: true`, `append: true`).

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
    /// `true` if the write failed.
    pub is_error: bool,
    /// Single descriptor for the target file.
    pub file_outcomes: Vec<FileOutcome>,
}

/// Executes a single write operation atomically using `PathLockRegistry` + `write_bytes_under_guard`.
pub async fn execute(
    paths: &OperonPaths,
    locks: &Arc<PathLockRegistry>,
    session_dir: &std::path::Path,
    workspace_dir: Option<&str>,
    args: &WriteFileArgs,
) -> WriteFileExecution {
    let mut file = FileOutcome::new(
        &args.path,
        match args.mode {
            WriteFileMode::Create => "create",
            WriteFileMode::Overwrite => "overwrite",
            WriteFileMode::Append => "append",
        },
    );

    let finish_err = |mut file: FileOutcome, reason: String| {
        file.diagnostic = Some(reason.clone());
        let status = WriteOpStatus::Failed {
            path: args.path.clone(),
            reason,
        };
        WriteFileExecution {
            content: format_write_results(&[status]),
            is_error: true,
            file_outcomes: vec![file],
        }
    };

    let resolved = match resolve_fs_target_path(paths, workspace_dir, &args.path) {
        Ok(p) => p,
        Err(err) => return finish_err(file, err.to_string()),
    };

    // Lock before reading the baseline so a concurrent Operon edit cannot
    // invalidate either the recorded diff or this operation's input.
    let lock = locks.lock_for(&resolved);
    let _guard = lock.lock().await;
    file.resolved_path = Some(resolved.to_string_lossy().into_owned());
    if resolved.is_dir() {
        return finish_err(
            file,
            "Target path is an existing directory, not a file.".to_string(),
        );
    }

    let status = match args.mode {
        WriteFileMode::Create => {
            if resolved.exists() {
                let existing_lines = fs::read_to_string(&resolved)
                    .map(|s| s.lines().count())
                    .unwrap_or(0);
                return finish_err(
                    file,
                    format!(
                        "File already exists ({existing_lines} lines). Set overwrite=true to replace it, append=true to append, or use `edit_file` to patch specific lines."
                    ),
                );
            }

            let bytes = args.content.as_bytes().to_vec();
            let line_count = args.content.lines().count();
            let size_str = format_human_size(bytes.len() as u64);

            if let Err(err) = write_bytes_under_guard(&resolved, bytes).await {
                return finish_err(file, err.to_string());
            }
            file.capture(session_dir, Some(""), &args.content);
            WriteOpStatus::Ok {
                path: args.path.clone(),
                detail: format!("created: {line_count} lines, {size_str}"),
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
            let bytes = args.content.as_bytes().to_vec();
            let line_count = args.content.lines().count();
            let size_str = format_human_size(bytes.len() as u64);

            if let Err(err) = write_bytes_under_guard(&resolved, bytes).await {
                return finish_err(file, err.to_string());
            }
            file.capture(session_dir, previous.as_deref(), &args.content);
            let verb = if existed { "overwritten" } else { "created" };
            WriteOpStatus::Ok {
                path: args.path.clone(),
                detail: format!("{verb}: {line_count} lines, {size_str}"),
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
                            && !args.content.is_empty()
                            && !args.content.starts_with('\n')
                        {
                            existing.push('\n');
                        }
                        existing.push_str(&args.content);
                        existing
                    }
                    Err(err) => {
                        return finish_err(
                            file,
                            format!("Cannot append to non-UTF8 or unreadable file: {err}"),
                        );
                    }
                }
            } else {
                args.content.clone()
            };

            let added_lines = args.content.lines().count();
            let total_lines = next_content.lines().count();
            let bytes = next_content.as_bytes().to_vec();

            if let Err(err) = write_bytes_under_guard(&resolved, bytes).await {
                return finish_err(file, err.to_string());
            }
            file.capture(
                session_dir,
                Some(&next_content[..previous_len]),
                &next_content,
            );
            WriteOpStatus::Ok {
                path: args.path.clone(),
                detail: format!("appended: +{added_lines} lines, total {total_lines} lines"),
            }
        }
    };

    WriteFileExecution {
        file_outcomes: vec![file],
        content: format_write_results(&[status]),
        is_error: false,
    }
}
