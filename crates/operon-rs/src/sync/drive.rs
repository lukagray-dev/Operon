//! Google Drive `appDataFolder` bidirectional SHA-256 + timestamp sync engine.
//!
//! What this file does:
//! - Discovers syncable files under `~/.operon/` (`index.json`, `config/*.json`,
//!   `memory/**`, and `sessions/{research,work,connectors}/**` with `.media <= max_media_sync_bytes`).
//! - Excludes local-only paths (`workspace/**`, `device.local.json`, `.sync-state.local.json`,
//!   `auth.keystore.enc`, `.tmp-*`, and `.conflict-*`).
//! - Performs 3-way reconciliation against Google Drive `appDataFolder` metadata using
//!   lowercase hex SHA-256 checksums and millisecond timestamps, preserving losing offline
//!   edits locally as `<filename>.conflict-<unix-ts>`.
//!
//! How it connects:
//! - Uses `GoogleAuthManager` (`sync::oauth`) for OAuth2 access tokens.
//! - Uses `ConfigStore` (`config::atomic`) for crash-safe atomic writes.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::Mutex as AsyncMutex;
use url::Url;
use uuid::Uuid;

use crate::config::atomic::{
    PathLockRegistry, read_json_locked, write_bytes_locked, write_json_locked,
};
use crate::config::{ConfigStore, OperonPaths};
use crate::error::{OperonError, Result};
use crate::providers::ProviderHttpClient;

use super::oauth::GoogleAuthManager;

/// Schema version for `~/.operon/.sync-state.local.json`.
const SYNC_STATE_SCHEMA_VERSION: u32 = 1;

/// Google Drive REST v3 endpoints (overridable in automated tests).
#[derive(Debug, Clone)]
pub struct DriveEndpoints {
    /// Files collection endpoint (`https://www.googleapis.com/drive/v3/files`).
    pub files_url: String,
    /// Multipart upload endpoint (`https://www.googleapis.com/upload/drive/v3/files`).
    pub upload_url: String,
}

impl Default for DriveEndpoints {
    fn default() -> Self {
        Self {
            files_url: "https://www.googleapis.com/drive/v3/files".to_string(),
            upload_url: "https://www.googleapis.com/upload/drive/v3/files".to_string(),
        }
    }
}

/// Summary returned by `sync.now` (`SyncNowResult` in `apps/ui/src/ts/shared/types.ts`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncNowResult {
    /// Whether the sync cycle completed cleanly.
    pub ok: bool,
    /// ISO-8601 UTC timestamp of sync completion.
    pub synced_at: String,
    /// Number of local files uploaded or updated in Drive `appDataFolder`.
    pub uploaded: usize,
    /// Number of remote files downloaded atomically to disk.
    pub downloaded: usize,
    /// Number of 2-sided conflicts resolved via `.conflict-<ts>` preservation.
    pub conflicts: usize,
    /// Number of deletions propagated.
    pub deleted: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct SyncedFileRecord {
    drive_file_id: String,
    sha256: String,
    mtime_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct LocalSyncState {
    version: u32,
    files: BTreeMap<String, SyncedFileRecord>,
}

impl Default for LocalSyncState {
    fn default() -> Self {
        Self {
            version: SYNC_STATE_SCHEMA_VERSION,
            files: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone)]
struct LocalFileSnapshot {
    abs_path: PathBuf,
    sha256: String,
    mtime_ms: u64,
}

#[derive(Debug, Clone, Deserialize)]
struct DriveListResponse {
    #[serde(default, rename = "nextPageToken")]
    next_page_token: Option<String>,
    #[serde(default)]
    files: Vec<DriveRemoteFileRaw>,
}

#[derive(Debug, Clone, Deserialize)]
struct DriveRemoteFileRaw {
    id: String,
    name: String,
    #[serde(default, rename = "sha256Checksum")]
    sha256_checksum: Option<String>,
    #[serde(default, rename = "modifiedTime")]
    modified_time: Option<String>,
    #[serde(default, rename = "appProperties")]
    app_properties: Option<BTreeMap<String, String>>,
}

#[derive(Debug, Clone)]
struct RemoteFileSnapshot {
    id: String,
    sha256: String,
    mtime_ms: u64,
}

/// Bidirectional Drive `appDataFolder` sync coordinator.
pub struct DriveSyncEngine {
    config: ConfigStore,
    auth: Arc<GoogleAuthManager>,
    http: ProviderHttpClient,
    endpoints: DriveEndpoints,
    sync_lock: Arc<AsyncMutex<()>>,
    /// Unix-epoch millisecond timestamp of the most recent local disk mutation
    /// written by `DriveSyncEngine` while applying remote changes (prevents
    /// `OperonWatcher` from immediately bouncing downloaded writes back to sync).
    last_remote_apply_ms: AtomicU64,
}

impl std::fmt::Debug for DriveSyncEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DriveSyncEngine")
            .field("config", &self.config)
            .field("endpoints", &self.endpoints)
            .finish_non_exhaustive()
    }
}

