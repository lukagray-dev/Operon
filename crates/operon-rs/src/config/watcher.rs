//! Filesystem watcher (`notify`) with 150ms trailing-edge debounce over `~/.operon/`.
//!
//! What this file does:
//! - Watches `index.json` (root non-recursively), `config/`, `memory/`, and `sessions/`
//!   so edits made by Desktop, VS Code, or Chrome propagate immediately to all open UIs.
//! - Ignores `workspace/**` and `.tmp-*` atomic write temporary files.
//! - Debounces burst changes over a `150ms` window before emitting `StorageChangedEvent`.
//!
//! How it connects:
//! - Emits `StorageChangedEvent` through `tokio::sync::mpsc` to `operon-bridge`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use tokio::sync::{mpsc, oneshot};

use crate::error::{OperonError, Result};
use crate::events::{StorageChangedEvent, StorageScope};

use super::paths::OperonPaths;

/// Default debounce window specified in `docs/STORAGE-WORKSPACE-AND-MEMORY.md`.
pub const WATCHER_DEBOUNCE_MS: u64 = 150;

/// Active `~/.operon/` filesystem watcher handle. Dropping stops the background debounce task.
#[derive(Debug)]
pub struct OperonWatcher {
    _watcher: RecommendedWatcher,
    shutdown_tx: Option<oneshot::Sender<()>>,
}

impl Drop for OperonWatcher {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
}

impl OperonWatcher {
    /// Starts watching `~/.operon/` with the default `150ms` debounce window.
    pub fn spawn(
        paths: &OperonPaths,
        event_tx: mpsc::Sender<StorageChangedEvent>,
    ) -> Result<Self> {
        Self::spawn_with_debounce(
            paths,
            Duration::from_millis(WATCHER_DEBOUNCE_MS),
            event_tx,
        )
    }

    /// Starts watching `~/.operon/` with a custom debounce duration (useful in deterministic tests).
    pub fn spawn_with_debounce(
        paths: &OperonPaths,
        debounce: Duration,
        event_tx: mpsc::Sender<StorageChangedEvent>,
    ) -> Result<Self> {
        let (raw_tx, mut raw_rx) = mpsc::unbounded_channel::<PathBuf>();
        let index_path = paths.index_json();
        let config_dir = paths.config_dir();
        let memory_dir = paths.memory_dir();
        let sessions_dir = paths.sessions_dir();

        let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
            let Ok(ev) = res else {
                return;
            };
            if ev.kind.is_access() {
                return;
            }
            for path in ev.paths {
                if !is_ignored_temp_artifact(&path) {
                    let _ = raw_tx.send(path);
                }
            }
        })
        .map_err(|e| OperonError::Watcher(format!("failed to initialize watcher: {e}")))?;

        // Watch root non-recursively for `index.json` so `workspace/**` never floods events.
        if paths.root().exists() {
            watcher
                .watch(paths.root(), RecursiveMode::NonRecursive)
                .map_err(|e| {
                    OperonError::Watcher(format!("failed to watch '{}': {e}", paths.root().display()))
                })?;
        }

        for dir in [&config_dir, &memory_dir, &sessions_dir] {
            if dir.exists() {
                watcher
                    .watch(dir, RecursiveMode::Recursive)
                    .map_err(|e| {
                        OperonError::Watcher(format!("failed to watch '{}': {e}", dir.display()))
                    })?;
            }
        }

        let paths_clone = paths.clone();
        let (shutdown_tx, mut shutdown_rx) = oneshot::channel::<()>();

        tokio::spawn(async move {
            let mut pending_paths: BTreeSet<PathBuf> = BTreeSet::new();
            let sleep = tokio::time::sleep(debounce);
            tokio::pin!(sleep);
            let mut timer_active = false;

            loop {
                tokio::select! {
                    _ = &mut shutdown_rx => {
                        break;
                    }
                    maybe_path = raw_rx.recv() => {
                        match maybe_path {
                            Some(path) => {
                                if classify_path(&paths_clone, &index_path, &path).is_some() {
                                    pending_paths.insert(path);
                                    sleep.as_mut().reset(tokio::time::Instant::now() + debounce);
                                    timer_active = true;
                                }
                            }
                            None => break,
                        }
                    }
                    () = &mut sleep, if timer_active => {
                        timer_active = false;
                        if !pending_paths.is_empty() {
                            let batch = std::mem::take(&mut pending_paths);
                            if let Some(ev) = build_storage_event(&paths_clone, &index_path, batch)
                                && event_tx.send(ev).await.is_err()
                            {
                                break;
                            }
                        }
                    }
                }
            }
        });

        Ok(Self {
            _watcher: watcher,
            shutdown_tx: Some(shutdown_tx),
        })
    }
}

