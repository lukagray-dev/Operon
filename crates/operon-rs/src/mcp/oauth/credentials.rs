//! Per-connector credentials stored exclusively in the host's system keyring.

use std::sync::Arc;

use crate::config::ConfigStore;
use rmcp::transport::auth::{
    AuthError, CredentialRefreshGuard, CredentialStore, StoredCredentials,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::{Mutex, OwnedMutexGuard};
use url::Url;
use uuid::Uuid;

const SERVICE: &str = "Operon MCP OAuth";
// Windows limits a single credential to 2560 bytes. Store binary chunks so
// longer JWTs and rotated refresh tokens fit without a plaintext fallback.
const CHUNK_BYTES: usize = 2048;
const MAX_CHUNKS: usize = 64;

#[derive(Clone)]
pub(super) struct KeyringCredentials {
    account: String,
    storage_lock: Arc<Mutex<()>>,
    refresh_lock: Arc<Mutex<()>>,
    signin_lock: Arc<Mutex<()>>,
}

#[derive(Serialize, Deserialize)]
struct Snapshot {
    id: Uuid,
    chunks: usize,
}

impl KeyringCredentials {
    pub(super) fn new(store: &ConfigStore, id: &str, endpoint: &Url) -> Self {
        let mut hash = Sha256::new();
        for part in [
            store.paths().root().to_string_lossy().as_ref(),
            id,
            endpoint.as_str(),
        ] {
            hash.update((part.len() as u64).to_le_bytes());
            hash.update(part);
        }
        let account = hash
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        let lock = |kind| {
            store.locks().lock_for(
                &store
                    .paths()
                    .root()
                    .join(format!(".mcp-oauth-{account}-{kind}")),
            )
        };
        Self {
            storage_lock: lock("storage"),
            refresh_lock: lock("refresh"),
            signin_lock: lock("signin"),
            account,
        }
    }

    pub(super) fn try_signin_lock(&self) -> Result<OwnedMutexGuard<()>, String> {
        self.signin_lock
            .clone()
            .try_lock_owned()
            .map_err(|_| "Sign-in is already in progress for this connector.".into())
    }

    fn root_entry(&self) -> Result<keyring::Entry, AuthError> {
        keyring::Entry::new(SERVICE, &self.account).map_err(storage_error)
    }

    fn chunk_entry(&self, snapshot: &Snapshot, index: usize) -> Result<keyring::Entry, AuthError> {
        keyring::Entry::new(
            SERVICE,
            &format!("{}:{}:{index}", self.account, snapshot.id),
        )
        .map_err(storage_error)
    }

    fn snapshot(entry: &keyring::Entry) -> Result<Option<Snapshot>, AuthError> {
        match entry.get_secret() {
            Ok(bytes) => {
                let snapshot: Snapshot = serde_json::from_slice(&bytes).map_err(storage_error)?;
                if (1..=MAX_CHUNKS).contains(&snapshot.chunks) {
                    Ok(Some(snapshot))
                } else {
                    Err(storage_error("Invalid keyring snapshot"))
                }
            }
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(storage_error(error)),
        }
    }

    fn clean(&self, snapshot: &Snapshot) {
        for index in 0..snapshot.chunks {
            if let Ok(entry) = self.chunk_entry(snapshot, index) {
                let _ = entry.delete_credential();
            }
        }
    }

    async fn blocking<T: Send + 'static>(
        &self,
        task: impl FnOnce(Self) -> Result<T, AuthError> + Send + 'static,
    ) -> Result<T, AuthError> {
        let guard = self.storage_lock.clone().lock_owned().await;
        let store = self.clone();
        tokio::task::spawn_blocking(move || {
            let _guard = guard;
            task(store)
        })
        .await
        .map_err(storage_error)?
    }
}

// Backend errors may contain secret-bearing data. Keep only a safe summary.
fn storage_error(_: impl std::fmt::Display) -> AuthError {
    AuthError::CredentialStoreError("Could not access the MCP system keyring.".into())
}

