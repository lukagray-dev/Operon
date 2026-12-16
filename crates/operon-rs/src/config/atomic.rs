//! Crash-safe atomic file writer and per-path async mutex lock registry.
//!
//! What this file does:
//! - Implements write-to-`.tmp-<uuid>` -> `sync_all()` -> `std::fs::rename` so concurrent readers
//!   (Desktop, VS Code, Chrome) never observe torn or half-written JSON/Markdown files.
//! - Maintains an in-process per-path `tokio::sync::Mutex` so concurrent subagents/cron/RPC
//!   tasks never clobber updates to the same file.
//!
//! How it connects:
//! - Called by `config::loader::persistence`, `config::loader::bootstrap`, `session::store`,
//!   `sync::drive`, and `tools::fs::{write_file, edit_file}`.

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex};

use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::sync::Mutex as AsyncMutex;
use uuid::Uuid;

use crate::error::{OperonError, Result};

/// Registry of per-path `tokio::sync::Mutex` locks preventing concurrent in-process clobbering.
#[derive(Debug, Default)]
pub struct PathLockRegistry {
    locks: StdMutex<HashMap<PathBuf, Arc<AsyncMutex<()>>>>,
}

impl PathLockRegistry {
    /// Creates an empty per-path lock registry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the async mutex protecting `path`.
    ///
    /// Normalizes the path via `canonicalize` when it already exists (or canonicalizes its
    /// existing parent directory + filename) so symlinked or non-canonical spellings share
    /// the exact same lock.
    pub fn lock_for(&self, path: &Path) -> Arc<AsyncMutex<()>> {
        let key = normalize_lock_key(path);
        let mut guard = self
            .locks
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        Arc::clone(
            guard
                .entry(key)
                .or_insert_with(|| Arc::new(AsyncMutex::new(()))),
        )
    }
}

fn normalize_lock_key(path: &Path) -> PathBuf {
    if let Ok(canon) = fs::canonicalize(path) {
        return crate::policy::strip_windows_verbatim_prefix(canon);
    }
    if let (Some(parent), Some(name)) = (path.parent(), path.file_name())
        && let Ok(canon_parent) = fs::canonicalize(parent)
    {
        return crate::policy::strip_windows_verbatim_prefix(canon_parent).join(name);
    }
    crate::policy::strip_windows_verbatim_prefix(path.to_path_buf())
}

/// Atomically writes `bytes` to `target` using `.tmp-<uuid>` -> `sync_all()` -> `rename`.
///
/// Creates missing parent directories automatically and cleans up the temporary file if
/// writing, flushing, or renaming fails.
pub fn atomic_write_bytes(target: &Path, bytes: &[u8]) -> Result<()> {
    atomic_write_with_permissions(target, bytes, None)
}

/// Replacing a workspace file should retain its permissions, including executable bits.
pub(crate) fn atomic_write_with_permissions(
    target: &Path,
    bytes: &[u8],
    permissions: Option<fs::Permissions>,
) -> Result<()> {
    let parent = target.parent().ok_or_else(|| {
        OperonError::Validation(format!(
            "cannot atomically write path without parent directory: '{}'",
            target.display()
        ))
    })?;

    if !parent.as_os_str().is_empty() {
        fs::create_dir_all(parent).map_err(|e| OperonError::io(parent, e))?;
    }

    let file_name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("operon");
    let tmp_path = parent.join(format!(".{file_name}.tmp-{}", Uuid::new_v4()));

    let write_res = (|| -> Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)
            .map_err(|e| OperonError::io(&tmp_path, e))?;

        file.write_all(bytes)
            .map_err(|e| OperonError::io(&tmp_path, e))?;
        if let Some(permissions) = permissions {
            file.set_permissions(permissions)
                .map_err(|e| OperonError::io(&tmp_path, e))?;
        }
        file.sync_all().map_err(|e| OperonError::io(&tmp_path, e))?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    if let Err(err) = fs::rename(&tmp_path, target) {
        let _ = fs::remove_file(&tmp_path);
        return Err(OperonError::io(target, err));
    }

    Ok(())
}

/// Atomically writes a UTF-8 string to `target`.
pub fn atomic_write_str(target: &Path, content: &str) -> Result<()> {
    atomic_write_bytes(target, content.as_bytes())
}

/// Serializes `value` as pretty comment-free JSON (with trailing newline) and writes it atomically.
pub fn atomic_write_json<T: Serialize>(target: &Path, value: &T) -> Result<()> {
    let mut bytes = serde_json::to_vec_pretty(value)
        .map_err(|e| OperonError::json(target.display().to_string(), e))?;
    bytes.push(b'\n');
    atomic_write_bytes(target, &bytes)
}

