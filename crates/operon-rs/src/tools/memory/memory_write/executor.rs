//! Executor for `memory_write` scoped strictly to `~/.operon/memory/` via `guard`.

use std::fs;
use std::sync::Arc;

use crate::config::atomic::PathLockRegistry;
use crate::config::paths::OperonPaths;
use crate::tools::fs::shared::binary::format_human_size;
use crate::tools::memory::{resolve_memory_path, validate_memory_filename, write_memory_file};

use super::args::{MemoryWriteArgs, MemoryWriteMode};
use super::output::{MemoryWriteStatus, format_memory_write_results};

/// Outcome of executing `memory_write`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryWriteExecution {
    /// Formatted raw-text summary.
    pub content: String,
    /// `true` if any write operation failed.
    pub is_error: bool,
}

/// Executes all memory write operations atomically.
pub async fn execute(
    paths: &OperonPaths,
    locks: &Arc<PathLockRegistry>,
    args: &MemoryWriteArgs,
) -> MemoryWriteExecution {
    let mut statuses = Vec::with_capacity(args.operations.len());
    let mut any_failed = false;

    for op in &args.operations {
        let valid_name = match validate_memory_filename(&op.file) {
            Ok(name) => name,
            Err(err) => {
                any_failed = true;
                statuses.push(MemoryWriteStatus::Failed {
                    file: op.file.clone(),
                    reason: err.to_string(),
                });
                continue;
            }
        };

        let target = match resolve_memory_path(paths, &valid_name) {
            Ok(p) => p,
            Err(err) => {
                any_failed = true;
                statuses.push(MemoryWriteStatus::Failed {
                    file: valid_name,
                    reason: err.to_string(),
                });
                continue;
            }
        };

        match op.mode {
            MemoryWriteMode::Create => {
                if target.exists() {
                    any_failed = true;
                    let existing_lines = fs::read_to_string(&target)
                        .map(|s| s.lines().count())
                        .unwrap_or(0);
                    statuses.push(MemoryWriteStatus::Failed {
                        file: valid_name,
                        reason: format!(
                            "Memory file already exists ({existing_lines} lines). Use `memory_edit` to patch it or `memory_write` with mode=\"append\"/\"overwrite\"."
                        ),
                    });
                    continue;
                }

                let line_count = op.content.lines().count();
                match write_memory_file(paths, locks, &valid_name, op.content.clone()).await {
                    Ok(entry) => {
                        statuses.push(MemoryWriteStatus::Ok {
                            file: entry.filename,
                            detail: format!(
                                "created: {line_count} lines, {}",
                                format_human_size(entry.size_bytes)
                            ),
                        });
                    }
                    Err(err) => {
                        any_failed = true;
                        statuses.push(MemoryWriteStatus::Failed {
                            file: valid_name,
                            reason: err.to_string(),
                        });
                    }
                }
            }

            MemoryWriteMode::Overwrite => {
                let existed = target.exists();
                let line_count = op.content.lines().count();
                match write_memory_file(paths, locks, &valid_name, op.content.clone()).await {
                    Ok(entry) => {
                        let verb = if existed { "overwritten" } else { "created" };
                        statuses.push(MemoryWriteStatus::Ok {
                            file: entry.filename,
                            detail: format!(
                                "{verb}: {line_count} lines, {}",
                                format_human_size(entry.size_bytes)
                            ),
                        });
                    }
                    Err(err) => {
                        any_failed = true;
                        statuses.push(MemoryWriteStatus::Failed {
                            file: valid_name,
                            reason: err.to_string(),
                        });
                    }
                }
            }

            MemoryWriteMode::Append => {
                let next_content = if target.exists() {
                    match fs::read_to_string(&target) {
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
                            statuses.push(MemoryWriteStatus::Failed {
                                file: valid_name,
                                reason: format!("Failed to read existing memory file: {err}"),
                            });
                            continue;
                        }
                    }
                } else {
                    op.content.clone()
                };

                let added_lines = op.content.lines().count();
                let total_lines = next_content.lines().count();
                match write_memory_file(paths, locks, &valid_name, next_content).await {
                    Ok(entry) => {
                        statuses.push(MemoryWriteStatus::Ok {
                            file: entry.filename,
                            detail: format!(
                                "appended: +{added_lines} lines, total {total_lines} lines"
                            ),
                        });
                    }
                    Err(err) => {
                        any_failed = true;
                        statuses.push(MemoryWriteStatus::Failed {
                            file: valid_name,
                            reason: err.to_string(),
                        });
                    }
                }
            }
        }
    }

    MemoryWriteExecution {
        content: format_memory_write_results(&statuses),
        is_error: any_failed,
    }
}
