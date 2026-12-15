//! `OperonPaths` resolver for `~/.operon/` across Desktop (Windows/macOS/Linux) and Mobile.
//!
//! What this file does:
//! - Resolves the root data directory (`OPERON_HOME` override, `dirs::home_dir().join(".operon")`,
//!   or mobile app-private directory via `from_root`), plus `index.json`, `config/*.json`,
//!   `memory/`, `workspace/`, and `sessions/{research|work|connectors}/`.
//! - Handles `~` tilde expansion cleanly across Windows and POSIX hosts.
//! - Identifies foreign-OS path formats (`D:\...` on Unix or `/Users/...` on Windows) so
//!   cross-device synced `allowed_directories` can be skipped safely at runtime without
//!   ever deleting them from `permissions.json`.
//!
//! How it connects:
//! - Passed into `config::loader`, `config::watcher`, `session::store`,
//!   `tools::memory::guard`, and `policy::path_guard`.

use std::path::{Path, PathBuf};

use crate::error::{OperonError, Result};

use super::schema::index::SessionMode;

/// Environment variable allowing tests and custom hosts to override `~/.operon/`.
pub const OPERON_HOME_ENV: &str = "OPERON_HOME";

/// Resolved filesystem layout rooted at `~/.operon/` (or mobile app-private storage).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperonPaths {
    root: PathBuf,
    home_dir: Option<PathBuf>,
}

impl OperonPaths {
    /// Resolves the canonical `~/.operon/` directory on the current host.
    ///
    /// Checks `OPERON_HOME` first (useful for isolated runs), then falls back to
    /// `dirs::home_dir().join(".operon")`.
    pub fn resolve_default() -> Result<Self> {
        let home_dir = dirs::home_dir();
        if let Ok(override_dir) = std::env::var(OPERON_HOME_ENV) {
            let trimmed = override_dir.trim();
            if !trimmed.is_empty() {
                return Ok(Self {
                    root: PathBuf::from(trimmed),
                    home_dir,
                });
            }
        }

        let home = home_dir.clone().ok_or_else(|| {
            OperonError::Validation(
                "could not resolve user home directory for ~/.operon/".to_string(),
            )
        })?;

        Ok(Self {
            root: home.join(".operon"),
            home_dir: Some(home),
        })
    }