impl DriveSyncEngine {
    /// Builds a [`DriveSyncEngine`] targeting Google Drive's production `appDataFolder` API.
    #[must_use]
    pub fn with_defaults(
        config: ConfigStore,
        auth: Arc<GoogleAuthManager>,
        http: ProviderHttpClient,
    ) -> Self {
        Self::new(config, auth, http, DriveEndpoints::default())
    }

    /// Builds a [`DriveSyncEngine`] with custom REST endpoints (useful for local mock tests).
    #[must_use]
    pub fn new(
        config: ConfigStore,
        auth: Arc<GoogleAuthManager>,
        http: ProviderHttpClient,
        endpoints: DriveEndpoints,
    ) -> Self {
        Self {
            config,
            auth,
            http,
            endpoints,
            sync_lock: Arc::new(AsyncMutex::new(())),
            last_remote_apply_ms: AtomicU64::new(0),
        }
    }

    /// Returns `true` when remote Drive downloads/deletions mutated local disk within `cooldown`.
    #[must_use]
    pub fn is_within_remote_apply_cooldown(&self, cooldown: Duration) -> bool {
        let last_ms = self.last_remote_apply_ms.load(Ordering::Relaxed);
        if last_ms == 0 {
            return false;
        }
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        now_ms.saturating_sub(last_ms) <= cooldown.as_millis() as u64
    }

    fn mark_remote_apply_now(&self) {
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        self.last_remote_apply_ms.store(now_ms, Ordering::Relaxed);
    }

    /// Runs automatic sync only when signed in AND `config.sync.drive_enabled == true`.
    pub async fn sync_if_enabled(&self) -> Result<Option<SyncNowResult>> {
        let app_cfg = self.config.load_app().await.unwrap_or_default();
        if !app_cfg.sync.drive_enabled {
            return Ok(None);
        }
        let status = self.auth.status().await?;
        if !status.signed_in {
            return Ok(None);
        }
        Ok(Some(self.sync_now().await?))
    }