#[async_trait::async_trait]
impl CredentialStore for KeyringCredentials {
    async fn load(&self) -> Result<Option<StoredCredentials>, AuthError> {
        self.blocking(|store| {
            let Some(snapshot) = Self::snapshot(&store.root_entry()?)? else {
                return Ok(None);
            };
            let mut bytes = Vec::new();
            for index in 0..snapshot.chunks {
                bytes.extend(
                    store
                        .chunk_entry(&snapshot, index)?
                        .get_secret()
                        .map_err(storage_error)?,
                );
            }
            serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(storage_error)
        })
        .await
    }

    async fn save(&self, credentials: StoredCredentials) -> Result<(), AuthError> {
        self.blocking(move |store| {
            let root = store.root_entry()?;
            let previous = Self::snapshot(&root)?;
            let bytes = serde_json::to_vec(&credentials).map_err(storage_error)?;
            let snapshot = Snapshot {
                id: Uuid::new_v4(),
                chunks: bytes.len().div_ceil(CHUNK_BYTES),
            };
            if snapshot.chunks > MAX_CHUNKS {
                return Err(storage_error("MCP credential is too large"));
            }
            let staged = (|| {
                for (index, chunk) in bytes.chunks(CHUNK_BYTES).enumerate() {
                    store
                        .chunk_entry(&snapshot, index)?
                        .set_secret(chunk)
                        .map_err(storage_error)?;
                }
                // Publish the new snapshot only after every chunk is stored.
                root.set_secret(&serde_json::to_vec(&snapshot).map_err(storage_error)?)
                    .map_err(storage_error)
            })();
            if staged.is_err() {
                store.clean(&snapshot);
            } else if let Some(previous) = previous {
                store.clean(&previous);
            }
            staged
        })
        .await
    }

    async fn clear(&self) -> Result<(), AuthError> {
        self.blocking(|store| {
            let root = store.root_entry()?;
            if let Some(previous) = Self::snapshot(&root)? {
                root.delete_credential().map_err(storage_error)?;
                store.clean(&previous);
            }
            Ok(())
        })
        .await
    }

    async fn acquire_refresh_guard(&self) -> Result<Option<CredentialRefreshGuard>, AuthError> {
        Ok(Some(CredentialRefreshGuard::new(
            self.refresh_lock.clone().lock_owned().await,
        )))
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "requires access to Windows Credential Manager"]
    async fn system_keyring_roundtrips_long_tokens_and_replaces_snapshots() {
        let paths = crate::config::OperonPaths::from_root(std::env::temp_dir());
        let config = ConfigStore::new(paths);
        let id = format!("operon-test-{}", Uuid::new_v4());
        let url = Url::parse("https://mcp.example.test/mcp").unwrap();
        let store = KeyringCredentials::new(&config, &id, &url);
        let first = "fixture".repeat(1000);
        let entry = |token: &str| {
            StoredCredentials::new(
                "fixture-client".into(),
                Some(
                    serde_json::from_value(serde_json::json!({
                        "access_token": token, "token_type": "Bearer"
                    }))
                    .unwrap(),
                ),
                Vec::new(),
                None,
            )
        };
        store.save(entry(&first)).await.unwrap();
        let previous = KeyringCredentials::snapshot(&store.root_entry().unwrap())
            .unwrap()
            .unwrap();
        let reloaded = KeyringCredentials::new(&config, &id, &url)
            .load()
            .await
            .unwrap()
            .unwrap();
        store.save(entry("replacement")).await.unwrap();
        let replacement = store.load().await.unwrap().unwrap();
        let old_chunk_removed = matches!(
            store.chunk_entry(&previous, 0).unwrap().get_secret(),
            Err(keyring::Error::NoEntry)
        );
        store.clear().await.unwrap();
        assert_eq!(
            serde_json::to_value(reloaded).unwrap()["token_response"]["access_token"],
            first
        );
        assert_eq!(
            serde_json::to_value(replacement).unwrap()["token_response"]["access_token"],
            "replacement"
        );
        assert!(old_chunk_removed);
        assert!(store.load().await.unwrap().is_none());
    }
}
