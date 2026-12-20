//! Memory root resolver (`~/.operon/memory/`), `..` path-traversal prevention,
//! `SOUL.md`/`MEMORY.md` delete protection, and atomic Markdown CRUD helpers.
//!
//! What this file does:
//! - Strictly scopes all persistent memory reads/writes/deletes to `~/.operon/memory/`.
//! - Rejects `..`, path separators, hidden dotfiles, and non-`.md` filenames.
//! - Prevents deletion of protected core files (`SOUL.md`, `MEMORY.md`) via
//!   `OperonError::ProtectedFile` (mapped to JSON-RPC `-32001`).
//!
//! How it connects:
//! - Used directly by `operon-bridge` (`settings.memory_*` handlers) in Phase 2 and
//!   reused by all 6 `tools::memory::memory_*` agent tools in Phase 5.

use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};

use crate::config::atomic::{PathLockRegistry, write_bytes_locked};
use crate::config::paths::OperonPaths;
use crate::error::{OperonError, Result};

/// Protected core memory filenames that can be edited but never deleted.
pub const PROTECTED_MEMORY_FILES: &[&str] = &["SOUL.md", "MEMORY.md"];

/// Metadata entry for a persistent Markdown file under `~/.operon/memory/`.
///
/// Matches `MemoryFileEntry` in `apps/ui/src/ts/shared/types.ts` 1:1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryFileEntry {
    /// Filename relative to `~/.operon/memory/` (e.g., `"SOUL.md"`).
    pub filename: String,
    /// File size in UTF-8 bytes.
    pub size_bytes: u64,
    /// ISO-8601 UTC last-modified timestamp.
    pub updated_at: String,
    /// Whether this file is a protected core file (`SOUL.md` or `MEMORY.md`).
    pub protected: bool,
}

/// File payload returned by `settings.memory_read`.
///
/// Matches `MemoryFileContent` in `apps/ui/src/ts/shared/types.ts` 1:1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryFileContent {
    /// Filename relative to `~/.operon/memory/`.
    pub filename: String,
    /// Full UTF-8 Markdown content.
    pub content: String,
    /// Whether this file is protected from deletion.
    pub protected: bool,
}

/// Returns `true` if `filename` refers to a protected core memory file (`SOUL.md` or `MEMORY.md`).
#[must_use]
pub fn is_protected_memory_file(filename: &str) -> bool {
    let trimmed = filename.trim();
    PROTECTED_MEMORY_FILES
        .iter()
        .any(|p| trimmed.eq_ignore_ascii_case(p))
}

/// Validates and normalizes a memory filename, rejecting traversal, subdirectories,
/// hidden dotfiles, and non-`.md` files.
pub fn validate_memory_filename(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.contains("..")
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains('\0')
        || trimmed.starts_with('.')
    {
        return Err(OperonError::Validation(format!(
            "invalid memory filename '{raw}': must be a flat .md filename inside memory/"
        )));
    }

    if !trimmed.to_ascii_lowercase().ends_with(".md") || trimmed.len() <= 3 {
        return Err(OperonError::Validation(format!(
            "invalid memory filename '{raw}': filename must end with .md"
        )));
    }

    Ok(trimmed.to_string())
}

/// Canonicalizes `~/.operon/memory/` and resolves `filename` inside it, guaranteeing
/// the target never escapes `memory_root`.
pub fn resolve_memory_path(paths: &OperonPaths, filename: &str) -> Result<PathBuf> {
    let valid_name = validate_memory_filename(filename)?;
    let memory_dir = paths.memory_dir();
    fs::create_dir_all(&memory_dir).map_err(|e| OperonError::io(&memory_dir, e))?;

    let canon_root = fs::canonicalize(&memory_dir)
        .map(crate::policy::strip_windows_verbatim_prefix)
        .map_err(|e| OperonError::io(&memory_dir, e))?;
    let candidate = canon_root.join(&valid_name);

    // If the target already exists, canonicalize it too so symlinks cannot escape `memory_root`.
    if candidate.exists() {
        let canon_target = fs::canonicalize(&candidate)
            .map(crate::policy::strip_windows_verbatim_prefix)
            .map_err(|e| OperonError::io(&candidate, e))?;
        if !canon_target.starts_with(&canon_root) {
            return Err(OperonError::PathOutsideRoot {
                path: canon_target.display().to_string(),
                root: canon_root.display().to_string(),
            });
        }
        return Ok(canon_target);
    }

    Ok(candidate)
}

/// Lists all Markdown files under `~/.operon/memory/`, sorting protected core files first
/// and remaining topic files alphabetically.
pub async fn list_memory_files(paths: &OperonPaths) -> Result<Vec<MemoryFileEntry>> {
    let memory_dir = paths.memory_dir();
    tokio::task::spawn_blocking(move || list_memory_files_sync(&memory_dir))
        .await
        .map_err(|e| OperonError::Session(format!("blocking memory list failed: {e}")))?
}

