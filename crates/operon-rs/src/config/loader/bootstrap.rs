//! Idempotent first-boot routine creating `~/.operon/` directories, default JSON configs,
//! and starter `SOUL.md` / `MEMORY.md`.
//!
//! What this file does:
//! - Ensures `config/`, `memory/`, `workspace/`, and `sessions/{research,work,connectors}/` exist.
//! - Atomically writes missing `index.json`, `config.json`, `profile.json`, `permissions.json`,
//!   `mcp.json`, and `cron.json` without ever overwriting existing user files.
//! - Seeds starter `memory/SOUL.md` and `memory/MEMORY.md` templates if absent.
//!
//! How it connects:
//! - Uses `config::paths`, `config::atomic`, and `config::schema`.
//! - Invoked once on engine / daemon startup before `ConfigStore`, `OperonWatcher`, or `SessionRunner`.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::error::{OperonError, Result};

use super::super::atomic::{atomic_write_json, atomic_write_str};
use super::super::paths::OperonPaths;
use super::super::schema::{
    AppConfig, CronConfig, IndexManifest, McpConfig, PermissionsConfig, ProfileConfig,
};

/// Starter persona template written to `~/.operon/memory/SOUL.md` on first boot.
pub const DEFAULT_SOUL_MD: &str = "\
# Operon Persona

- Be direct, concise, accurate, and verification-driven.
- Inspect files, tools, and primary sources before stating conclusions.
- Respect directory boundaries, user permissions, and explicit confirmation prompts.
";

/// Starter persistent facts template written to `~/.operon/memory/MEMORY.md` on first boot.
pub const DEFAULT_MEMORY_MD: &str = "\
# Persistent Memory

## User Preferences
<!-- Add enduring preferences, environment notes, and recurring context here. -->

## Key Facts
<!-- Updated incrementally via memory_write and memory_edit. -->
";

/// Summary of directories and files created during [`bootstrap_operon_dir`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BootstrapReport {
    /// Directories created during this call (0 on subsequent boots).
    pub created_dirs: Vec<PathBuf>,
    /// Files created during this call (empty on subsequent boots).
    pub created_files: Vec<PathBuf>,
}

/// Idempotently initializes `~/.operon/` directories, default JSON files, and memory templates.
pub fn bootstrap_operon_dir(paths: &OperonPaths) -> Result<BootstrapReport> {
    let mut report = BootstrapReport::default();

    let required_dirs = [
        paths.root().to_path_buf(),
        paths.config_dir(),
        paths.memory_dir(),
        paths.workspace_dir(),
        paths.sessions_dir(),
        paths.research_sessions_dir(),
        paths.work_sessions_dir(),
        paths.connector_sessions_dir(),
    ];

    for dir in required_dirs {
        if !dir.exists() {
            fs::create_dir_all(&dir).map_err(|e| OperonError::io(&dir, e))?;
            report.created_dirs.push(dir);
        }
    }

    seed_json_if_missing(&paths.index_json(), &IndexManifest::default(), &mut report)?;
    seed_json_if_missing(&paths.app_config_json(), &AppConfig::default(), &mut report)?;
    seed_json_if_missing(
        &paths.profile_json(),
        &ProfileConfig::default(),
        &mut report,
    )?;
    seed_json_if_missing(
        &paths.permissions_json(),
        &PermissionsConfig::default(),
        &mut report,
    )?;
    seed_json_if_missing(&paths.mcp_json(), &McpConfig::default(), &mut report)?;
    seed_json_if_missing(&paths.cron_json(), &CronConfig::default(), &mut report)?;

    seed_text_if_missing(&paths.soul_md(), DEFAULT_SOUL_MD, &mut report)?;
    seed_text_if_missing(&paths.memory_md(), DEFAULT_MEMORY_MD, &mut report)?;

    Ok(report)
}

fn seed_json_if_missing<T: Serialize>(
    path: &Path,
    default_value: &T,
    report: &mut BootstrapReport,
) -> Result<()> {
    if !path.exists() {
        atomic_write_json(path, default_value)?;
        report.created_files.push(path.to_path_buf());
    }
    Ok(())
}

fn seed_text_if_missing(
    path: &Path,
    default_content: &str,
    report: &mut BootstrapReport,
) -> Result<()> {
    if !path.exists() {
        atomic_write_str(path, default_content)?;
        report.created_files.push(path.to_path_buf());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::atomic::read_json_sync;
    use uuid::Uuid;

    struct TempRoot(PathBuf);
    impl TempRoot {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("operon-boot-{name}-{}", Uuid::new_v4()));
            Self(dir)
        }
    }
    impl Drop for TempRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn bootstrap_creates_full_layout_and_is_idempotent() {
        let tmp = TempRoot::new("first");
        let paths = OperonPaths::from_root(&tmp.0);

        let first = bootstrap_operon_dir(&paths).expect("first bootstrap");
        assert_eq!(first.created_dirs.len(), 8);
        assert_eq!(first.created_files.len(), 8);
        assert!(paths.workspace_dir().is_dir());
        assert!(paths.research_sessions_dir().is_dir());
        assert!(paths.work_sessions_dir().is_dir());
        assert!(paths.connector_sessions_dir().is_dir());
        assert!(paths.soul_md().is_file());
        assert!(paths.memory_md().is_file());

        let perms: PermissionsConfig =
            read_json_sync(&paths.permissions_json()).expect("read permissions.json");
        assert_eq!(perms.allowed_directories, vec!["~/.operon/workspace"]);

        // Modify SOUL.md and verify a second bootstrap leaves it untouched.
        atomic_write_str(&paths.soul_md(), "# Custom Soul\n").expect("customize SOUL.md");
        let second = bootstrap_operon_dir(&paths).expect("second bootstrap");
        assert!(second.created_dirs.is_empty());
        assert!(second.created_files.is_empty());
        let soul = fs::read_to_string(paths.soul_md()).expect("read SOUL.md");
        assert_eq!(soul, "# Custom Soul\n");
    }
}