    /// Executes an immediate single-flight 3-way Drive `appDataFolder` sync.
    pub async fn sync_now(&self) -> Result<SyncNowResult> {
        let _guard = self.sync_lock.lock().await;

        let app_cfg = self.config.load_app().await?;
        if !app_cfg.sync.drive_enabled {
            return Err(OperonError::Validation(
                "Google Drive sync is disabled in Settings -> General".to_string(),
            ));
        }

        let access_token = self.auth.get_valid_access_token().await?;
        let paths = self.config.paths().clone();
        let max_media_bytes = app_cfg.sync.max_media_sync_bytes;

        let local_files = tokio::task::spawn_blocking(move || {
            collect_syncable_local_files(&paths, max_media_bytes)
        })
        .await
        .map_err(|e| OperonError::Session(format!("local sync scan task failed: {e}")))??;

        let remote_files = self.list_remote_files(&access_token).await?;
        let mut prev_state = self.load_sync_state().await;

        let mut all_paths: BTreeSet<String> = BTreeSet::new();
        all_paths.extend(local_files.keys().cloned());
        all_paths.extend(remote_files.keys().cloned());

        let mut next_files: BTreeMap<String, SyncedFileRecord> = BTreeMap::new();
        let mut uploaded = 0_usize;
        let mut downloaded = 0_usize;
        let mut conflicts = 0_usize;
        let mut deleted = 0_usize;

        for rel_path in all_paths {
            let local_opt = local_files.get(&rel_path);
            let remote_opt = remote_files.get(&rel_path);
            let prev_opt = prev_state.files.remove(&rel_path);

            match (local_opt, remote_opt) {
                (Some(local), Some(remote)) => {
                    if local.sha256 == remote.sha256 {
                        next_files.insert(
                            rel_path,
                            SyncedFileRecord {
                                drive_file_id: remote.id.clone(),
                                sha256: local.sha256.clone(),
                                mtime_ms: local.mtime_ms.max(remote.mtime_ms),
                            },
                        );
                        continue;
                    }

                    let prev_sha = prev_opt.as_ref().map(|r| r.sha256.as_str());
                    if prev_sha == Some(local.sha256.as_str()) {
                        // Remote only modified -> download atomically.
                        let bytes = self.download_remote_file(&access_token, &remote.id).await?;
                        let dl_sha = compute_sha256_hex(&bytes);
                        self.mark_remote_apply_now();
                        write_bytes_locked(self.config.locks(), &local.abs_path, bytes).await?;
                        self.mark_remote_apply_now();
                        downloaded += 1;
                        next_files.insert(
                            rel_path,
                            SyncedFileRecord {
                                drive_file_id: remote.id.clone(),
                                sha256: dl_sha,
                                mtime_ms: remote.mtime_ms,
                            },
                        );
                    } else if prev_sha == Some(remote.sha256.as_str()) {
                        // Local only modified -> upload update to existing Drive file.
                        let bytes =
                            read_file_bytes_locked(self.config.locks(), &local.abs_path).await?;
                        let updated = self
                            .upload_file(
                                &access_token,
                                Some(&remote.id),
                                &rel_path,
                                &local.sha256,
                                local.mtime_ms,
                                bytes,
                            )
                            .await?;
                        uploaded += 1;
                        next_files.insert(
                            rel_path,
                            SyncedFileRecord {
                                drive_file_id: updated.id,
                                sha256: local.sha256.clone(),
                                mtime_ms: local.mtime_ms,
                            },
                        );
                    } else {
                        // 2-sided offline conflict -> newer timestamp wins, losing copy backed up.
                        let conflict_ts = now_unix_secs();
                        let conflict_path =
                            build_conflict_backup_path(&local.abs_path, conflict_ts);
                        conflicts += 1;

                        if remote.mtime_ms >= local.mtime_ms {
                            let local_bytes =
                                read_file_bytes_locked(self.config.locks(), &local.abs_path)
                                    .await?;
                            self.mark_remote_apply_now();
                            write_bytes_locked(self.config.locks(), &conflict_path, local_bytes)
                                .await?;

                            let remote_bytes =
                                self.download_remote_file(&access_token, &remote.id).await?;
                            let dl_sha = compute_sha256_hex(&remote_bytes);
                            self.mark_remote_apply_now();
                            write_bytes_locked(self.config.locks(), &local.abs_path, remote_bytes)
                                .await?;
                            self.mark_remote_apply_now();
                            downloaded += 1;
                            next_files.insert(
                                rel_path,
                                SyncedFileRecord {
                                    drive_file_id: remote.id.clone(),
                                    sha256: dl_sha,
                                    mtime_ms: remote.mtime_ms,
                                },
                            );
                        } else {
                            let remote_bytes =
                                self.download_remote_file(&access_token, &remote.id).await?;
                            write_bytes_locked(self.config.locks(), &conflict_path, remote_bytes)
                                .await?;

                            let local_bytes =
                                read_file_bytes_locked(self.config.locks(), &local.abs_path)
                                    .await?;
                            let updated = self
                                .upload_file(
                                    &access_token,
                                    Some(&remote.id),
                                    &rel_path,
                                    &local.sha256,
                                    local.mtime_ms,
                                    local_bytes,
                                )
                                .await?;
                            uploaded += 1;
                            next_files.insert(
                                rel_path,
                                SyncedFileRecord {
                                    drive_file_id: updated.id,
                                    sha256: local.sha256.clone(),
                                    mtime_ms: local.mtime_ms,
                                },
                            );
                        }
                    }
                }

                (Some(local), None) => {
                    if prev_opt.as_ref().is_some_and(|p| p.sha256 == local.sha256) {
                        // Remote deleted this file while unmodified locally -> propagate deletion.
                        self.mark_remote_apply_now();
                        remove_file_locked(self.config.locks(), &local.abs_path).await?;
                        self.mark_remote_apply_now();
                        deleted += 1;
                    } else {
                        // New local file (or edited locally after remote deletion) -> upload.
                        let bytes =
                            read_file_bytes_locked(self.config.locks(), &local.abs_path).await?;
                        let created = self
                            .upload_file(
                                &access_token,
                                None,
                                &rel_path,
                                &local.sha256,
                                local.mtime_ms,
                                bytes,
                            )
                            .await?;
                        uploaded += 1;
                        next_files.insert(
                            rel_path,
                            SyncedFileRecord {
                                drive_file_id: created.id,
                                sha256: local.sha256.clone(),
                                mtime_ms: local.mtime_ms,
                            },
                        );
                    }
                }

                (None, Some(remote)) => {
                    if prev_opt.is_some() {
                        // File was deleted locally since last sync -> propagate delete to Drive.
                        self.delete_remote_file(&access_token, &remote.id).await?;
                        deleted += 1;
                    } else {
                        // New file created on another device -> download atomically.
                        let abs_target =
                            resolve_relative_posix(self.config.paths().root(), &rel_path)?;
                        let bytes = self.download_remote_file(&access_token, &remote.id).await?;
                        let dl_sha = compute_sha256_hex(&bytes);
                        self.mark_remote_apply_now();
                        write_bytes_locked(self.config.locks(), &abs_target, bytes).await?;
                        self.mark_remote_apply_now();
                        downloaded += 1;
                        next_files.insert(
                            rel_path,
                            SyncedFileRecord {
                                drive_file_id: remote.id.clone(),
                                sha256: dl_sha,
                                mtime_ms: remote.mtime_ms,
                            },
                        );
                    }
                }

                (None, None) => {}
            }
        }

        let next_state = LocalSyncState {
            version: SYNC_STATE_SCHEMA_VERSION,
            files: next_files,
        };
        write_json_locked(
            self.config.locks(),
            &self.config.paths().sync_state_local_json(),
            &next_state,
        )
        .await?;

        Ok(SyncNowResult {
            ok: true,
            synced_at: Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            uploaded,
            downloaded,
            conflicts,
            deleted,
        })
    }

    async fn load_sync_state(&self) -> LocalSyncState {
        let state_path = self.config.paths().sync_state_local_json();
        if !state_path.is_file() {
            return LocalSyncState::default();
        }
        read_json_locked(self.config.locks(), &state_path)
            .await
            .unwrap_or_default()
    }

