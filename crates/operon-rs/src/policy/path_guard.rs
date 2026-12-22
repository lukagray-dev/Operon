//! Canonical path containment, symlink safety, cross-OS skip, and `~/.operon/memory/` isolation.
//!
//! What this file does:
//! - Resolves relative `fs_tools` paths against `session.workspace_dir` and expands `~`.
//! - Resolves symlinks via `std::fs::canonicalize()` (including deepest-existing-ancestor
//!   canonicalization when creating new files) so `..` or symlinks cannot escape allowed roots.
//! - Skips `allowed_directories` entries from foreign OSes (`is_foreign_os_path`) without
//!   ever deleting them from `permissions.json`.
//! - Blocks `fs_tools` from touching `~/.operon/memory/` unless explicitly allowlisted.
//!
//! How it connects:
//! - Called by `policy::evaluator` Step 2 and reused by `tools::fs::*` for safe path resolution.

use std::fs;
use std::path::{Component, Path, PathBuf};

use serde_json::Value;

use crate::config::paths::{OperonPaths, is_foreign_os_path};
use crate::error::{OperonError, Result};
use crate::tools::shared::coerce_json_array_lenient;

/// Outcome of checking a canonical filesystem path against `allowed_directories`
/// and the `~/.operon/memory/` isolation boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathBoundaryStatus {
    /// Path is inside at least one canonicalized entry of `allowed_directories`.
    Allowed,
    /// Path points inside `~/.operon/memory/` while memory is not explicitly allowlisted.
    MemoryIsolated {
        /// Canonical target path inside memory.
        canonical_target: PathBuf,
        /// Canonical `~/.operon/memory/` root.
        memory_root: PathBuf,
    },
    /// Path is outside all locally valid `allowed_directories`.
    OutOfBounds {
        /// Canonicalized target path that triggered the prompt.
        canonical_target: PathBuf,
        /// Suggested directory root to add if the user clicks "Allow & Add to Allowlist".
        suggested_root: PathBuf,
    },
}

/// Strips the Windows verbatim device prefix (`\\?\` or `\\?\UNC\`) from a path string
/// so paths remain clean, human-readable, and consistent across UI, config, and LLM prompts.
#[must_use]
pub fn strip_verbatim_str(raw: &str) -> String {
    if let Some(unc_tail) = raw.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{unc_tail}");
    }
    if let Some(drive_tail) = raw.strip_prefix(r"\\?\") {
        return drive_tail.to_string();
    }
    raw.to_string()
}

/// Strips the Windows verbatim device prefix (`\\?\` or `\\?\UNC\`) from a [`PathBuf`].
#[must_use]
pub fn strip_windows_verbatim_prefix(path: PathBuf) -> PathBuf {
    let raw = path.to_string_lossy();
    let stripped = strip_verbatim_str(&raw);
    if stripped.len() == raw.len() {
        path
    } else {
        PathBuf::from(stripped)
    }
}

/// Lexically collapses `.` and `..` segments on an absolute path without touching disk.
///
/// Think of this as tidying `D:\proj\src\..\Cargo.toml` into `D:\proj\Cargo.toml`
/// before we ask the OS to canonicalize the deepest existing folder on disk.
fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Prefix(p) => out.push(p.as_os_str()),
            Component::RootDir => out.push(comp.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                // Only pop normal path segments; never pop past prefix/root.
                if matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    out.pop();
                }
            }
            Component::Normal(seg) => out.push(seg),
        }
    }
    out
}

/// Canonicalizes `path` even if the final file or leaf subdirectories don't exist yet.
///
/// If `path` exists on disk, `std::fs::canonicalize` resolves every symlink directly.
/// If `path` does not exist yet (e.g., `write_file` with `mode="create"`), we walk up
/// until we find an ancestor directory that *does* exist, canonicalize that ancestor,
/// and re-attach the remaining tail segments.
pub fn canonicalize_with_ancestor(path: &Path) -> Result<PathBuf> {
    let lexical = normalize_lexical(path);
    if lexical.exists() {
        return fs::canonicalize(&lexical)
            .map(strip_windows_verbatim_prefix)
            .map_err(|e| OperonError::io(&lexical, e));
    }

    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    let mut cursor = lexical.as_path();

    while !cursor.exists() {
        let Some(name) = cursor.file_name() else {
            // Reached filesystem root without finding an existing directory (e.g. missing drive).
            return Ok(strip_windows_verbatim_prefix(lexical));
        };
        tail.push(name.to_os_string());
        let Some(parent) = cursor.parent() else {
            return Ok(strip_windows_verbatim_prefix(lexical));
        };
        cursor = parent;
    }

    let mut resolved = fs::canonicalize(cursor)
        .map(strip_windows_verbatim_prefix)
        .map_err(|e| OperonError::io(cursor, e))?;
    for seg in tail.into_iter().rev() {
        resolved.push(seg);
    }
    Ok(resolved)
}

