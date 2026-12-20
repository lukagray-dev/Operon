//! Executor for `memory_write` scoped strictly to `~/.operon/memory/` via `guard`.

use std::fs;
use std::sync::Arc;

use crate::config::atomic::PathLockRegistry;
use crate::config::paths::OperonPaths;
use crate::tools::fs::shared::binary::format_human_size;
use crate::tools::memory::{
    append_memory_file, resolve_memory_path, validate_memory_filename, write_memory_file,
};

use super::args::{MemoryWriteArgs, MemoryWriteMode};
use super::output::{MemoryWriteStatus, format_memory_write_results};

/// Outcome of executing `memory_write`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryWriteExecution {
    /// Formatted raw-text summary.
    pub content: String,
    /// `true` if the write failed.
    pub is_error: bool,
}

/// Executes a single memory write operation atomically.
pub async fn execute(
    paths: &OperonPaths,
    locks: &Arc<PathLockRegistry>,
    args: &MemoryWriteArgs,
) -> MemoryWriteExecution {
    let fail = |file: String, reason: String| MemoryWriteExecution {
        content: format_memory_write_results(&[MemoryWriteStatus::Failed { file, reason }]),
        is_error: true,
    };

    let valid_name = match validate_memory_filename(&args.file) {
        Ok(name) => name,
        Err(err) => return fail(args.file.clone(), err.to_string()),
    };

    let target = match resolve_memory_path(paths, &valid_name) {
        Ok(p) => p,
        Err(err) => return fail(valid_name, err.to_string()),
    };

    let status = match args.mode {
        MemoryWriteMode::Create => {
            if target.exists() {
                let existing_lines = fs::read_to_string(&target)
                    .map(|s| s.lines().count())
                    .unwrap_or(0);
                return fail(
                    valid_name,
                    format!(
                        "Memory file already exists ({existing_lines} lines). Set overwrite=true to replace it, append=true to append, or use `memory_edit` to patch specific lines."
                    ),
                );
            }

            let line_count = args.content.lines().count();
            match write_memory_file(paths, locks, &valid_name, args.content.clone()).await {
                Ok(entry) => MemoryWriteStatus::Ok {
                    file: entry.filename,
                    detail: format!(
                        "created: {line_count} lines, {}",
                        format_human_size(entry.size_bytes)
                    ),
                },
                Err(err) => return fail(valid_name, err.to_string()),
            }
        }

        MemoryWriteMode::Overwrite => {
            let existed = target.exists();
            let line_count = args.content.lines().count();
            match write_memory_file(paths, locks, &valid_name, args.content.clone()).await {
                Ok(entry) => {
                    let verb = if existed { "overwritten" } else { "created" };
                    MemoryWriteStatus::Ok {
                        file: entry.filename,
                        detail: format!(
                            "{verb}: {line_count} lines, {}",
                            format_human_size(entry.size_bytes)
                        ),
                    }
                }
                Err(err) => return fail(valid_name, err.to_string()),
            }
        }

        MemoryWriteMode::Append => {
            match append_memory_file(paths, locks, &valid_name, &args.content).await {
                Ok((entry, added_lines, total_lines)) => MemoryWriteStatus::Ok {
                    file: entry.filename,
                    detail: format!("appended: +{added_lines} lines, total {total_lines} lines"),
                },
                Err(err) => return fail(valid_name, err.to_string()),
            }
        }
    };

    MemoryWriteExecution {
        content: format_memory_write_results(&[status]),
        is_error: false,
    }
}