    async fn list_remote_files(
        &self,
        access_token: &str,
    ) -> Result<BTreeMap<String, RemoteFileSnapshot>> {
        let mut out: BTreeMap<String, RemoteFileSnapshot> = BTreeMap::new();
        let mut page_token: Option<String> = None;

        loop {
            let mut url = Url::parse(&self.endpoints.files_url)
                .map_err(|e| OperonError::Validation(format!("invalid Drive files_url: {e}")))?;
            {
                let mut q = url.query_pairs_mut();
                q.append_pair("spaces", "appDataFolder");
                q.append_pair("pageSize", "1000");
                q.append_pair(
                    "fields",
                    "nextPageToken,files(id,name,sha256Checksum,modifiedTime,appProperties)",
                );
                if let Some(tok) = page_token.as_deref() {
                    q.append_pair("pageToken", tok);
                }
            }

            let resp = self
                .http
                .client()
                .get(url)
                .bearer_auth(access_token)
                .send()
                .await?;
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            if status == reqwest::StatusCode::UNAUTHORIZED {
                return Err(OperonError::AuthRequired(
                    "Google Drive access token rejected (401); please re-authenticate".to_string(),
                ));
            }
            if !status.is_success() {
                return Err(OperonError::Session(format!(
                    "Google Drive list failed (HTTP {status}): {body}"
                )));
            }

            let parsed: DriveListResponse = serde_json::from_str(&body)
                .map_err(|e| OperonError::json("Drive appDataFolder list response", e))?;

            for raw in parsed.files {
                let rel = raw.name.trim().trim_start_matches('/').to_string();
                if !is_valid_sync_relative_path(&rel) {
                    continue;
                }
                let mtime_ms = raw
                    .app_properties
                    .as_ref()
                    .and_then(|p| p.get("operon_mtime_ms"))
                    .and_then(|v| v.parse::<u64>().ok())
                    .or_else(|| raw.modified_time.as_deref().and_then(parse_rfc3339_ms))
                    .unwrap_or(0);
                let sha256 = raw
                    .app_properties
                    .as_ref()
                    .and_then(|p| p.get("operon_sha256"))
                    .cloned()
                    .or(raw.sha256_checksum)
                    .unwrap_or_default();

                let replace = out
                    .get(&rel)
                    .is_none_or(|existing| mtime_ms >= existing.mtime_ms);
                if replace {
                    out.insert(
                        rel,
                        RemoteFileSnapshot {
                            id: raw.id,
                            sha256,
                            mtime_ms,
                        },
                    );
                }
            }

            match parsed.next_page_token.filter(|t| !t.trim().is_empty()) {
                Some(next) => page_token = Some(next),
                None => break,
            }
        }

        Ok(out)
    }

    async fn download_remote_file(&self, access_token: &str, file_id: &str) -> Result<Vec<u8>> {
        let base = self.endpoints.files_url.trim_end_matches('/');
        let url = format!("{base}/{file_id}?alt=media");
        let resp = self
            .http
            .client()
            .get(&url)
            .bearer_auth(access_token)
            .send()
            .await?;
        let status = resp.status();
        if !status.is_success() {
            let err_body = resp.text().await.unwrap_or_default();
            return Err(OperonError::Session(format!(
                "Google Drive download failed for '{file_id}' (HTTP {status}): {err_body}"
            )));
        }
        let bytes = resp.bytes().await?;
        Ok(bytes.to_vec())
    }

    async fn upload_file(
        &self,
        access_token: &str,
        existing_file_id: Option<&str>,
        rel_posix: &str,
        sha256: &str,
        mtime_ms: u64,
        bytes: Vec<u8>,
    ) -> Result<DriveRemoteFileRaw> {
        let boundary = format!("operon_drive_{}", Uuid::new_v4().simple());
        let metadata = if existing_file_id.is_some() {
            serde_json::json!({
                "name": rel_posix,
                "appProperties": {
                    "operon_sha256": sha256,
                    "operon_mtime_ms": mtime_ms.to_string(),
                }
            })
        } else {
            serde_json::json!({
                "name": rel_posix,
                "parents": ["appDataFolder"],
                "appProperties": {
                    "operon_sha256": sha256,
                    "operon_mtime_ms": mtime_ms.to_string(),
                }
            })
        };

        let body = build_multipart_related(&boundary, &metadata, &bytes);
        let content_type = format!("multipart/related; boundary={boundary}");
        let base_upload = self.endpoints.upload_url.trim_end_matches('/');

        let req = match existing_file_id {
            Some(file_id) => self
                .http
                .client()
                .patch(format!("{base_upload}/{file_id}?uploadType=multipart")),
            None => self
                .http
                .client()
                .post(format!("{base_upload}?uploadType=multipart")),
        };

        let resp = req
            .bearer_auth(access_token)
            .header(reqwest::header::CONTENT_TYPE, content_type)
            .body(body)
            .send()
            .await?;
        let status = resp.status();
        let resp_body = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(OperonError::Session(format!(
                "Google Drive upload failed for '{rel_posix}' (HTTP {status}): {resp_body}"
            )));
        }
        serde_json::from_str(&resp_body).map_err(|e| OperonError::json("Drive upload response", e))
    }

    async fn delete_remote_file(&self, access_token: &str, file_id: &str) -> Result<()> {
        let base = self.endpoints.files_url.trim_end_matches('/');
        let url = format!("{base}/{file_id}");
        let resp = self
            .http
            .client()
            .delete(&url)
            .bearer_auth(access_token)
            .send()
            .await?;
        let status = resp.status();
        if !status.is_success() && status != reqwest::StatusCode::NOT_FOUND {
            let body = resp.text().await.unwrap_or_default();
            return Err(OperonError::Session(format!(
                "Google Drive delete failed for '{file_id}' (HTTP {status}): {body}"
            )));
        }
        Ok(())
    }
}