/// Resolves a raw `fs_tools` path string (with `~` expansion and relative `workspace_dir`
/// anchoring) into a canonical absolute `PathBuf`.
pub fn resolve_fs_target_path(
    paths: &OperonPaths,
    workspace_dir: Option<&str>,
    raw_path: &str,
) -> Result<PathBuf> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err(OperonError::Validation(
            "filesystem target path must not be empty".to_string(),
        ));
    }

    let expanded = paths.expand_tilde(trimmed)?;
    let combined = if expanded.is_absolute() {
        expanded
    } else {
        let ws = workspace_dir
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                OperonError::Validation(format!(
                    "relative path '{trimmed}' requires a configured session workspace_dir"
                ))
            })?;
        let expanded_ws = paths.expand_tilde(ws)?;
        if !expanded_ws.is_absolute() {
            return Err(OperonError::Validation(format!(
                "workspace_dir '{ws}' must resolve to an absolute path"
            )));
        }
        expanded_ws.join(expanded)
    };

    canonicalize_with_ancestor(&combined)
}

/// Canonicalizes all locally valid entries in `permissions.allowed_directories`.
///
/// Entries formatted for another OS (e.g. `/Users/alex/...` when running on Windows) or
/// non-existent local folders are skipped silently during evaluation while remaining untouched
/// in `permissions.json`.
#[must_use]
pub fn canonicalize_allowed_directories(
    paths: &OperonPaths,
    allowed_directories: &[String],
) -> Vec<PathBuf> {
    let mut roots = Vec::with_capacity(allowed_directories.len());
    for raw in allowed_directories {
        let trimmed = raw.trim();
        if trimmed.is_empty() || is_foreign_os_path(trimmed) {
            continue;
        }
        let Ok(expanded) = paths.expand_tilde(trimmed) else {
            continue;
        };
        if !expanded.exists() {
            continue;
        }
        if let Ok(canon) = fs::canonicalize(&expanded) {
            roots.push(strip_windows_verbatim_prefix(canon));
        }
    }
    roots
}

/// Returns the best directory root to store in `allowed_directories` if the Owner chooses
/// **Allow & Add to Allowlist** for `canonical_target`.
#[must_use]
pub fn suggested_allowlist_root(canonical_target: &Path, is_dir_tool: bool) -> PathBuf {
    if canonical_target.is_dir() || is_dir_tool {
        return canonical_target.to_path_buf();
    }
    canonical_target
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| canonical_target.to_path_buf())
}

/// Evaluates whether `canonical_target` is permitted under `allowed_directories`
/// while enforcing `~/.operon/memory/` isolation for `fs_tools`.
pub fn check_fs_path_boundary(
    paths: &OperonPaths,
    canonical_target: &Path,
    allowed_directories: &[String],
    is_dir_tool: bool,
) -> Result<PathBoundaryStatus> {
    check_fs_path_boundary_with_extra_roots(
        paths,
        canonical_target,
        allowed_directories,
        &[],
        is_dir_tool,
    )
}

/// Evaluates whether `canonical_target` is permitted under `allowed_directories`
/// or an additional read-only root list (used for enabled connector skill directories),
/// while still enforcing `~/.operon/memory/` isolation first.
pub fn check_fs_path_boundary_with_extra_roots(
    paths: &OperonPaths,
    canonical_target: &Path,
    allowed_directories: &[String],
    extra_allowed_roots: &[PathBuf],
    is_dir_tool: bool,
) -> Result<PathBoundaryStatus> {
    let allowed_roots = canonicalize_allowed_directories(paths, allowed_directories);
    let memory_root = canonicalize_with_ancestor(&paths.memory_dir())?;

    // Block `fs_tools` from touching `~/.operon/memory/` unless the Owner explicitly added
    // `~/.operon/memory/` (or a parent like `~/.operon/`) to `allowed_directories`.
    let memory_explicitly_allowed = allowed_roots
        .iter()
        .any(|root| memory_root.starts_with(root));
    if canonical_target.starts_with(&memory_root) && !memory_explicitly_allowed {
        return Ok(PathBoundaryStatus::MemoryIsolated {
            canonical_target: canonical_target.to_path_buf(),
            memory_root,
        });
    }

    if allowed_roots
        .iter()
        .chain(extra_allowed_roots.iter())
        .any(|root| canonical_target.starts_with(root))
    {
        return Ok(PathBoundaryStatus::Allowed);
    }

    Ok(PathBoundaryStatus::OutOfBounds {
        canonical_target: canonical_target.to_path_buf(),
        suggested_root: suggested_allowlist_root(canonical_target, is_dir_tool),
    })
}