fn list_memory_files_sync(memory_dir: &Path) -> Result<Vec<MemoryFileEntry>> {
    if !memory_dir.exists() {
        return Ok(Vec::new());
    }

    let mut entries = Vec::new();
    let read_dir = fs::read_dir(memory_dir).map_err(|e| OperonError::io(memory_dir, e))?;

    for item in read_dir {
        let entry = item.map_err(|e| OperonError::io(memory_dir, e))?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(filename) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !filename.to_ascii_lowercase().ends_with(".md") || filename.starts_with('.') {
            continue;
        }

        let meta = entry.metadata().map_err(|e| OperonError::io(&path, e))?;
        entries.push(MemoryFileEntry {
            filename: filename.to_string(),
            size_bytes: meta.len(),
            updated_at: format_modified_iso(meta.modified().ok()),
            protected: is_protected_memory_file(filename),
        });
    }

    entries.sort_by(|a, b| {
        b.protected
            .cmp(&a.protected)
            .then_with(|| a.filename.cmp(&b.filename))
    });
    Ok(entries)
}

/// Reads a single Markdown memory file safely from `~/.operon/memory/`.
pub async fn read_memory_file(
    paths: &OperonPaths,
    locks: &PathLockRegistry,
    filename: &str,
) -> Result<MemoryFileContent> {
    let valid_name = validate_memory_filename(filename)?;
    let target = resolve_memory_path(paths, &valid_name)?;
    let lock = locks.lock_for(&target);
    let _guard = lock.lock().await;

    let path_owned = target.clone();
    tokio::task::spawn_blocking(move || {
        if !path_owned.exists() {
            return Err(OperonError::NotFound(format!(
                "memory file not found: {valid_name}"
            )));
        }
        let content =
            fs::read_to_string(&path_owned).map_err(|e| OperonError::io(&path_owned, e))?;
        let protected = is_protected_memory_file(&valid_name);
        Ok(MemoryFileContent {
            filename: valid_name,
            content,
            protected,
        })
    })
    .await
    .map_err(|e| OperonError::Session(format!("blocking memory read failed: {e}")))?
}

/// Atomically writes or overwrites a Markdown memory file inside `~/.operon/memory/`.
pub async fn write_memory_file(
    paths: &OperonPaths,
    locks: &PathLockRegistry,
    filename: &str,
    content: String,
) -> Result<MemoryFileEntry> {
    let valid_name = validate_memory_filename(filename)?;
    let target = resolve_memory_path(paths, &valid_name)?;
    let bytes = content.into_bytes();
    let size_bytes = bytes.len() as u64;

    write_bytes_locked(locks, &target, bytes).await?;

    let path_owned = target.clone();
    let updated_at = tokio::task::spawn_blocking(move || {
        fs::metadata(&path_owned)
            .ok()
            .and_then(|m| m.modified().ok())
    })
    .await
    .ok()
    .flatten();

    Ok(MemoryFileEntry {
        filename: valid_name.clone(),
        size_bytes,
        updated_at: format_modified_iso(updated_at),
        protected: is_protected_memory_file(&valid_name),
    })
}

/// Atomically appends `content` to a Markdown memory file inside `~/.operon/memory/`
/// (creating it if absent) while holding the per-path lock across read + write.
///
/// Inserts a separating `\n` when existing content is non-empty and does not end with `\n`.
/// Returns `(entry, added_lines, total_lines)`.
pub async fn append_memory_file(
    paths: &OperonPaths,
    locks: &PathLockRegistry,
    filename: &str,
    content: &str,
) -> Result<(MemoryFileEntry, usize, usize)> {
    let valid_name = validate_memory_filename(filename)?;
    let target = resolve_memory_path(paths, &valid_name)?;
    let lock = locks.lock_for(&target);
    let _guard = lock.lock().await;

    let added_lines = content.lines().count();
    let addition = content.to_string();
    let path_owned = target.clone();
    let (size_bytes, total_lines, updated_at) = tokio::task::spawn_blocking(move || {
        let mut next_content = if path_owned.exists() {
            let mut existing =
                fs::read_to_string(&path_owned).map_err(|e| OperonError::io(&path_owned, e))?;
            if !existing.is_empty()
                && !existing.ends_with('\n')
                && !addition.is_empty()
                && !addition.starts_with('\n')
            {
                existing.push('\n');
            }
            existing.push_str(&addition);
            existing
        } else {
            addition
        };
        let total_lines = next_content.lines().count();
        let bytes = std::mem::take(&mut next_content).into_bytes();
        let size_bytes = bytes.len() as u64;
        crate::config::atomic::atomic_write_bytes(&path_owned, &bytes)?;
        let updated_at = fs::metadata(&path_owned)
            .ok()
            .and_then(|m| m.modified().ok());
        Ok::<_, OperonError>((size_bytes, total_lines, updated_at))
    })
    .await
    .map_err(|e| OperonError::Session(format!("blocking memory append failed: {e}")))??;

    Ok((
        MemoryFileEntry {
            filename: valid_name.clone(),
            size_bytes,
            updated_at: format_modified_iso(updated_at),
            protected: is_protected_memory_file(&valid_name),
        },
        added_lines,
        total_lines,
    ))
}