fn build_multipart_related(
    boundary: &str,
    metadata: &serde_json::Value,
    payload: &[u8],
) -> Vec<u8> {
    let meta_json = serde_json::to_string(metadata).unwrap_or_else(|_| "{}".to_string());
    let mut out = Vec::with_capacity(meta_json.len() + payload.len() + 256);
    out.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    out.extend_from_slice(b"Content-Type: application/json; charset=UTF-8\r\n\r\n");
    out.extend_from_slice(meta_json.as_bytes());
    out.extend_from_slice(format!("\r\n--{boundary}\r\n").as_bytes());
    out.extend_from_slice(b"Content-Type: application/octet-stream\r\n\r\n");
    out.extend_from_slice(payload);
    out.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    out
}

fn collect_syncable_local_files(
    paths: &OperonPaths,
    max_media_bytes: u64,
) -> Result<BTreeMap<String, LocalFileSnapshot>> {
    let mut out = BTreeMap::new();
    let root = paths.root();

    let candidates = [
        (paths.index_json(), "index.json".to_string()),
        (paths.app_config_json(), "config/config.json".to_string()),
        (paths.profile_json(), "config/profile.json".to_string()),
        (
            paths.permissions_json(),
            "config/permissions.json".to_string(),
        ),
        (paths.mcp_json(), "config/mcp.json".to_string()),
        (paths.cron_json(), "config/cron.json".to_string()),
    ];

    for (abs_path, rel_posix) in candidates {
        if abs_path.is_file()
            && let Some(snap) = snapshot_local_file(&abs_path, &rel_posix, max_media_bytes)?
        {
            out.insert(rel_posix, snap);
        }
    }

    for dir in [paths.memory_dir(), paths.sessions_dir()] {
        if dir.is_dir() {
            walk_sync_dir(root, &dir, max_media_bytes, &mut out)?;
        }
    }

    Ok(out)
}

fn walk_sync_dir(
    root: &Path,
    dir: &Path,
    max_media_bytes: u64,
    out: &mut BTreeMap<String, LocalFileSnapshot>,
) -> Result<()> {
    let entries = fs::read_dir(dir).map_err(|e| OperonError::io(dir, e))?;
    for entry_res in entries {
        let entry = entry_res.map_err(|e| OperonError::io(dir, e))?;
        let path = entry.path();
        let file_name = entry.file_name();
        let name_str = file_name.to_string_lossy();

        if name_str.contains(".tmp-") || name_str.contains(".conflict-") {
            continue;
        }
        if path.is_dir() {
            walk_sync_dir(root, &path, max_media_bytes, out)?;
            continue;
        }
        if !path.is_file() {
            continue;
        }

        let Ok(rel) = path.strip_prefix(root) else {
            continue;
        };
        let rel_posix = path_to_posix(rel);
        if !is_valid_sync_relative_path(&rel_posix) {
            continue;
        }
        if let Some(snap) = snapshot_local_file(&path, &rel_posix, max_media_bytes)? {
            out.insert(rel_posix, snap);
        }
    }
    Ok(())
}

fn snapshot_local_file(
    abs_path: &Path,
    rel_posix: &str,
    max_media_bytes: u64,
) -> Result<Option<LocalFileSnapshot>> {
    let meta = fs::metadata(abs_path).map_err(|e| OperonError::io(abs_path, e))?;
    if rel_posix.ends_with(".media") && meta.len() > max_media_bytes {
        return Ok(None);
    }

    let bytes = fs::read(abs_path).map_err(|e| OperonError::io(abs_path, e))?;
    let sha256 = compute_sha256_hex(&bytes);
    let mtime_ms = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0);

    Ok(Some(LocalFileSnapshot {
        abs_path: abs_path.to_path_buf(),
        sha256,
        mtime_ms,
    }))
}

fn is_valid_sync_relative_path(rel_posix: &str) -> bool {
    if rel_posix.is_empty()
        || rel_posix.contains("..")
        || rel_posix.contains('\\')
        || rel_posix.contains(".tmp-")
        || rel_posix.contains(".conflict-")
    {
        return false;
    }

    if rel_posix == "index.json" {
        return true;
    }

    if matches!(
        rel_posix,
        "config/config.json"
            | "config/profile.json"
            | "config/permissions.json"
            | "config/mcp.json"
            | "config/cron.json"
    ) {
        return true;
    }

    if rel_posix.starts_with("memory/") && rel_posix.ends_with(".md") {
        return true;
    }

    if (rel_posix.starts_with("sessions/research/")
        || rel_posix.starts_with("sessions/work/")
        || rel_posix.starts_with("sessions/connectors/"))
        && (rel_posix.ends_with(".json") || rel_posix.ends_with(".media"))
    {
        return true;
    }

    false
}