fn is_ignored_temp_artifact(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|name| name.contains(".tmp-") || name.contains(".conflict-"))
}

fn classify_path(
    paths: &OperonPaths,
    index_path: &Path,
    candidate: &Path,
) -> Option<StorageScope> {
    if candidate == index_path || candidate.file_name() == index_path.file_name() && candidate.parent() == Some(paths.root()) {
        return Some(StorageScope::Index);
    }
    if candidate.starts_with(paths.config_dir()) {
        return Some(StorageScope::Config);
    }
    if candidate.starts_with(paths.memory_dir()) {
        return Some(StorageScope::Memory);
    }
    if candidate.starts_with(paths.sessions_dir()) {
        return Some(StorageScope::Session);
    }
    None
}

fn build_storage_event(
    paths: &OperonPaths,
    index_path: &Path,
    batch: BTreeSet<PathBuf>,
) -> Option<StorageChangedEvent> {
    let mut display_paths = Vec::with_capacity(batch.len());
    let mut scopes = BTreeSet::new();

    for path in batch {
        if let Some(scope) = classify_path(paths, index_path, &path) {
            scopes.insert(scope);
            display_paths.push(paths.to_portable_display(&path));
        }
    }

    if scopes.is_empty() {
        return None;
    }

    Some(StorageChangedEvent {
        paths: display_paths,
        scopes: scopes.into_iter().collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::atomic::atomic_write_str;
    use crate::config::loader::bootstrap_operon_dir;
    use std::fs;
    use uuid::Uuid;

    struct TempRoot(PathBuf);
    impl TempRoot {
        fn new(label: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("operon-watch-{label}-{}", Uuid::new_v4()));
            Self(dir)
        }
    }
    impl Drop for TempRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn classify_path_and_temp_filter_cover_all_scopes() {
        let paths = OperonPaths::from_root("/tmp/operon-w");
        let index = paths.index_json();

        assert_eq!(
            classify_path(&paths, &index, &paths.index_json()),
            Some(StorageScope::Index)
        );
        assert_eq!(
            classify_path(&paths, &index, &paths.app_config_json()),
            Some(StorageScope::Config)
        );
        assert_eq!(
            classify_path(&paths, &index, &paths.soul_md()),
            Some(StorageScope::Memory)
        );
        assert_eq!(
            classify_path(
                &paths,
                &index,
                &paths.work_sessions_dir().join("wrk_1/wrk_1.json")
            ),
            Some(StorageScope::Session)
        );
        // Workspace edits must never trigger storage.changed.
        assert_eq!(
            classify_path(&paths, &index, &paths.workspace_dir().join("main.rs")),
            None
        );
        assert!(is_ignored_temp_artifact(Path::new(
            "/tmp/operon-w/config/.config.json.tmp-1234"
        )));
        assert!(is_ignored_temp_artifact(Path::new(
            "/tmp/operon-w/memory/topic.md.conflict-1700000000"
        )));
    }

    #[tokio::test]
    async fn watcher_debounces_burst_edits_into_scoped_event() {
        let tmp = TempRoot::new("debounce");
        let paths = OperonPaths::from_root(&tmp.0);
        bootstrap_operon_dir(&paths).expect("bootstrap");

        let (tx, mut rx) = mpsc::channel(16);
        let _watcher = OperonWatcher::spawn_with_debounce(&paths, Duration::from_millis(80), tx)
            .expect("spawn watcher");

        // Allow OS watcher thread to finish registering before writing files.
        tokio::time::sleep(Duration::from_millis(80)).await;

        atomic_write_str(&paths.memory_dir().join("topic.md"), "# Note\n")
            .expect("write memory file");
        atomic_write_str(&paths.workspace_dir().join("ignored.txt"), "local only")
            .expect("write workspace file");

        let mut saw_memory = false;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
        while tokio::time::Instant::now() < deadline {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            let Ok(Some(ev)) = tokio::time::timeout(remaining, rx.recv()).await else {
                break;
            };
            assert!(!ev.paths.iter().any(|p| p.contains("workspace/")));
            assert!(!ev.paths.iter().any(|p| p.contains(".tmp-")));
            if ev.scopes.contains(&StorageScope::Memory) {
                saw_memory = true;
                break;
            }
        }
        assert!(saw_memory, "expected StorageScope::Memory watcher event");
    }
}
