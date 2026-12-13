//! Executor for `list_dir` with deterministic dirs-first sorting, bounded depth (`1..=10`),
//! and 1,000-entry safety cap.

use std::fs;
use std::path::Path;

use crate::config::paths::OperonPaths;
use crate::policy::path_guard::resolve_fs_target_path;

use super::args::ListDirArgs;
use super::error::format_list_error;
use super::output::{ListedEntry, format_listing};

const MAX_LIST_ENTRIES: usize = 1_000;
const DIR_SIZE_STAT_CAP: usize = 4_000;

/// Outcome of executing `list_dir`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListDirExecution {
    /// Raw-text formatted directory listing or 3-part error banner.
    pub content: String,
    /// Whether listing failed.
    pub is_error: bool,
}

/// Lists directory contents up to `args.depth` levels deep.
pub fn execute(
    paths: &OperonPaths,
    workspace_dir: Option<&str>,
    args: &ListDirArgs,
) -> ListDirExecution {
    let raw_dir = args.path.as_deref().unwrap_or(".");
    let resolved = match resolve_fs_target_path(paths, workspace_dir, raw_dir) {
        Ok(p) => p,
        Err(err) => {
            return ListDirExecution {
                content: format_list_error(
                    &err.to_string(),
                    &format!("Requested path: '{raw_dir}'"),
                    r#"Pass an absolute path or configure a session workspace_dir. Example: {"path": "."}"#,
                ),
                is_error: true,
            };
        }
    };

    if !resolved.exists() {
        return ListDirExecution {
            content: format_list_error(
                &format!("Directory not found: '{raw_dir}'."),
                &format!("Resolved path checked: '{}'", resolved.display()),
                r#"Check the directory name and retry. Example: {"path": "."}"#,
            ),
            is_error: true,
        };
    }

    if !resolved.is_dir() {
        return ListDirExecution {
            content: format_list_error(
                &format!("'{raw_dir}' is a file, not a directory."),
                &format!("Resolved path: '{}'", resolved.display()),
                &format!(
                    r#"Use `read_files` to inspect file contents. Example: {{"paths": ["{raw_dir}"]}}"#
                ),
            ),
            is_error: true,
        };
    }

    let mut entries = Vec::new();
    let mut truncated = false;
    if let Err(err) = collect_recursive(
        &resolved,
        &resolved,
        1,
        args.depth,
        &mut entries,
        &mut truncated,
    ) {
        return ListDirExecution {
            content: format_list_error(
                &format!("Failed to read directory '{}': {err}", resolved.display()),
                &format!("Target path: '{}'", resolved.display()),
                "Verify directory read permissions.",
            ),
            is_error: true,
        };
    }

    let display_dir = args
        .path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| resolved.to_string_lossy().replace('\\', "/"));

    ListDirExecution {
        content: format_listing(&display_dir, &entries, truncated),
        is_error: false,
    }
}

fn collect_recursive(
    root: &Path,
    current: &Path,
    current_depth: usize,
    max_depth: usize,
    out: &mut Vec<ListedEntry>,
    truncated: &mut bool,
) -> std::io::Result<()> {
    if out.len() >= MAX_LIST_ENTRIES {
        *truncated = true;
        return Ok(());
    }

    let mut dirs = Vec::new();
    let mut files = Vec::new();

    for entry_res in fs::read_dir(current)? {
        let Ok(entry) = entry_res else {
            continue;
        };
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");

        if meta.is_dir() {
            dirs.push((rel, path));
        } else {
            files.push((rel, meta.len()));
        }
    }

    dirs.sort_by(|a, b| a.0.cmp(&b.0));
    files.sort_by(|a, b| a.0.cmp(&b.0));

    for (rel, dir_path) in dirs {
        if out.len() >= MAX_LIST_ENTRIES {
            *truncated = true;
            return Ok(());
        }
        let size_bytes = compute_dir_size_bounded(&dir_path);
        out.push(ListedEntry {
            display_name: format!("{rel}/"),
            is_dir: true,
            size_bytes,
        });
        if current_depth < max_depth {
            collect_recursive(
                root,
                &dir_path,
                current_depth + 1,
                max_depth,
                out,
                truncated,
            )?;
        }
    }

    for (rel, size_bytes) in files {
        if out.len() >= MAX_LIST_ENTRIES {
            *truncated = true;
            return Ok(());
        }
        out.push(ListedEntry {
            display_name: rel,
            is_dir: false,
            size_bytes,
        });
    }

    Ok(())
}

fn compute_dir_size_bounded(dir: &Path) -> u64 {
    let mut total = 0_u64;
    let mut stack = vec![dir.to_path_buf()];
    let mut visited = 0usize;

    while let Some(next_dir) = stack.pop() {
        let Ok(read_dir) = fs::read_dir(next_dir) else {
            continue;
        };
        for entry_res in read_dir {
            visited += 1;
            if visited > DIR_SIZE_STAT_CAP {
                return total;
            }
            let Ok(entry) = entry_res else {
                continue;
            };
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_dir() {
                stack.push(entry.path());
            } else {
                total = total.saturating_add(meta.len());
            }
        }
    }
    total
}
