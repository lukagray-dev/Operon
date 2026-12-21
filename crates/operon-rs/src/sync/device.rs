//! Local-only per-device identity (`~/.operon/device.local.json`).
//!
//! Why this file exists:
//! - Every Desktop, VS Code, and Mobile device needs a stable `device_id` (`dev_<ULID>`)
//!   and human-readable `device_name` for cross-device Remote Control.
//! - Storing this identity in `device.local.json` (rather than synced `config/config.json`)
//!   ensures Google Drive sync never overwrites one machine's ID with another's.

use std::fs;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use ulid::Ulid;

use crate::config::OperonPaths;
use crate::config::atomic::PathLockRegistry;
use crate::config::schema::HostKind;
use crate::error::Result;

/// Schema version for `~/.operon/device.local.json`.
pub const DEVICE_IDENTITY_SCHEMA_VERSION: u32 = 1;

/// Persistent local-only device descriptor used for cross-device P2P Remote Control.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalDeviceIdentity {
    /// Schema version (`1`).
    pub version: u32,
    /// Stable device identifier (`dev_<ULID>`).
    pub device_id: String,
    /// Friendly host label shown in the Mobile Remote Control screen (e.g., `"Workstation"`).
    pub device_name: String,
}

impl LocalDeviceIdentity {
    /// Returns the host-scoped presence key (`{device_id}_{host}`) so Desktop, VS Code,
    /// and Chrome running on the same machine never overwrite each other in Firebase RTDB.
    #[must_use]
    pub fn peer_key(&self, host: HostKind) -> String {
        let slug = match host {
            HostKind::Desktop => "desktop",
            HostKind::VsCode => "vscode",
            HostKind::Chrome => "chrome",
            HostKind::Mobile => "mobile",
        };
        format!("{}_{}", self.device_id, slug)
    }
}

/// Resolves a clean human-readable device name from OS environment / `/etc/hostname`.
#[must_use]
pub fn resolve_default_device_name() -> String {
    if let Ok(name) = std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")) {
        let trimmed = name.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }

    if let Ok(raw) = fs::read_to_string("/etc/hostname") {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }

    format!("Operon-{}", std::env::consts::OS)
}

/// Loads `~/.operon/device.local.json`, or creates and persists a fresh `dev_<ULID>` identity
/// if missing or corrupted. Serialized under `locks` so Desktop, VS Code, and Chrome booting
/// simultaneously never race and generate divergent device IDs.
pub async fn load_or_init_device_identity(
    paths: &OperonPaths,
    locks: &Arc<PathLockRegistry>,
) -> Result<LocalDeviceIdentity> {
    let target = paths.device_local_json();
    let mutex = locks.lock_for(&target);
    let _guard = mutex.lock().await;

    if target.is_file()
        && let Ok(raw) = fs::read_to_string(&target)
        && let Ok(existing) = serde_json::from_str::<LocalDeviceIdentity>(&raw)
        && existing.version == DEVICE_IDENTITY_SCHEMA_VERSION
        && !existing.device_id.trim().is_empty()
    {
        return Ok(existing);
    }

    let created = LocalDeviceIdentity {
        version: DEVICE_IDENTITY_SCHEMA_VERSION,
        device_id: format!("dev_{}", Ulid::new()),
        device_name: resolve_default_device_name(),
    };
    let json = serde_json::to_string_pretty(&created)
        .map_err(|e| crate::error::OperonError::json("device.local.json", e))?;
    crate::config::atomic::atomic_write_str(&target, &json)?;
    Ok(created)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use uuid::Uuid;

    struct TempDirGuard(PathBuf);
    impl TempDirGuard {
        fn new(label: &str) -> Self {
            Self(std::env::temp_dir().join(format!("operon-device-{label}-{}", Uuid::new_v4())))
        }
    }
    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Firebase RTDB URL override should still be settable in test without touching process env.
    #[test]
    fn peer_key_scopes_hosts_distinctly() {
        let id = LocalDeviceIdentity {
            version: 1,
            device_id: "dev_ABC".to_string(),
            device_name: "PC".to_string(),
        };
        assert_eq!(id.peer_key(HostKind::Desktop), "dev_ABC_desktop");
        assert_eq!(id.peer_key(HostKind::VsCode), "dev_ABC_vscode");
        assert_eq!(id.peer_key(HostKind::Chrome), "dev_ABC_chrome");
        assert_eq!(id.peer_key(HostKind::Mobile), "dev_ABC_mobile");
    }

    #[tokio::test]
    async fn device_identity_is_generated_once_and_persists_across_reloads() {
        let tmp = TempDirGuard::new("persist");
        let paths = OperonPaths::from_root(&tmp.0);
        let locks = Arc::new(PathLockRegistry::new());

        let first = load_or_init_device_identity(&paths, &locks)
            .await
            .expect("init device identity");
        assert!(first.device_id.starts_with("dev_"));
        assert!(!first.device_name.is_empty());

        let second = load_or_init_device_identity(&paths, &locks)
            .await
            .expect("reload device identity");
        assert_eq!(second, first);
    }
}