/// Strips an optional `#start-end`, `#Lstart-Lend`, `#start-EOF`, or `:start-end` range
/// suffix from a `read_files` path argument without altering literal `#` characters in filenames.
#[must_use]
pub fn strip_read_range_suffix(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some(pos) = trimmed.rfind('#')
        && pos > 0
        && is_valid_range_spec(&trimmed[pos + 1..])
    {
        return &trimmed[..pos];
    }
    if let Some(pos) = trimmed.rfind(':') {
        // Never treat a Windows drive prefix like `C:\foo` as a line range.
        let is_windows_drive = pos == 1
            && trimmed
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphabetic);
        if !is_windows_drive && pos > 0 && is_valid_range_spec(&trimmed[pos + 1..]) {
            return &trimmed[..pos];
        }
    }
    trimmed
}

fn is_valid_range_spec(spec: &str) -> bool {
    let Some((left, right)) = spec.split_once('-') else {
        return false;
    };
    let left_clean = left
        .strip_prefix('L')
        .or_else(|| left.strip_prefix('l'))
        .unwrap_or(left);
    if left_clean.is_empty() || !left_clean.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    if right.eq_ignore_ascii_case("eof") {
        return true;
    }
    let right_clean = right
        .strip_prefix('L')
        .or_else(|| right.strip_prefix('l'))
        .unwrap_or(right);
    !right_clean.is_empty() && right_clean.bytes().all(|b| b.is_ascii_digit())
}