/// Deletes a non-protected `<topic>.md` memory file from `~/.operon/memory/`.
///
/// Rejects deleting `SOUL.md` or `MEMORY.md` with [`OperonError::ProtectedFile`].
pub async fn delete_memory_file(
    paths: &OperonPaths,
    locks: &PathLockRegistry,
    filename: &str,
) -> Result<()> {
    let valid_name = validate_memory_filename(filename)?;
    if is_protected_memory_file(&valid_name) {
        return Err(OperonError::ProtectedFile(format!(
            "{valid_name} is protected and cannot be deleted"
        )));
    }

    let target = resolve_memory_path(paths, &valid_name)?;
    let lock = locks.lock_for(&target);
    let _guard = lock.lock().await;

    tokio::task::spawn_blocking(move || {
        if !target.exists() {
            return Err(OperonError::NotFound(format!(
                "memory file not found: {valid_name}"
            )));
        }
        fs::remove_file(&target).map_err(|e| OperonError::io(&target, e))
    })
    .await
    .map_err(|e| OperonError::Session(format!("blocking memory delete failed: {e}")))?
}

fn format_modified_iso(modified: Option<std::time::SystemTime>) -> String {
    let dt: DateTime<Utc> = modified.map(DateTime::<Utc>::from).unwrap_or_else(Utc::now);
    dt.to_rfc3339_opts(SecondsFormat::Secs, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::loader::bootstrap_operon_dir;
    use uuid::Uuid;

    struct TempMem {
        dir: PathBuf,
        paths: OperonPaths,
        locks: PathLockRegistry,
    }
    impl TempMem {
        fn new(label: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("operon-mem-{label}-{}", Uuid::new_v4()));
            let paths = OperonPaths::from_root(&dir);
            bootstrap_operon_dir(&paths).expect("bootstrap");
            Self {
                dir,
                paths,
                locks: PathLockRegistry::new(),
            }
        }
    }
    impl Drop for TempMem {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn filename_validation_blocks_traversal_and_non_markdown() {
        assert!(validate_memory_filename("../secret.md").is_err());
        assert!(validate_memory_filename("sub/note.md").is_err());
        assert!(validate_memory_filename(r"sub\note.md").is_err());
        assert!(validate_memory_filename(".hidden.md").is_err());
        assert!(validate_memory_filename("notes.txt").is_err());
        assert!(validate_memory_filename(".md").is_err());
        assert_eq!(
            validate_memory_filename("  rust-notes.md ").expect("valid"),
            "rust-notes.md"
        );
    }

    #[tokio::test]
    async fn memory_crud_protects_core_files_and_manages_topics() {
        let ctx = TempMem::new("crud");

        // Initial bootstrap seeded SOUL.md & MEMORY.md.
        let initial = list_memory_files(&ctx.paths).await.expect("list");
        assert_eq!(initial.len(), 2);
        assert!(initial.iter().all(|f| f.protected));

        // Write a topic file and confirm protected files sort first.
        let created = write_memory_file(
            &ctx.paths,
            &ctx.locks,
            "a-topic.md",
            "# Topic\nHello".to_string(),
        )
        .await
        .expect("write topic");
        assert!(!created.protected);
        assert_eq!(created.size_bytes, 13);

        let listed = list_memory_files(&ctx.paths)
            .await
            .expect("list after write");
        assert_eq!(listed.len(), 3);
        assert!(listed[0].protected);
        assert!(listed[1].protected);
        assert_eq!(listed[2].filename, "a-topic.md");

        let read_back = read_memory_file(&ctx.paths, &ctx.locks, "a-topic.md")
            .await
            .expect("read topic");
        assert_eq!(read_back.content, "# Topic\nHello");

        // Appending under lock creates separating newline when missing.
        let (appended, added, total) =
            append_memory_file(&ctx.paths, &ctx.locks, "a-topic.md", "World")
                .await
                .expect("append topic");
        assert_eq!(added, 1);
        assert_eq!(total, 3);
        assert!(!appended.protected);
        let after_append = read_memory_file(&ctx.paths, &ctx.locks, "a-topic.md")
            .await
            .expect("read after append");
        assert_eq!(after_append.content, "# Topic\nHello\nWorld");

        // Deleting SOUL.md or MEMORY.md must fail with ProtectedFile (-32001).
        let err = delete_memory_file(&ctx.paths, &ctx.locks, "SOUL.md")
            .await
            .unwrap_err();
        assert_eq!(err.rpc_code(), -32001);

        // Deleting topic file succeeds.
        delete_memory_file(&ctx.paths, &ctx.locks, "a-topic.md")
            .await
            .expect("delete topic");
        let final_list = list_memory_files(&ctx.paths)
            .await
            .expect("list after delete");
        assert_eq!(final_list.len(), 2);
    }
}
