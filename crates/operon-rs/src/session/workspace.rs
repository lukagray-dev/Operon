//! Local Git branch inspection & checkout helpers (`workspace.branches`, `workspace.checkout`).
//!
//! What this file does:
//! - Lists local Git branches + `current_branch` for a project `workspace_dir`
//!   and checks out an existing branch cleanly via `git` subprocesses.
//! - Compiled out on Mobile (`android` / `ios`) where local repository shells do not exist.
//!
//! How it connects:
//! - Invoked by `operon-bridge::handlers::session` for the Input Panel project/branch bar.

use serde::{Deserialize, Serialize};

use crate::config::OperonPaths;
use crate::error::{OperonError, Result};

/// Branch listing returned by `workspace.branches`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceBranchesResult {
    /// Canonical or normalized workspace directory queried.
    pub workspace_dir: String,
    /// Currently checked-out Git branch (or `"HEAD"` when detached / fallback `"main"`).
    pub current_branch: String,
    /// Local branches sorted with `current_branch` preserved.
    pub branches: Vec<String>,
}

/// Checkout outcome returned by `workspace.checkout`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceCheckoutResult {
    /// Target workspace directory.
    pub workspace_dir: String,
    /// Active Git branch after checkout.
    pub current_branch: String,
}

/// Lists local Git branches for `workspace_dir`.
///
/// If `workspace_dir` is not a Git repository (or `git` is unavailable), returns a safe
/// single-item fallback `["main"]` so non-Git project folders still render cleanly in the UI.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub async fn list_branches(paths: &OperonPaths, workspace_dir: &str) -> Result<WorkspaceBranchesResult> {
    let trimmed = workspace_dir.trim();
    if trimmed.is_empty() {
        return Err(OperonError::Validation(
            "workspace_dir must not be empty".to_string(),
        ));
    }

    let resolved = paths.expand_tilde(trimmed)?;
    if !resolved.is_dir() {
        return Err(OperonError::NotFound(format!(
            "workspace directory does not exist: '{}'",
            resolved.display()
        )));
    }

    let head_out = tokio::process::Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(&resolved)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .await;

    let Ok(head_res) = head_out else {
        return Ok(WorkspaceBranchesResult {
            workspace_dir: trimmed.to_string(),
            current_branch: "main".to_string(),
            branches: vec!["main".to_string()],
        });
    };

    if !head_res.status.success() {
        return Ok(WorkspaceBranchesResult {
            workspace_dir: trimmed.to_string(),
            current_branch: "main".to_string(),
            branches: vec!["main".to_string()],
        });
    }

    let current_raw = String::from_utf8_lossy(&head_res.stdout).trim().to_string();
    let current_branch = if current_raw.is_empty() {
        "main".to_string()
    } else {
        current_raw
    };

    let refs_out = tokio::process::Command::new("git")
        .args(["for-each-ref", "--format=%(refname:short)", "refs/heads/"])
        .current_dir(&resolved)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .await;

    let mut branches = match refs_out {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect::<Vec<_>>(),
        _ => Vec::new(),
    };

    if branches.is_empty() || !branches.iter().any(|b| b == &current_branch) {
        if !current_branch.is_empty() && current_branch != "HEAD" {
            branches.insert(0, current_branch.clone());
        } else if branches.is_empty() {
            branches.push("main".to_string());
        }
    }

    Ok(WorkspaceBranchesResult {
        workspace_dir: trimmed.to_string(),
        current_branch,
        branches,
    })
}

/// Checks out `branch` inside `workspace_dir` using `git checkout`.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub async fn checkout_branch(
    paths: &OperonPaths,
    workspace_dir: &str,
    branch: &str,
) -> Result<WorkspaceCheckoutResult> {
    let trimmed_dir = workspace_dir.trim();
    let trimmed_branch = branch.trim();
    if trimmed_dir.is_empty() || trimmed_branch.is_empty() {
        return Err(OperonError::Validation(
            "workspace_dir and branch must be non-empty".to_string(),
        ));
    }
    if trimmed_branch.starts_with('-') || trimmed_branch.contains('\0') {
        return Err(OperonError::Validation(format!(
            "invalid git branch name: '{trimmed_branch}'"
        )));
    }

    let resolved = paths.expand_tilde(trimmed_dir)?;
    if !resolved.is_dir() {
        return Err(OperonError::NotFound(format!(
            "workspace directory does not exist: '{}'",
            resolved.display()
        )));
    }

    let out = tokio::process::Command::new("git")
        .args(["checkout", trimmed_branch])
        .current_dir(&resolved)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .await
        .map_err(|e| OperonError::Session(format!("failed to execute git checkout: {e}")))?;

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(OperonError::Session(if stderr.is_empty() {
            format!("git checkout '{trimmed_branch}' failed")
        } else {
            stderr
        }));
    }

    Ok(WorkspaceCheckoutResult {
        workspace_dir: trimmed_dir.to_string(),
        current_branch: trimmed_branch.to_string(),
    })
}

/// Mobile stub: local Git repository inspection is unavailable on Android/iOS.
#[cfg(any(target_os = "android", target_os = "ios"))]
pub async fn list_branches(
    _paths: &OperonPaths,
    _workspace_dir: &str,
) -> Result<WorkspaceBranchesResult> {
    Err(OperonError::PermissionDenied(
        "local Git workspace operations are unavailable on mobile".to_string(),
    ))
}

/// Mobile stub: local Git branch checkout is unavailable on Android/iOS.
#[cfg(any(target_os = "android", target_os = "ios"))]
pub async fn checkout_branch(
    _paths: &OperonPaths,
    _workspace_dir: &str,
    _branch: &str,
) -> Result<WorkspaceCheckoutResult> {
    Err(OperonError::PermissionDenied(
        "local Git workspace operations are unavailable on mobile".to_string(),
    ))
}
