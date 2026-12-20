//! Executor for `read_file` with typed line ranges, numbered `L<n>: ` output,
//! binary guard, 1,000-line cap, missing-file hints, and `ReadLedger` tracking.

use std::fs;
use std::path::PathBuf;

use crate::config::paths::OperonPaths;
use crate::policy::path_guard::resolve_fs_target_path;
use crate::session::store::activity::FileOutcome;
use crate::tools::dispatcher::ReadLedger;
use crate::tools::fs::shared::binary::{guess_binary_mime, is_binary_file_bytes};
use crate::tools::fs::shared::range::{format_sliced_file_block_numbered, slice_text_by_range};
use crate::tools::fs::shared::similarity::suggest_similar_files;

use super::args::ReadFileArgs;
use super::error::format_read_error;

/// Result of running `read_file`, carrying raw text, `is_error`, and file metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadFileExecution {
    /// Raw-text output for the requested file (or 3-part error banner).
    pub content: String,
    /// `true` if reading failed.
    pub is_error: bool,
    /// Single descriptor for the requested file.
    pub file_outcomes: Vec<FileOutcome>,
}

/// Executes `read_file`, updating `ledger` when the file is read successfully.
pub fn execute(
    paths: &OperonPaths,
    workspace_dir: Option<&str>,
    args: &ReadFileArgs,
    ledger: &mut ReadLedger,
) -> ReadFileExecution {
    let mut file = FileOutcome::new(&args.path, "read");
    let parsed_range = args.line_range();

    let search_root: Option<PathBuf> = workspace_dir
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|ws| paths.expand_tilde(ws).ok());

    let fail = |mut file: FileOutcome, what: String, ctx: String, fix: String| {
        let content = format_read_error(&what, &ctx, &fix);
        file.diagnostic = Some(content.clone());
        ReadFileExecution {
            content,
            is_error: true,
            file_outcomes: vec![file],
        }
    };

    let resolved = match resolve_fs_target_path(paths, workspace_dir, &args.path) {
        Ok(p) => p,
        Err(err) => {
            return fail(
                file,
                err.to_string(),
                format!("Requested path: '{}'", args.path),
                r#"Pass an absolute path or ensure workspace_dir is configured. Example: {"path": "Cargo.toml"}"#
                    .to_string(),
            );
        }
    };

    file.resolved_path = Some(resolved.to_string_lossy().into_owned());
    if !resolved.exists() {
        let root_for_hints = search_root
            .as_deref()
            .or_else(|| resolved.parent())
            .unwrap_or(&resolved);
        let suggestions = suggest_similar_files(root_for_hints, &args.path, 5);
        let hint_msg = if suggestions.is_empty() {
            "File does not exist. Use `glob_search` or `list_dir` to locate the exact path."
                .to_string()
        } else {
            format!(
                "File does not exist. Did you mean: {}?",
                suggestions.join(", ")
            )
        };
        return fail(
            file,
            format!("File not found: '{}'.", args.path),
            format!("Resolved absolute path checked: '{}'", resolved.display()),
            hint_msg,
        );
    }

    if resolved.is_dir() {
        return fail(
            file,
            format!("'{}' is a directory.", args.path),
            format!("Resolved path: '{}'", resolved.display()),
            format!(
                r#"Call `list_dir` on '{}'. Example: {{"path": "{}"}}"#,
                args.path, args.path
            ),
        );
    }

    let bytes = match fs::read(&resolved) {
        Ok(b) => b,
        Err(err) => {
            return fail(
                file,
                format!("Failed to read '{}': {err}", resolved.display()),
                format!("Resolved path: '{}'", resolved.display()),
                "Check file permissions or verify the file is readable.".to_string(),
            );
        }
    };

    if is_binary_file_bytes(&resolved, &bytes) {
        let mime = guess_binary_mime(&resolved);
        return fail(
            file,
            format!("Binary file rejected: '{}' ({mime}).", args.path),
            format!("Resolved path: '{}'", resolved.display()),
            "Use `view_media` for supported images/videos, or read UTF-8 text files only."
                .to_string(),
        );
    }

    let text = match String::from_utf8(bytes) {
        Ok(s) => s,
        Err(_) => {
            return fail(
                file,
                format!("Non-UTF-8 file rejected: '{}'.", args.path),
                format!("Resolved path: '{}'", resolved.display()),
                "Inspect only UTF-8 text files with `read_file`.".to_string(),
            );
        }
    };

    match slice_text_by_range(&args.path, &text, parsed_range) {
        Ok(sliced) => {
            file.status = "ok".into();
            file.range = Some(crate::session::store::activity::FileRange {
                start: sliced.actual_start,
                end: sliced.actual_end,
                sha256: crate::session::store::activity::digest(&sliced.text),
            });
            ledger.record_read(&resolved, parsed_range.map(|r| r.to_read_range()));
            ReadFileExecution {
                content: format_sliced_file_block_numbered(&args.path, &sliced),
                is_error: false,
                file_outcomes: vec![file],
            }
        }
        Err(range_err) => fail(
            file,
            range_err,
            format!("Resolved path: '{}'", resolved.display()),
            format!(
                r#"Adjust `start_line` / `end_line` to stay within file bounds. Example: {{"path": "{}", "start_line": 1, "end_line": 50}}"#,
                args.path
            ),
        ),
    }
}