/// Extracts all raw target paths and whether the tool targets directories from `tool_name` + `input`.
///
/// Supports both current flat single-file `path` arguments and legacy `paths` / `operations`
/// shapes so policy checks stay accurate across historical tool payloads.
/// Returning `(".")` for omitted optional `path` (`list_dir`, `glob_search`, `grep_search`)
/// ensures Step 2 still verifies `workspace_dir` is inside `allowed_directories`.
#[must_use]
pub fn extract_fs_tool_targets(tool_name: &str, input: &Value) -> (Vec<String>, bool) {
    match tool_name {
        "read_file" | "read_files" => {
            if let Some(single) = input.get("path").and_then(Value::as_str) {
                let cleaned = strip_read_range_suffix(single);
                if !cleaned.is_empty() {
                    return (vec![cleaned.to_string()], false);
                }
            }
            let paths = input
                .get("paths")
                .and_then(coerce_json_array_lenient)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(|s| strip_read_range_suffix(s).to_string())
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            (paths, false)
        }
        "view_media" => {
            if let Some(single) = input
                .get("path")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                return (vec![single.to_string()], false);
            }
            let paths = input
                .get("paths")
                .and_then(coerce_json_array_lenient)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            (paths, false)
        }
        "list_dir" | "glob_search" => {
            let single = input
                .get("path")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(".");
            (vec![single.to_string()], true)
        }
        "grep_search" => {
            if let Some(single) = input
                .get("path")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                return (vec![single.to_string()], true);
            }
            let paths = input
                .get("paths")
                .and_then(coerce_json_array_lenient)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                })
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| vec![".".to_string()]);
            (paths, true)
        }
        "write_file" | "edit_file" => {
            if let Some(single) = input
                .get("path")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                return (vec![single.to_string()], false);
            }
            let paths = input
                .get("operations")
                .and_then(coerce_json_array_lenient)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|op| op.get("path").and_then(Value::as_str))
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            (paths, false)
        }
        _ => (Vec::new(), false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::bootstrap_operon_dir;
    use serde_json::json;
    use uuid::Uuid;

    struct TempGuard(PathBuf);
    impl TempGuard {
        fn new(label: &str) -> Self {
            let p = std::env::temp_dir().join(format!("operon-pg-{label}-{}", Uuid::new_v4()));
            fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for TempGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn resolves_allowed_and_oob_paths_while_isolating_memory_and_skipping_foreign_os() {
        let dir = TempGuard::new("boundary");
        let paths = OperonPaths::from_root(dir.0.join("dot-operon"));
        bootstrap_operon_dir(&paths).unwrap();

        let outside = dir.0.join("external-repo");
        fs::create_dir_all(&outside).unwrap();

        let allowed_list = vec![
            "~/.operon/workspace".to_string(),
            "/Users/foreign/project".to_string(), // Foreign on Windows
            r"Z:\Foreign\Drive".to_string(),      // Foreign on POSIX
        ];

        // 1. Workspace file (even non-existent new file) is Allowed.
        let ws_new = resolve_fs_target_path(&paths, Some("~/.operon/workspace"), "sub/new.rs")
            .expect("resolve ws file");
        let status_ws = check_fs_path_boundary(&paths, &ws_new, &allowed_list, false).unwrap();
        assert_eq!(status_ws, PathBoundaryStatus::Allowed);

        // 2. Traversal escaping workspace into ~/.operon/memory/ is MemoryIsolated.
        let mem_escape =
            resolve_fs_target_path(&paths, Some("~/.operon/workspace"), "../memory/SOUL.md")
                .expect("resolve memory escape");
        let status_mem = check_fs_path_boundary(&paths, &mem_escape, &allowed_list, false).unwrap();
        assert!(matches!(
            status_mem,
            PathBoundaryStatus::MemoryIsolated { .. }
        ));

        // 3. External folder triggers OutOfBounds with suggested root.
        let ext_file =
            resolve_fs_target_path(&paths, Some(&outside.to_string_lossy()), "README.md")
                .expect("resolve external");
        let status_ext = check_fs_path_boundary(&paths, &ext_file, &allowed_list, false).unwrap();
        match status_ext {
            PathBoundaryStatus::OutOfBounds { suggested_root, .. } => {
                assert_eq!(
                    suggested_root,
                    strip_windows_verbatim_prefix(fs::canonicalize(&outside).unwrap())
                );
            }
            other => panic!("expected OutOfBounds, got {other:?}"),
        }
    }

    #[test]
    fn extracts_read_files_paths_without_corrupting_literal_hashes_or_windows_drives() {
        assert_eq!(strip_read_range_suffix("src/lib.rs#1-25"), "src/lib.rs");
        assert_eq!(strip_read_range_suffix("src/lib.rs#L10-EOF"), "src/lib.rs");
        assert_eq!(strip_read_range_suffix("notes#1.md"), "notes#1.md");
        assert_eq!(
            strip_read_range_suffix(r"C:\Operon\a.txt"),
            r"C:\Operon\a.txt"
        );
        assert_eq!(
            strip_read_range_suffix(r"C:\Operon\a.txt:5-10"),
            r"C:\Operon\a.txt"
        );

        let (single_read, sr_dir) = extract_fs_tool_targets(
            "read_file",
            &json!({ "path": "src/main.rs", "start_line": 1, "end_line": 50 }),
        );
        assert!(!sr_dir);
        assert_eq!(single_read, vec!["src/main.rs"]);

        let (targets, is_dir) = extract_fs_tool_targets(
            "read_files",
            &json!({ "paths": ["src/main.rs#1-50", "Cargo.toml"] }),
        );
        assert!(!is_dir);
        assert_eq!(targets, vec!["src/main.rs", "Cargo.toml"]);

        let (ls_targets, ls_dir) = extract_fs_tool_targets("list_dir", &json!({}));
        assert!(ls_dir);
        assert_eq!(ls_targets, vec!["."]);

        let (edit_single, es_dir) = extract_fs_tool_targets(
            "edit_file",
            &json!({ "path": "../secret.txt", "edits": [] }),
        );
        assert!(!es_dir);
        assert_eq!(edit_single, vec!["../secret.txt"]);

        let (oob_targets, is_write_dir) = extract_fs_tool_targets(
            "edit_file",
            &json!({ "operations": "[{\"path\": \"../secret.txt\", \"edits\": []}]" }),
        );
        assert!(!is_write_dir);
        assert_eq!(oob_targets, vec!["../secret.txt"]);
    }

    #[test]
    fn strip_windows_verbatim_prefix_handles_drive_and_unc_paths() {
        assert_eq!(strip_verbatim_str(r"\\?\D:\Nexus"), r"D:\Nexus");
        assert_eq!(
            strip_verbatim_str(r"\\?\UNC\fileserver\share\repo"),
            r"\\fileserver\share\repo"
        );
        assert_eq!(strip_verbatim_str(r"D:\Nexus"), r"D:\Nexus");
        assert_eq!(strip_verbatim_str("/Users/alex/src"), "/Users/alex/src");
        assert_eq!(
            strip_windows_verbatim_prefix(PathBuf::from(r"\\?\D:\Nexus")),
            PathBuf::from(r"D:\Nexus")
        );
    }
}