    /// Creates an `OperonPaths` instance rooted at `root` (used on Mobile and in tests).
    #[must_use]
    pub fn from_root(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            home_dir: dirs::home_dir(),
        }
    }

    /// Creates an `OperonPaths` instance with an explicit `root` and explicit `home_dir`
    /// for deterministic tilde expansion tests.
    #[must_use]
    pub fn with_root_and_home(root: impl Into<PathBuf>, home_dir: Option<PathBuf>) -> Self {
        Self {
            root: root.into(),
            home_dir,
        }
    }

    /// Returns `~/.operon/` root path.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Returns `~/.operon/index.json`.
    #[must_use]
    pub fn index_json(&self) -> PathBuf {
        self.root.join("index.json")
    }

    /// Returns `~/.operon/config/`.
    #[must_use]
    pub fn config_dir(&self) -> PathBuf {
        self.root.join("config")
    }

    /// Returns `~/.operon/config/config.json`.
    #[must_use]
    pub fn app_config_json(&self) -> PathBuf {
        self.config_dir().join("config.json")
    }

    /// Returns `~/.operon/config/profile.json`.
    #[must_use]
    pub fn profile_json(&self) -> PathBuf {
        self.config_dir().join("profile.json")
    }

    /// Returns `~/.operon/config/permissions.json`.
    #[must_use]
    pub fn permissions_json(&self) -> PathBuf {
        self.config_dir().join("permissions.json")
    }

    /// Returns `~/.operon/config/mcp.json`.
    #[must_use]
    pub fn mcp_json(&self) -> PathBuf {
        self.config_dir().join("mcp.json")
    }

    /// Returns `~/.operon/config/cron.json`.
    #[must_use]
    pub fn cron_json(&self) -> PathBuf {
        self.config_dir().join("cron.json")
    }

    /// Returns `~/.operon/device.local.json` (local-only machine device ID, never synced to Drive).
    #[must_use]
    pub fn device_local_json(&self) -> PathBuf {
        self.root.join("device.local.json")
    }

    /// Returns `~/.operon/.sync-state.local.json` (local-only Drive 3-way hash state, never synced).
    #[must_use]
    pub fn sync_state_local_json(&self) -> PathBuf {
        self.root.join(".sync-state.local.json")
    }

    /// Returns `~/.operon/auth.keystore.enc` (local-only Android Keystore-wrapped refresh token).
    #[must_use]
    pub fn mobile_keystore_token_file(&self) -> PathBuf {
        self.root.join("auth.keystore.enc")
    }

    /// Returns `~/.operon/memory/`.
    #[must_use]
    pub fn memory_dir(&self) -> PathBuf {
        self.root.join("memory")
    }

    /// Returns `~/.operon/memory/SOUL.md`.
    #[must_use]
    pub fn soul_md(&self) -> PathBuf {
        self.memory_dir().join("SOUL.md")
    }

    /// Returns `~/.operon/memory/MEMORY.md`.
    #[must_use]
    pub fn memory_md(&self) -> PathBuf {
        self.memory_dir().join("MEMORY.md")
    }

    /// Returns `~/.operon/workspace/`.
    #[must_use]
    pub fn workspace_dir(&self) -> PathBuf {
        self.root.join("workspace")
    }

    /// Returns `~/.operon/sessions/`.
    #[must_use]
    pub fn sessions_dir(&self) -> PathBuf {
        self.root.join("sessions")
    }

    /// Returns `~/.operon/sessions/research/`.
    #[must_use]
    pub fn research_sessions_dir(&self) -> PathBuf {
        self.sessions_dir().join("research")
    }

    /// Returns `~/.operon/sessions/work/`.
    #[must_use]
    pub fn work_sessions_dir(&self) -> PathBuf {
        self.sessions_dir().join("work")
    }

    /// Returns `~/.operon/sessions/connectors/`.
    #[must_use]
    pub fn connector_sessions_dir(&self) -> PathBuf {
        self.sessions_dir().join("connectors")
    }

    /// Resolves the dedicated bundle directory for a session ID (`res_`, `wrk_`, or `chn_`).
    #[must_use]
    pub fn session_dir(
        &self,
        session_id: &str,
        mode: SessionMode,
        connector_id: Option<&str>,
    ) -> PathBuf {
        if let Some(conn) = connector_id.filter(|s| !s.trim().is_empty()) {
            return self.connector_sessions_dir().join(conn).join(session_id);
        }
        match mode {
            SessionMode::Research => self.research_sessions_dir().join(session_id),
            SessionMode::Work => self.work_sessions_dir().join(session_id),
        }
    }

    /// Expands portable `~` or `~/.operon/...` paths for the current OS.
    ///
    /// Notice: paths rooted inside `~/.operon/` (e.g. `~/.operon/workspace`) map
    /// onto `self.root` so `OPERON_HOME` overrides and mobile private storage work
    /// seamlessly even when `profile.json`/`permissions.json` use `~/.operon/...`.
    pub fn expand_tilde(&self, raw: &str) -> Result<PathBuf> {
        let trimmed = raw.trim();
        if trimmed == "~" {
            return self.home_dir.clone().ok_or_else(|| {
                OperonError::Validation("cannot expand '~': home directory unavailable".into())
            });
        }

        if let Some(rest) = trimmed
            .strip_prefix("~/")
            .or_else(|| trimmed.strip_prefix("~\\"))
        {
            let normalized = rest.replace('\\', "/");
            if let Some(operon_rel) = normalized.strip_prefix(".operon/") {
                let mut out = self.root.clone();
                for segment in operon_rel.split('/').filter(|s| !s.is_empty()) {
                    out.push(segment);
                }
                return Ok(out);
            }
            if normalized == ".operon" {
                return Ok(self.root.clone());
            }

            let home = self.home_dir.as_ref().ok_or_else(|| {
                OperonError::Validation("cannot expand '~/': home directory unavailable".into())
            })?;
            let mut out = home.clone();
            for segment in normalized.split('/').filter(|s| !s.is_empty()) {
                out.push(segment);
            }
            return Ok(out);
        }

        Ok(PathBuf::from(trimmed))
    }

    /// Formats a path inside `self.root` using portable `~/.operon/...` notation when possible,
    /// useful for emitting clean `storage.changed` notifications.
    #[must_use]
    pub fn to_portable_display(&self, path: &Path) -> String {
        if let Ok(rel) = path.strip_prefix(&self.root) {
            let rel_posix = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            if rel_posix.is_empty() {
                "~/.operon".to_string()
            } else {
                format!("~/.operon/{rel_posix}")
            }
        } else {
            path.to_string_lossy().into_owned()
        }
    }
}