fn path_to_posix(path: &Path) -> String {
    path.components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn resolve_relative_posix(root: &Path, rel_posix: &str) -> Result<PathBuf> {
    if !is_valid_sync_relative_path(rel_posix) {
        return Err(OperonError::Validation(format!(
            "rejected unsafe Drive sync path: '{rel_posix}'"
        )));
    }
    let mut out = root.to_path_buf();
    for seg in rel_posix.split('/') {
        out.push(seg);
    }
    Ok(out)
}

fn build_conflict_backup_path(abs_path: &Path, unix_ts: u64) -> PathBuf {
    let file_name = abs_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    let backup_name = format!("{file_name}.conflict-{unix_ts}");
    match abs_path.parent() {
        Some(parent) => parent.join(backup_name),
        None => PathBuf::from(backup_name),
    }
}

async fn read_file_bytes_locked(locks: &PathLockRegistry, path: &Path) -> Result<Vec<u8>> {
    let mutex = locks.lock_for(path);
    let _guard = mutex.lock().await;
    let owned = path.to_path_buf();
    tokio::task::spawn_blocking(move || fs::read(&owned).map_err(|e| OperonError::io(&owned, e)))
        .await
        .map_err(|e| OperonError::Session(format!("blocking read task failed: {e}")))?
}

async fn remove_file_locked(locks: &PathLockRegistry, path: &Path) -> Result<()> {
    let mutex = locks.lock_for(path);
    let _guard = mutex.lock().await;
    let owned = path.to_path_buf();
    tokio::task::spawn_blocking(move || -> Result<()> {
        if owned.exists() {
            fs::remove_file(&owned).map_err(|e| OperonError::io(&owned, e))?;
        }
        Ok(())
    })
    .await
    .map_err(|e| OperonError::Session(format!("blocking delete task failed: {e}")))?
}

fn compute_sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn parse_rfc3339_ms(raw: &str) -> Option<u64> {
    let dt = DateTime::parse_from_rfc3339(raw).ok()?;
    let ms = dt.timestamp_millis();
    u64::try_from(ms).ok()
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::atomic::{atomic_write_bytes, atomic_write_str};
    use crate::config::bootstrap_operon_dir;
    use crate::config::schema::GoogleAccountProfile;
    use crate::sync::oauth::{GoogleOAuthEndpoints, MemoryTokenStore, OAuthBrowserLauncher};
    use std::sync::Mutex as StdMutex;
    use std::time::Duration;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    struct TempEnv {
        dir: PathBuf,
        config: ConfigStore,
    }
    impl TempEnv {
        fn new(label: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("operon-drive-{label}-{}", Uuid::new_v4()));
            let paths = OperonPaths::from_root(&dir);
            bootstrap_operon_dir(&paths).expect("bootstrap");
            Self {
                dir,
                config: ConfigStore::new(paths),
            }
        }
    }
    impl Drop for TempEnv {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    struct DummyBrowser;
    impl OAuthBrowserLauncher for DummyBrowser {
        fn open_url(&self, _url: &str) -> Result<()> {
            Ok(())
        }
    }

    #[derive(Clone)]
    struct MockDriveEntry {
        id: String,
        name: String,
        bytes: Vec<u8>,
        mtime_ms: u64,
    }

    async fn spawn_mock_drive_and_oauth() -> (
        String,
        String,
        Arc<StdMutex<BTreeMap<String, MockDriveEntry>>>,
    ) {
        let drive_db: Arc<StdMutex<BTreeMap<String, MockDriveEntry>>> =
            Arc::new(StdMutex::new(BTreeMap::new()));
        let db_clone = Arc::clone(&drive_db);

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let db = Arc::clone(&db_clone);
                tokio::spawn(async move {
                    let mut raw = Vec::new();
                    let mut buf = [0_u8; 8192];
                    let mut hend = None;
                    let mut content_len = 0_usize;
                    let mut content_type = String::new();

                    loop {
                        let n = sock.read(&mut buf).await.unwrap_or(0);
                        if n == 0 {
                            break;
                        }
                        raw.extend_from_slice(&buf[..n]);
                        if hend.is_none()
                            && let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n")
                        {
                            hend = Some(pos + 4);
                            let head = String::from_utf8_lossy(&raw[..pos + 4]);
                            for line in head.lines() {
                                if let Some((k, v)) = line.split_once(':') {
                                    if k.trim().eq_ignore_ascii_case("content-length") {
                                        content_len = v.trim().parse().unwrap_or(0);
                                    } else if k.trim().eq_ignore_ascii_case("content-type") {
                                        content_type = v.trim().to_string();
                                    }
                                }
                            }
                        }
                        if let Some(h) = hend
                            && raw.len() >= h + content_len
                        {
                            break;
                        }
                    }

                    let hend = hend.unwrap_or(raw.len());
                    let head_str = String::from_utf8_lossy(&raw[..hend]);
                    let first_line = head_str.lines().next().unwrap_or("");
                    let mut parts = first_line.split_whitespace();
                    let method = parts.next().unwrap_or("GET");
                    let target = parts.next().unwrap_or("/");
                    let body_bytes = &raw[hend..raw.len().min(hend + content_len)];

                    let (status, resp_bytes): (&str, Vec<u8>) = if method == "POST"
                        && target.starts_with("/oauth/token")
                    {
                        let json = serde_json::json!({
                            "access_token": "mock_drive_access_tok",
                            "id_token": "mock_id_tok",
                            "expires_in": 3600
                        })
                        .to_string();
                        ("200 OK", json.into_bytes())
                    } else if method == "GET" && target.starts_with("/drive/v3/files?") {
                        let guard = db.lock().unwrap();
                        let files: Vec<_> = guard
                            .values()
                            .map(|e| {
                                let sha = compute_sha256_hex(&e.bytes);
                                serde_json::json!({
                                    "id": e.id,
                                    "name": e.name,
                                    "sha256Checksum": sha,
                                    "appProperties": {
                                        "operon_sha256": sha,
                                        "operon_mtime_ms": e.mtime_ms.to_string()
                                    }
                                })
                            })
                            .collect();
                        (
                            "200 OK",
                            serde_json::json!({ "files": files })
                                .to_string()
                                .into_bytes(),
                        )
                    } else if method == "GET" && target.starts_with("/drive/v3/files/") {
                        let id_part = target
                            .trim_start_matches("/drive/v3/files/")
                            .split('?')
                            .next()
                            .unwrap_or("");
                        let guard = db.lock().unwrap();
                        if let Some(entry) = guard.get(id_part) {
                            ("200 OK", entry.bytes.clone())
                        } else {
                            ("404 Not Found", b"{}".to_vec())
                        }
                    } else if (method == "POST" || method == "PATCH")
                        && target.starts_with("/upload/drive/v3/files")
                    {
                        let boundary = content_type.split("boundary=").nth(1).unwrap_or("").trim();
                        let (meta_val, file_bytes) = parse_mock_multipart(boundary, body_bytes);
                        let name = meta_val["name"].as_str().unwrap_or("").to_string();
                        let mtime_ms = meta_val["appProperties"]["operon_mtime_ms"]
                            .as_str()
                            .and_then(|s| s.parse::<u64>().ok())
                            .unwrap_or(1000);
                        let id = if method == "PATCH" {
                            target
                                .trim_start_matches("/upload/drive/v3/files/")
                                .split('?')
                                .next()
                                .unwrap_or("")
                                .to_string()
                        } else {
                            format!("drv_{}", Uuid::new_v4().simple())
                        };
                        let sha = compute_sha256_hex(&file_bytes);
                        db.lock().unwrap().insert(
                            id.clone(),
                            MockDriveEntry {
                                id: id.clone(),
                                name: name.clone(),
                                bytes: file_bytes,
                                mtime_ms,
                            },
                        );
                        (
                            "200 OK",
                            serde_json::json!({
                                "id": id,
                                "name": name,
                                "sha256Checksum": sha
                            })
                            .to_string()
                            .into_bytes(),
                        )
                    } else if method == "DELETE" && target.starts_with("/drive/v3/files/") {
                        let id_part = target.trim_start_matches("/drive/v3/files/");
                        db.lock().unwrap().remove(id_part);
                        ("204 No Content", Vec::new())
                    } else {
                        ("404 Not Found", b"{}".to_vec())
                    };

                    let header = format!(
                        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        resp_bytes.len()
                    );
                    let _ = sock.write_all(header.as_bytes()).await;
                    let _ = sock.write_all(&resp_bytes).await;
                });
            }
        });

        (
            format!("http://{addr}/oauth/token"),
            format!("http://{addr}"),
            drive_db,
        )
    }

    fn parse_mock_multipart(boundary: &str, body: &[u8]) -> (serde_json::Value, Vec<u8>) {
        let marker = format!("--{boundary}").into_bytes();
        let mut positions = Vec::new();
        let mut i = 0;
        while i + marker.len() <= body.len() {
            if &body[i..i + marker.len()] == marker.as_slice() {
                positions.push(i);
                i += marker.len();
            } else {
                i += 1;
            }
        }
        let mut meta = serde_json::Value::Null;
        let mut payload = Vec::new();
        for w in positions.windows(2) {
            let part = &body[w[0] + marker.len()..w[1]];
            if let Some(hdr_end) = part.windows(4).position(|x| x == b"\r\n\r\n") {
                let raw_data = &part[hdr_end + 4..];
                let trimmed = raw_data.strip_suffix(b"\r\n").unwrap_or(raw_data);
                if meta.is_null() {
                    meta = serde_json::from_slice(trimmed).unwrap_or(serde_json::Value::Null);
                } else {
                    payload = trimmed.to_vec();
                }
            }
        }
        (meta, payload)
    }

    #[tokio::test]
    async fn scope_matrix_excludes_workspace_local_files_and_oversized_media() {
        let env = TempEnv::new("scope");
        let paths = env.config.paths();

        atomic_write_str(&paths.workspace_dir().join("secret.txt"), "local only").unwrap();
        atomic_write_str(&paths.device_local_json(), "{}").unwrap();
        atomic_write_str(&paths.sync_state_local_json(), "{}").unwrap();
        atomic_write_str(&paths.memory_dir().join("notes.md"), "# Note\n").unwrap();
        atomic_write_str(&paths.memory_dir().join("notes.md.conflict-1"), "old").unwrap();

        let small_media = paths.research_sessions_dir().join("res_1/med_small.media");
        let big_media = paths.research_sessions_dir().join("res_1/med_big.media");
        atomic_write_bytes(&small_media, b"12345").unwrap();
        atomic_write_bytes(&big_media, &vec![7_u8; 2048]).unwrap();

        let collected = collect_syncable_local_files(paths, 1024).unwrap();
        assert!(collected.contains_key("index.json"));
        assert!(collected.contains_key("config/profile.json"));
        assert!(collected.contains_key("memory/notes.md"));
        assert!(collected.contains_key("sessions/research/res_1/med_small.media"));
        assert!(!collected.contains_key("sessions/research/res_1/med_big.media"));
        assert!(!collected.keys().any(|k| k.starts_with("workspace/")));
        assert!(!collected.keys().any(|k| k.contains("device.local")));
        assert!(!collected.keys().any(|k| k.contains(".conflict-")));
    }

    #[tokio::test]
    async fn bidirectional_drive_sync_uploads_downloads_and_creates_conflict_backup() {
        let env_a = TempEnv::new("dev-a");
        let env_b = TempEnv::new("dev-b");
        let (token_url, base_url, _db) = spawn_mock_drive_and_oauth().await;

        let setup_mgr = |cfg: ConfigStore| {
            let http = ProviderHttpClient::new();
            let auth = Arc::new(GoogleAuthManager::new(
                cfg.clone(),
                http.clone(),
                Arc::new(MemoryTokenStore::new(Some("mock_refresh".into()))),
                Arc::new(DummyBrowser),
                GoogleOAuthEndpoints {
                    token_url: token_url.clone(),
                    ..GoogleOAuthEndpoints::default()
                },
            ));
            DriveSyncEngine::new(
                cfg,
                auth,
                http,
                DriveEndpoints {
                    files_url: format!("{base_url}/drive/v3/files"),
                    upload_url: format!("{base_url}/upload/drive/v3/files"),
                },
            )
        };

        for cfg in [&env_a.config, &env_b.config] {
            let mut app = cfg.load_app().await.unwrap();
            app.sync.google_client_id = "cid".into();
            cfg.save_app(app).await.unwrap();
            let mut prof = cfg.load_profile_raw().await.unwrap();
            prof.google_account = Some(GoogleAccountProfile {
                sub: "sub_1".into(),
                email: "u@example.com".into(),
                name: "User".into(),
                avatar_url: String::new(),
            });
            cfg.save_profile(prof).await.unwrap();
        }

        // Device A writes a memory note and pushes to Drive.
        atomic_write_str(
            &env_a.config.paths().memory_dir().join("topic.md"),
            "Version from A",
        )
        .unwrap();
        let sync_a = setup_mgr(env_a.config.clone());
        let res_a = sync_a.sync_now().await.expect("sync A");
        assert!(res_a.uploaded >= 1);

        // Device B syncs and receives `memory/topic.md` from Drive.
        let sync_b = setup_mgr(env_b.config.clone());
        assert!(!sync_b.is_within_remote_apply_cooldown(Duration::from_secs(2)));
        let res_b = sync_b.sync_now().await.expect("sync B");
        assert!(res_b.downloaded >= 1 || res_b.conflicts >= 1);
        assert!(sync_b.is_within_remote_apply_cooldown(Duration::from_secs(2)));
        let b_topic =
            fs::read_to_string(env_b.config.paths().memory_dir().join("topic.md")).unwrap();
        assert_eq!(b_topic, "Version from A");

        // Offline conflicting edits on both A and B -> newer B edit wins + `.conflict-<ts>` backup on A!
        atomic_write_str(
            &env_a.config.paths().memory_dir().join("topic.md"),
            "Offline edit A",
        )
        .unwrap();
        tokio::time::sleep(Duration::from_millis(25)).await;
        atomic_write_str(
            &env_b.config.paths().memory_dir().join("topic.md"),
            "Newer offline edit B",
        )
        .unwrap();

        sync_b.sync_now().await.expect("sync B pushes newer edit");
        let conflict_res = sync_a.sync_now().await.expect("sync A detects conflict");
        assert!(conflict_res.conflicts >= 1);

        let canonical_a =
            fs::read_to_string(env_a.config.paths().memory_dir().join("topic.md")).unwrap();
        assert_eq!(canonical_a, "Newer offline edit B");

        let has_backup = fs::read_dir(env_a.config.paths().memory_dir())
            .unwrap()
            .filter_map(|e| e.ok())
            .any(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("topic.md.conflict-")
            });
        assert!(has_backup, "expected topic.md.conflict-<ts> backup file");
    }
}