/// Acquires the per-path async lock and writes `bytes` atomically on a blocking thread.
pub async fn write_bytes_locked(
    registry: &PathLockRegistry,
    target: &Path,
    bytes: Vec<u8>,
) -> Result<()> {
    let mutex = registry.lock_for(target);
    let _guard = mutex.lock().await;
    write_bytes_under_guard(target, bytes).await
}

/// Callers performing a read-modify-write already own the path lock and must
/// keep it across the read, atomic rename and history capture.
pub(crate) async fn write_bytes_under_guard(target: &Path, bytes: Vec<u8>) -> Result<()> {
    let path_owned = target.to_path_buf();
    tokio::task::spawn_blocking(move || atomic_write_bytes(&path_owned, &bytes))
        .await
        .map_err(|e| OperonError::Session(format!("blocking write task failed: {e}")))?
}

/// Acquires the per-path async lock and writes pretty JSON atomically on a blocking thread.
pub async fn write_json_locked<T: Serialize>(
    registry: &PathLockRegistry,
    target: &Path,
    value: &T,
) -> Result<()> {
    let mut bytes = serde_json::to_vec_pretty(value)
        .map_err(|e| OperonError::json(target.display().to_string(), e))?;
    bytes.push(b'\n');
    write_bytes_locked(registry, target, bytes).await
}

/// Acquires the per-path async lock and reads + parses a JSON file on a blocking thread.
pub async fn read_json_locked<T: DeserializeOwned + Send + 'static>(
    registry: &PathLockRegistry,
    target: &Path,
) -> Result<T> {
    let mutex = registry.lock_for(target);
    let _guard = mutex.lock().await;
    let path_owned = target.to_path_buf();
    tokio::task::spawn_blocking(move || read_json_sync(&path_owned))
        .await
        .map_err(|e| OperonError::Session(format!("blocking read task failed: {e}")))?
}

/// Synchronously reads and parses a JSON file into `T`.
pub fn read_json_sync<T: DeserializeOwned>(target: &Path) -> Result<T> {
    let bytes = fs::read(target).map_err(|e| OperonError::io(target, e))?;
    serde_json::from_slice(&bytes).map_err(|e| OperonError::json(target.display().to_string(), e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    struct TempDirGuard(PathBuf);
    impl TempDirGuard {
        fn new(label: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("operon-atomic-{label}-{}", Uuid::new_v4()));
            fs::create_dir_all(&dir).expect("create temp dir");
            Self(dir)
        }
    }
    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
    struct DummyPayload {
        version: u32,
        counter: usize,
    }

    #[test]
    fn atomic_write_json_creates_clean_file_and_leaves_no_temp_artifacts() {
        let dir = TempDirGuard::new("clean");
        let target = dir.0.join("nested").join("config.json");

        atomic_write_json(
            &target,
            &DummyPayload {
                version: 1,
                counter: 42,
            },
        )
        .expect("atomic write");

        let parsed: DummyPayload = read_json_sync(&target).expect("read back");
        assert_eq!(parsed.counter, 42);

        let entries: Vec<_> = fs::read_dir(target.parent().expect("parent"))
            .expect("read_dir")
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries, vec!["config.json".to_string()]);
    }

    #[tokio::test]
    async fn concurrent_locked_writes_never_corrupt_or_leave_temp_files() {
        let dir = TempDirGuard::new("concurrent");
        let target = Arc::new(dir.0.join("shared.json"));
        let registry = Arc::new(PathLockRegistry::new());

        let mut handles = Vec::new();
        for i in 0..16 {
            let reg = Arc::clone(&registry);
            let path = Arc::clone(&target);
            handles.push(tokio::spawn(async move {
                write_json_locked(
                    &reg,
                    &path,
                    &DummyPayload {
                        version: 1,
                        counter: i,
                    },
                )
                .await
                .expect("locked write succeeds");
            }));
        }

        for h in handles {
            h.await.expect("task joined");
        }

        let final_val: DummyPayload = read_json_locked(&registry, &target)
            .await
            .expect("final JSON must be valid and uncorrupted");
        assert_eq!(final_val.version, 1);
        assert!(final_val.counter < 16);

        let leftover_tmps = fs::read_dir(&dir.0)
            .expect("read_dir")
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp-"))
            .count();
        assert_eq!(leftover_tmps, 0);
    }
}