/// Returns `true` if `raw` clearly uses a foreign-OS path format that cannot exist natively
/// on the current host OS (e.g., `D:\Operon` on Unix or `/Users/alex/...` on Windows).
#[must_use]
pub fn is_foreign_os_path(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with('~') {
        return false;
    }

    let bytes = trimmed.as_bytes();
    let looks_like_windows_drive =
        bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    let looks_like_unc = trimmed.starts_with("\\\\");
    let looks_like_posix_abs = trimmed.starts_with('/');

    if cfg!(windows) {
        looks_like_posix_abs
    } else {
        looks_like_windows_drive || looks_like_unc
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expand_tilde_routes_dot_operon_paths_to_resolved_root() {
        let root = PathBuf::from(if cfg!(windows) {
            r"C:\tmp\operon-test-root"
        } else {
            "/tmp/operon-test-root"
        });
        let home = PathBuf::from(if cfg!(windows) {
            r"C:\Users\tester"
        } else {
            "/home/tester"
        });
        let paths = OperonPaths::with_root_and_home(&root, Some(home.clone()));

        assert_eq!(
            paths.expand_tilde("~/.operon/workspace").expect("expand"),
            root.join("workspace")
        );
        assert_eq!(
            paths
                .expand_tilde(r"~\.operon\memory\SOUL.md")
                .expect("expand"),
            root.join("memory").join("SOUL.md")
        );
        assert_eq!(
            paths.expand_tilde("~/projects/app").expect("expand"),
            home.join("projects").join("app")
        );
        assert_eq!(paths.expand_tilde("~").expect("expand ~"), home);
    }

    #[test]
    fn session_dir_routes_research_work_and_connector_bundles() {
        let paths = OperonPaths::from_root("/tmp/op");
        assert_eq!(
            paths.session_dir("res_1", SessionMode::Research, None),
            PathBuf::from("/tmp/op/sessions/research/res_1")
        );
        assert_eq!(
            paths.session_dir("wrk_1", SessionMode::Work, None),
            PathBuf::from("/tmp/op/sessions/work/wrk_1")
        );
        assert_eq!(
            paths.session_dir("chn_1", SessionMode::Work, Some("mcp_telegram")),
            PathBuf::from("/tmp/op/sessions/connectors/mcp_telegram/chn_1")
        );
    }

    #[test]
    fn foreign_os_path_detection_handles_windows_and_posix_paths() {
        assert!(!is_foreign_os_path("~/.operon/workspace"));
        if cfg!(windows) {
            assert!(is_foreign_os_path("/Users/alex/projects"));
            assert!(!is_foreign_os_path(r"D:\Operon"));
        } else {
            assert!(is_foreign_os_path(r"D:\Operon"));
            assert!(!is_foreign_os_path("/Users/alex/projects"));
        }
    }
}
