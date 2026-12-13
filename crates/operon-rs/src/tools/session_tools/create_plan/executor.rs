//! Atomic executor for `create_plan` writing inside `<workspace_dir>/.operon/`.

use std::path::PathBuf;
use std::sync::Arc;

use crate::config::atomic::{PathLockRegistry, write_bytes_locked};
use crate::config::paths::OperonPaths;

use super::args::CreatePlanArgs;
use super::error::format_create_plan_error;
use super::output::format_plan_created;

/// Outcome of executing `create_plan`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreatePlanExecution {
    /// Formatted raw-text summary or 3-part error banner.
    pub content: String,
    /// Whether plan creation failed.
    pub is_error: bool,
}

/// Sanitizes an optional plan title into `<slug>.md` (falling back to `PLAN.md`).
#[must_use]
pub fn sanitize_plan_filename(title: Option<&str>) -> String {
    let Some(raw) = title.map(str::trim).filter(|s| !s.is_empty()) else {
        return "PLAN.md".to_string();
    };

    // Reject path traversal or explicit path separators cleanly by falling back or stripping.
    let without_ext = raw
        .strip_suffix(".md")
        .or_else(|| raw.strip_suffix(".MD"))
        .unwrap_or(raw);
    if without_ext.contains("..") || without_ext.contains('/') || without_ext.contains('\\') {
        return "PLAN.md".to_string();
    }

    let mut slug = String::with_capacity(without_ext.len());
    let mut prev_dash = false;
    for ch in without_ext.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash {
            slug.push('-');
            prev_dash = true;
        }
    }
    let cleaned = slug.trim_matches('-');
    if cleaned.is_empty() {
        "PLAN.md".to_string()
    } else {
        format!("{cleaned}.md")
    }
}

/// Resolves `<workspace_dir>/.operon/` (falling back to `~/.operon/workspace/.operon/`)
/// and writes the plan file atomically.
pub async fn execute(
    paths: &OperonPaths,
    locks: &Arc<PathLockRegistry>,
    workspace_dir: Option<&str>,
    args: &CreatePlanArgs,
) -> CreatePlanExecution {
    let ws_root: PathBuf = match workspace_dir.map(str::trim).filter(|s| !s.is_empty()) {
        Some(ws) => match paths.expand_tilde(ws) {
            Ok(p) => p,
            Err(err) => {
                return CreatePlanExecution {
                    content: format_create_plan_error(
                        &err.to_string(),
                        &format!("Workspace dir: '{ws}'"),
                        "Ensure workspace_dir is valid or reset to default ~/.operon/workspace.",
                    ),
                    is_error: true,
                };
            }
        },
        None => paths.workspace_dir(),
    };

    let filename = sanitize_plan_filename(args.title.as_deref());
    let plan_path = ws_root.join(".operon").join(filename);
    let mut bytes = args.content.as_bytes().to_vec();
    if !bytes.ends_with(b"\n") {
        bytes.push(b'\n');
    }

    match write_bytes_locked(locks, &plan_path, bytes).await {
        Ok(()) => CreatePlanExecution {
            content: format_plan_created(&plan_path),
            is_error: false,
        },
        Err(err) => CreatePlanExecution {
            content: format_create_plan_error(
                &format!("Failed to write plan file: {err}"),
                &format!("Target path: '{}'", plan_path.display()),
                "Verify workspace directory permissions and retry.",
            ),
            is_error: true,
        },
    }
}
