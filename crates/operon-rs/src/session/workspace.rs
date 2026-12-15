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
    /// Whether `workspace_dir` is inside a Git repository work tree.
    pub is_git_repo: bool,
    /// Currently checked-out Git branch (`None` when not a Git repository; `"HEAD"` when detached).
    pub current_branch: Option<String>,
    /// Local branches sorted with `current_branch` preserved (empty when not a Git repository).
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
/// If `workspace_dir` is not a Git repository (or `git` is unavailable), returns
/// `is_git_repo: false`, `current_branch: None`, and `branches: []` so the UI displays
/// `"No repo"` instead of fabricating a `"main"` branch.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub async fn list_branches(
    paths: &OperonPaths,
    workspace_dir: &str,
) -> Result<WorkspaceBranchesResult> {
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

    let work_tree_out = tokio::process::Command::new("git")
        .args(["rev-parse", "--is-inside-work-tree"])
        .current_dir(&resolved)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .await;

    let is_inside_repo = match work_tree_out {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout)
            .trim()
            .eq_ignore_ascii_case("true"),
        _ => false,
    };

    if !is_inside_repo {
        return Ok(WorkspaceBranchesResult {
            workspace_dir: trimmed.to_string(),
            is_git_repo: false,
            current_branch: None,
            branches: Vec::new(),
        });
    }

    let head_out = tokio::process::Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(&resolved)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .await;

    let mut current_raw = match head_out {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout).trim().to_string(),
        _ => String::new(),
    };

    // Unborn HEAD (fresh `git init` with 0 commits) fails `rev-parse HEAD` but has a symbolic ref.
    if current_raw.is_empty()
        && let Ok(sym_out) = tokio::process::Command::new("git")
            .args(["symbolic-ref", "--short", "HEAD"])
            .current_dir(&resolved)
            .env("GIT_TERMINAL_PROMPT", "0")
            .output()
            .await
        && sym_out.status.success()
    {
        current_raw = String::from_utf8_lossy(&sym_out.stdout).trim().to_string();
    }

    let current_branch = (!current_raw.is_empty()).then_some(current_raw);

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

    if let Some(ref cur) = current_branch
        && cur != "HEAD"
        && (branches.is_empty() || !branches.iter().any(|b| b == cur))
    {
        branches.insert(0, cur.clone());
    }

    Ok(WorkspaceBranchesResult {
        workspace_dir: trimmed.to_string(),
        is_git_repo: true,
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

#[cfg(all(test, not(any(target_os = "android", target_os = "ios"))))]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use uuid::Uuid;

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(label: &str) -> Self {
            let p = std::env::temp_dir().join(format!("operon-ws-{label}-{}", Uuid::new_v4()));
            fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[tokio::test]
    async fn list_branches_reports_no_repo_for_plain_folder_and_detects_git_repo() {
        let dir = TempDir::new("git");
        let plain = dir.0.join("plain-folder");
        fs::create_dir_all(&plain).unwrap();
        let paths = OperonPaths::from_root(&dir.0);

        let non_repo = list_branches(&paths, &plain.to_string_lossy())
            .await
            .expect("plain folder should succeed");
        assert!(!non_repo.is_git_repo);
        assert_eq!(non_repo.current_branch, None);
        assert!(non_repo.branches.is_empty());

        let repo = dir.0.join("git-repo");
        fs::create_dir_all(&repo).unwrap();
        let init_status = std::process::Command::new("git")
            .args(["init", "-b", "main"])
            .current_dir(&repo)
            .output();
        if let Ok(out) = init_status
            && out.status.success()
        {
            let repo_res = list_branches(&paths, &repo.to_string_lossy())
                .await
                .expect("git repo should succeed");
            assert!(repo_res.is_git_repo);
            assert_eq!(repo_res.current_branch.as_deref(), Some("main"));
            assert_eq!(repo_res.branches, vec!["main".to_string()]);
        }
    }
}
