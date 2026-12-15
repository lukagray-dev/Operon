//! Executor for `read_files` with range parsing, binary guard, 1,000-line cap,
//! missing-file self-correction hints, and `ReadLedger` tracking.

use std::fs;
use std::path::PathBuf;

use crate::config::paths::OperonPaths;
use crate::policy::path_guard::resolve_fs_target_path;
use crate::session::store::activity::FileOutcome;
use crate::tools::dispatcher::ReadLedger;
use crate::tools::fs::shared::binary::{guess_binary_mime, is_binary_file_bytes};
use crate::tools::fs::shared::range::{
    format_sliced_file_block, parse_path_and_range, slice_text_by_range,
};
use crate::tools::fs::shared::similarity::suggest_similar_files;

use super::args::ReadFilesArgs;
use super::error::format_read_error;
use super::output::format_entry_error;

/// Result of running `read_files`, carrying combined raw text and `is_error`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadFilesExecution {
    /// Combined raw-text output across all requested files.
    pub content: String,
    /// `true` only when every requested path failed (`docs/TOOLS-AND-RESEARCH.md` §2.1).
    pub is_error: bool,
    /// One descriptor per input, including repeated entries and failures.
    pub file_outcomes: Vec<FileOutcome>,
}

/// Executes `read_files`, updating `ledger` for every file read successfully.
pub fn execute(
    paths: &OperonPaths,
    workspace_dir: Option<&str>,
    args: &ReadFilesArgs,
    ledger: &mut ReadLedger,
) -> ReadFilesExecution {
    let mut blocks = Vec::with_capacity(args.paths.len());
    let mut success_count = 0usize;
    let mut failure_count = 0usize;
    let mut last_error_detail: Option<(String, String, String)> = None;

    let search_root: Option<PathBuf> = workspace_dir
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|ws| paths.expand_tilde(ws).ok());

    let mut file_outcomes = Vec::with_capacity(args.paths.len());
    for raw_entry in &args.paths {
        file_outcomes.push(FileOutcome::new(raw_entry, "read"));
        let file = file_outcomes.last_mut().expect("just inserted");
        let (clean_path, parsed_range) = match parse_path_and_range(raw_entry) {
            Ok(pair) => pair,
            Err((what, fix)) => {
                failure_count += 1;
                last_error_detail = Some((
                    what.clone(),
                    format!("Requested entry: '{raw_entry}'"),
                    fix.clone(),
                ));
                blocks.push(format_entry_error(raw_entry, &format!("{what} {fix}")));
                continue;
            }
        };

        file.path = clean_path.clone();
        let resolved = match resolve_fs_target_path(paths, workspace_dir, &clean_path) {
            Ok(p) => p,
            Err(err) => {
                failure_count += 1;
                let msg = err.to_string();
                last_error_detail = Some((
                    msg.clone(),
                    format!("Requested path: '{clean_path}'"),
                    r#"Pass an absolute path or ensure workspace_dir is configured. Example: {"paths": ["Cargo.toml"]}"#.to_string(),
                ));
                blocks.push(format_entry_error(&clean_path, &msg));
                continue;
            }
        };

        file.resolved_path = Some(resolved.to_string_lossy().into_owned());
        if !resolved.exists() {
            failure_count += 1;
            let root_for_hints = search_root
                .as_deref()
                .or_else(|| resolved.parent())
                .unwrap_or(&resolved);
            let suggestions = suggest_similar_files(root_for_hints, &clean_path, 5);
            let hint_msg = if suggestions.is_empty() {
                "File does not exist. Use `glob_search` or `list_dir` to locate the exact path."
                    .to_string()
            } else {
                format!(
                    "File does not exist. Did you mean: {}?",
                    suggestions.join(", ")
                )
            };
            last_error_detail = Some((
                format!("File not found: '{clean_path}'."),
                format!("Resolved absolute path checked: '{}'", resolved.display()),
                hint_msg.clone(),
            ));
            blocks.push(format_entry_error(
                &clean_path,
                &format!("Not found at '{}'. {hint_msg}", resolved.display()),
            ));
            continue;
        }

        if resolved.is_dir() {
            failure_count += 1;
            let msg = "Target is a directory, not a file. Use `list_dir` instead.";
            last_error_detail = Some((
                format!("'{clean_path}' is a directory."),
                format!("Resolved path: '{}'", resolved.display()),
                format!(
                    r#"Call `list_dir` on '{clean_path}'. Example: {{"path": "{clean_path}"}}"#
                ),
            ));
            blocks.push(format_entry_error(&clean_path, msg));
            continue;
        }

        let bytes = match fs::read(&resolved) {
            Ok(b) => b,
            Err(err) => {
                failure_count += 1;
                let msg = format!("Failed to read '{}': {err}", resolved.display());
                last_error_detail = Some((
                    msg.clone(),
                    format!("Resolved path: '{}'", resolved.display()),
                    "Check file permissions or verify the file is readable.".to_string(),
                ));
                blocks.push(format_entry_error(&clean_path, &msg));
                continue;
            }
        };

        if is_binary_file_bytes(&resolved, &bytes) {
            failure_count += 1;
            let mime = guess_binary_mime(&resolved);
            let msg = format!(
                "Binary file detected ({mime}). Use `view_media` for supported images/videos."
            );
            last_error_detail = Some((
                format!("Binary file rejected: '{clean_path}' ({mime})."),
                format!("Resolved path: '{}'", resolved.display()),
                "Use `view_media` for supported images/videos, or read UTF-8 text files only."
                    .to_string(),
            ));
            blocks.push(format_entry_error(&clean_path, &msg));
            continue;
        }

        let text = match String::from_utf8(bytes) {
            Ok(s) => s,
            Err(_) => {
                failure_count += 1;
                let msg = "File is not valid UTF-8 text.";
                last_error_detail = Some((
                    format!("Non-UTF-8 file rejected: '{clean_path}'."),
                    format!("Resolved path: '{}'", resolved.display()),
                    "Inspect only UTF-8 text files with `read_files`.".to_string(),
                ));
                blocks.push(format_entry_error(&clean_path, msg));
                continue;
            }
        };

        match slice_text_by_range(&clean_path, &text, parsed_range) {
            Ok(sliced) => {
                file.status = "ok".into();
                file.range = Some(crate::session::store::activity::FileRange {
                    start: sliced.actual_start,
                    end: sliced.actual_end,
                    sha256: crate::session::store::activity::digest(&sliced.text),
                });
                success_count += 1;
                ledger.record_read(&resolved, parsed_range.map(|r| r.to_read_range()));
                blocks.push(format_sliced_file_block(&clean_path, &sliced));
            }
            Err(range_err) => {
                failure_count += 1;
                last_error_detail = Some((
                    range_err.clone(),
                    format!("Resolved path: '{}'", resolved.display()),
                    format!(
                        r#"Adjust the `#start-end` suffix to stay within file bounds. Example: {{"paths": ["{clean_path}#1-50"]}}"#
                    ),
                ));
                blocks.push(format_entry_error(&clean_path, &range_err));
            }
        }
    }

    for (file, block) in file_outcomes.iter_mut().zip(&blocks) {
        if file.status == "failed" {
            file.diagnostic = Some(block.clone());
        }
    }
    // If every single requested file failed and only one entry failed, emit the full 3-part
    // recovery banner; for multiple failed entries, keep each inline block + summary header.
    if success_count == 0
        && failure_count == 1
        && let Some((what, ctx, fix)) = last_error_detail
    {
        return ReadFilesExecution {
            file_outcomes,
            content: format_read_error(&what, &ctx, &fix),
            is_error: true,
        };
    }

    ReadFilesExecution {
        file_outcomes,
        content: blocks.join("\n"),
        is_error: success_count == 0,
    }
}
