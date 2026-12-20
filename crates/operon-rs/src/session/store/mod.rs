//! Atomic per-session bundle persistence under `~/.operon/sessions/` and `index.json`
//! synchronization.
//!
//! How it connects:
//! - Uses `config::ConfigStore`, `config::OperonPaths`, and `config::atomic` for crash-safe
//!   `.tmp-<uuid>` -> `sync_all()` -> `rename` updates and SHA-256 `content_hash` tracking.
//! - Delegates specialized bundle operations to `work`, `research`, `subagent`, `media`,
//!   and `history` submodules.

pub mod activity;
pub mod history;
pub mod media;
pub mod research;
pub mod subagent;
pub mod work;

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use chrono::Utc;
use ulid::Ulid;

use crate::config::atomic::{
    PathLockRegistry, atomic_write_json, read_json_locked, read_json_sync, write_bytes_locked,
};
use crate::config::schema::{
    HostKind, IndexManifest, SessionMode, SessionSummary, compute_content_hash,
};
use crate::config::{ConfigStore, OperonPaths};
use crate::context::types::{
    MessageRole, SESSION_BUNDLE_SCHEMA_VERSION, SessionBundle, SessionContextState, SessionMessage,
};
use crate::error::{OperonError, Result};
use crate::providers::catalog::lookup_model_spec;
use crate::providers::model::DEFAULT_FALLBACK_CONTEXT_WINDOW;
use crate::session::runner::prompt::build_initial_snapshot;

pub use history::{FeedbackUpdateResult, fork_session, rollback_session, set_message_feedback};

/// Options accepted when creating a new persistent session bundle.
#[derive(Debug, Clone)]
pub struct CreateSessionRequest {
    /// Operational mode (`work` or `research`).
    pub mode: SessionMode,
    /// Originating UI surface (`None` for connector/cron sessions).
    pub host: Option<HostKind>,
    /// Associated project/default workspace directory (`None` for Research or standalone Work).
    pub workspace_dir: Option<String>,
    /// Optional explicit initial title (defaults to `"New Conversation"` / `"New Research"`).
    pub title: Option<String>,
    /// Optional MCP connector ID (`chn_<ULID>`).
    pub connector_id: Option<String>,
}

/// Async, lock-serialized session store backed by `~/.operon/sessions/` and `~/.operon/index.json`.
#[derive(Debug, Clone)]
pub struct SessionStore {
    config: ConfigStore,
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    mcp_sessions: Arc<std::sync::Mutex<std::collections::HashMap<String, SharedMcp>>>,
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    task_sessions: Arc<
        std::sync::Mutex<
            std::collections::HashMap<String, crate::tools::shell::tasks::SharedTaskRegistry>,
        >,
    >,
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
type SharedMcp = Arc<tokio::sync::Mutex<crate::tools::session_tools::mcp::TurnMcp>>;

impl SessionStore {
    /// Creates a [`SessionStore`] backed by `config` (sharing its `OperonPaths` and `PathLockRegistry`).
    #[must_use]
    pub fn new(config: ConfigStore) -> Self {
        Self {
            config,
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            mcp_sessions: Default::default(),
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            task_sessions: Default::default(),
        }
    }

    /// Clones of this store share live clients. Hold the individual session's
    /// lock during a turn so a replacement turn cannot race its saved selection.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pub fn session_mcp(&self, id: &str) -> SharedMcp {
        self.mcp_sessions
            .lock()
            .expect("MCP session cache lock")
            .entry(id.to_owned())
            .or_default()
            .clone()
    }

    /// Returns the per-session background shell [`TaskRegistry`], creating one lazily.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pub fn session_tasks(&self, id: &str) -> crate::tools::shell::tasks::SharedTaskRegistry {
        self.task_sessions
            .lock()
            .expect("Task session cache lock")
            .entry(id.to_owned())
            .or_default()
            .clone()
    }

    /// Returns the shared [`ConfigStore`].
    #[must_use]
    pub fn config(&self) -> &ConfigStore {
        &self.config
    }

    /// Returns the resolved [`OperonPaths`].
    #[must_use]
    pub fn paths(&self) -> &OperonPaths {
        self.config.paths()
    }

    /// Returns the shared [`PathLockRegistry`].
    #[must_use]
    pub fn locks(&self) -> &Arc<PathLockRegistry> {
        self.config.locks()
    }

    /// Counts visible conversational messages (`user` + `assistant`) for `index.json.message_count`.
    #[must_use]
    pub fn count_visible_messages(messages: &[SessionMessage]) -> usize {
        messages
            .iter()
            .filter(|m| matches!(m.role, MessageRole::User | MessageRole::Assistant))
            .count()
    }

    /// Resolves the directory containing `<session-id>.json` and its sidecars.
    #[must_use]
    pub fn session_dir_for_bundle(&self, bundle: &SessionBundle) -> PathBuf {
        self.paths()
            .session_dir(&bundle.id, bundle.mode, bundle.connector_id.as_deref())
    }

    /// Resolves the JSON file path for a [`SessionSummary`].
    #[must_use]
    pub fn bundle_json_path(&self, summary: &SessionSummary) -> PathBuf {
        self.paths()
            .session_dir(&summary.id, summary.mode, summary.connector_id.as_deref())
            .join(format!("{}.json", summary.id))
    }

    /// Lists sessions from `index.json` filtered by optional `mode` and search `query`.
    pub async fn list_sessions(
        &self,
        mode: Option<SessionMode>,
        query: Option<&str>,
    ) -> Result<Vec<SessionSummary>> {
        let manifest = self.config.load_index().await?;
        let needle = query.map(str::trim).unwrap_or("").to_ascii_lowercase();

        let mut filtered: Vec<SessionSummary> = manifest
            .sessions
            .into_iter()
            .filter(|s| {
                if let Some(m) = mode
                    && s.mode != m
                {
                    return false;
                }
                if !needle.is_empty() {
                    let title_hit = s.title.to_ascii_lowercase().contains(&needle);
                    let ws_hit = s
                        .workspace_dir
                        .as_deref()
                        .is_some_and(|w| w.to_ascii_lowercase().contains(&needle));
                    return title_hit || ws_hit;
                }
                true
            })
            .collect();

        // Keep pinned sessions first, then newest `updated_at` first.
        filtered.sort_by(|a, b| {
            b.pinned
                .cmp(&a.pinned)
                .then_with(|| b.updated_at.cmp(&a.updated_at))
        });

        Ok(filtered)
    }

    /// Creates a new persistent session bundle and prepends its summary to `index.json`.
    pub async fn create_session(&self, req: CreateSessionRequest) -> Result<SessionSummary> {
        self.create_session_with_peer(req, None).await
    }

    /// Record the originating sender when creating an inbound connector bundle.
    pub(crate) async fn create_session_with_peer(
        &self,
        req: CreateSessionRequest,
        connector_peer_id: Option<String>,
    ) -> Result<SessionSummary> {
        let prefix = if req.connector_id.is_some() {
            "chn"
        } else if req.mode == SessionMode::Research {
            "res"
        } else {
            "wrk"
        };
        let session_id = format!("{prefix}_{}", Ulid::new());
        let workspace_dir = match req.mode {
            SessionMode::Research => None,
            SessionMode::Work => req
                .workspace_dir
                .map(|s| crate::policy::strip_verbatim_str(s.trim()))
                .filter(|s| !s.is_empty())
                .map(|raw| {
                    // Canonicalize real local directories (excluding `~` shorthand) so Windows
                    // drive-letter casing from VS Code (`d:\repo`) matches Desktop (`D:\repo`).
                    if !raw.starts_with('~')
                        && let Ok(expanded) = self.paths().expand_tilde(&raw)
                        && expanded.exists()
                        && let Ok(canon) = crate::policy::canonicalize_with_ancestor(&expanded)
                    {
                        return canon.to_string_lossy().into_owned();
                    }
                    raw
                }),
        };

        // In VS Code, any newly started project session automatically adds its workspace folder
        // to `permissions.json -> allowed_directories` before capturing `initial_snapshot`.
        if req.host == Some(HostKind::VsCode)
            && req.mode == SessionMode::Work
            && let Some(ws) = workspace_dir.as_deref()
        {
            self.config.add_allowed_directory(ws).await?;
        }

        let title = req
            .title
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| match req.mode {
                SessionMode::Research => "New Research".to_string(),
                SessionMode::Work => "New Conversation".to_string(),
            });

        let (profile, permissions) = tokio::try_join!(
            self.config.load_profile_raw(),
            self.config.load_permissions()
        )?;

        let (default_provider, default_model) = match req.mode {
            SessionMode::Research => (
                profile.defaults.research_provider,
                profile.defaults.research_model,
            ),
            SessionMode::Work => (profile.defaults.work_provider, profile.defaults.work_model),
        };
        let provider_opt = (!default_provider.trim().is_empty()).then_some(default_provider);
        let model_opt = (!default_model.trim().is_empty()).then_some(default_model);

        let context_window_limit = model_opt
            .as_deref()
            .and_then(lookup_model_spec)
            .map(|s| s.context_window)
            .unwrap_or(DEFAULT_FALLBACK_CONTEXT_WINDOW);

        let snapshot = build_initial_snapshot(
            self.paths(),
            &permissions,
            req.mode,
            workspace_dir.as_deref(),
        );
        let now = snapshot.captured_at.clone();

        let compaction_threshold_ratio = self
            .config
            .load_app()
            .await
            .map(|app| app.behavior.compaction_threshold_ratio)
            .ok()
            .filter(|r| r.is_finite() && (0.1..=1.0).contains(r))
            .unwrap_or(crate::context::types::DEFAULT_COMPACTION_THRESHOLD_RATIO);

        let bundle = SessionBundle {
            version: SESSION_BUNDLE_SCHEMA_VERSION,
            id: session_id.clone(),
            title: title.clone(),
            mode: req.mode,
            host: req.host,
            connector_id: req.connector_id.clone(),
            connector_peer_id,
            mcp_server_ids: Default::default(),
            parent_session_id: None,
            forked_from: None,
            workspace_dir: workspace_dir.clone(),
            provider: provider_opt,
            model: model_opt,
            created_at: now.clone(),
            updated_at: now.clone(),
            todos: (req.mode == SessionMode::Work).then(Vec::new),
            context: SessionContextState {
                context_window_limit,
                compaction_threshold_ratio,
                ..SessionContextState::default()
            },
            initial_snapshot: Some(snapshot),
            sources: (req.mode == SessionMode::Research).then(Vec::new),
            messages: Vec::new(),
        };

        let bytes = self.write_bundle_only(&bundle).await?;
        let summary = SessionSummary {
            id: session_id,
            mode: bundle.mode,
            connector_id: bundle.connector_id.clone(),
            title,
            host: bundle.host,
            workspace_dir,
            created_at: now.clone(),
            updated_at: now,
            message_count: 0,
            pinned: false,
            content_hash: compute_content_hash(&bytes),
        };

        self.insert_summary_in_index(summary.clone()).await?;
        Ok(summary)
    }

    /// Loads a full [`SessionBundle`] by `session_id` (supporting `res_`, `wrk_`, `chn_`,
    /// and isolated `sub_<ULID>` subagent traces).
    pub async fn load_bundle(&self, session_id: &str) -> Result<SessionBundle> {
        let trimmed = session_id.trim();
        if trimmed.is_empty() {
            return Err(OperonError::Validation(
                "session_id must not be empty".to_string(),
            ));
        }

        if trimmed.starts_with("sub_") {
            let paths = self.paths().clone();
            let id_owned = trimmed.to_string();
            let maybe_path = tokio::task::spawn_blocking(move || {
                subagent::find_subagent_bundle_path(&paths, &id_owned)
            })
            .await
            .map_err(|e| OperonError::Session(format!("subagent lookup failed: {e}")))?;

            if let Some(sub_path) = maybe_path {
                return read_json_locked(self.locks(), &sub_path).await;
            }
            return Err(OperonError::NotFound(format!(
                "subagent session not found: '{trimmed}'"
            )));
        }

        let summary = self.find_summary(trimmed).await?;
        let path = self.bundle_json_path(&summary);
        if !path.is_file() {
            return Err(OperonError::NotFound(format!(
                "session bundle file missing for '{trimmed}'"
            )));
        }
        read_json_locked(self.locks(), &path).await
    }

    /// Writes `bundle` atomically without touching `index.json`, returning the serialized bytes.
    pub async fn write_bundle_only(&self, bundle: &SessionBundle) -> Result<Vec<u8>> {
        let path = self
            .session_dir_for_bundle(bundle)
            .join(format!("{}.json", bundle.id));
        let mut bytes = serde_json::to_vec_pretty(bundle)
            .map_err(|e| OperonError::json(path.display().to_string(), e))?;
        bytes.push(b'\n');
        write_bytes_locked(self.locks(), &path, bytes.clone()).await?;
        Ok(bytes)
    }

    /// Writes `bundle` atomically and synchronizes `title`, `workspace_dir`, `message_count`,
    /// `updated_at`, and `content_hash` in `~/.operon/index.json`.
    pub async fn save_bundle_and_sync_index(
        &self,
        bundle: &SessionBundle,
    ) -> Result<SessionSummary> {
        let bytes = self.write_bundle_only(bundle).await?;
        let hash = compute_content_hash(&bytes);
        let msg_count = Self::count_visible_messages(&bundle.messages);
        let bundle_id = bundle.id.clone();
        let next_title = bundle.title.clone();
        let next_ws = bundle.workspace_dir.clone();
        let next_updated = bundle.updated_at.clone();

        self.mutate_index(move |manifest| {
            let entry = manifest
                .sessions
                .iter_mut()
                .find(|s| s.id == bundle_id)
                .ok_or_else(|| {
                    OperonError::NotFound(format!("session '{bundle_id}' missing from index.json"))
                })?;
            entry.title = next_title;
            entry.workspace_dir = next_ws;
            entry.message_count = msg_count;
            entry.updated_at = next_updated;
            entry.content_hash = hash;
            Ok(entry.clone())
        })
        .await
    }

    /// Inserts a new [`SessionSummary`] at the top of `index.json` under the index lock.
    pub async fn insert_summary_in_index(&self, summary: SessionSummary) -> Result<()> {
        self.mutate_index(move |manifest| {
            manifest.sessions.retain(|s| s.id != summary.id);
            manifest.sessions.insert(0, summary);
            Ok(())
        })
        .await
    }

    /// Renames `session_id` in both `<session-id>.json` and `index.json`.
    pub async fn rename_session(&self, session_id: &str, title: &str) -> Result<SessionSummary> {
        let trimmed = title.trim();
        if trimmed.is_empty() {
            return Err(OperonError::Validation(
                "session title must not be empty".to_string(),
            ));
        }
        let mut bundle = self.load_bundle(session_id).await?;
        bundle.title = trimmed.to_string();
        bundle.updated_at = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        self.save_bundle_and_sync_index(&bundle).await
    }

    /// Pins or unpins `session_id` in `index.json`.
    pub async fn pin_session(&self, session_id: &str, pinned: bool) -> Result<SessionSummary> {
        let target = session_id.trim().to_string();
        let now = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        self.mutate_index(move |manifest| {
            let entry = manifest
                .sessions
                .iter_mut()
                .find(|s| s.id == target)
                .ok_or_else(|| OperonError::NotFound(format!("session '{target}' not found")))?;
            entry.pinned = pinned;
            entry.updated_at = now;
            Ok(entry.clone())
        })
        .await
    }

    /// Moves a Work session between standalone (`None`) and a project `workspace_dir`.
    pub async fn move_session(
        &self,
        session_id: &str,
        workspace_dir: Option<String>,
    ) -> Result<SessionSummary> {
        let mut bundle = self.load_bundle(session_id).await?;
        if bundle.mode != SessionMode::Work {
            return Err(OperonError::Validation(
                "only Work sessions can be assigned to a workspace_dir".to_string(),
            ));
        }
        let normalized = workspace_dir
            .map(|w| w.trim().to_string())
            .filter(|w| !w.is_empty());

        bundle.workspace_dir = normalized.clone();
        if let Some(snap) = &mut bundle.initial_snapshot {
            let perms = self.config.load_permissions().await?;
            *snap =
                build_initial_snapshot(self.paths(), &perms, bundle.mode, normalized.as_deref());
        }
        bundle.updated_at = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        self.save_bundle_and_sync_index(&bundle).await
    }

    /// Permanently deletes a session bundle directory and removes it from `index.json`.
    pub async fn delete_session(&self, session_id: &str) -> Result<()> {
        let target = session_id.trim().to_string();
        let removed: SessionSummary = self
            .mutate_index(move |manifest| {
                let pos = manifest
                    .sessions
                    .iter()
                    .position(|s| s.id == target)
                    .ok_or_else(|| {
                        OperonError::NotFound(format!("session '{target}' not found"))
                    })?;
                Ok(manifest.sessions.remove(pos))
            })
            .await?;

        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        {
            self.mcp_sessions
                .lock()
                .expect("MCP session cache lock")
                .remove(&removed.id);
            let maybe_tasks = self
                .task_sessions
                .lock()
                .expect("Task session cache lock")
                .remove(&removed.id);
            if let Some(tasks) = maybe_tasks {
                tasks.lock().await.kill_all().await;
            }
        }

        let dir =
            self.paths()
                .session_dir(&removed.id, removed.mode, removed.connector_id.as_deref());
        tokio::task::spawn_blocking(move || -> Result<()> {
            if dir.exists() {
                fs::remove_dir_all(&dir).map_err(|e| OperonError::io(&dir, e))?;
            }
            Ok(())
        })
        .await
        .map_err(|e| OperonError::Session(format!("session delete task failed: {e}")))??;

        Ok(())
    }

    async fn find_summary(&self, session_id: &str) -> Result<SessionSummary> {
        let manifest = self.config.load_index().await?;
        manifest
            .sessions
            .into_iter()
            .find(|s| s.id == session_id)
            .ok_or_else(|| OperonError::NotFound(format!("session not found: '{session_id}'")))
    }

    /// Performs an atomic read-modify-write on `index.json` while holding its async lock,
    /// ensuring concurrent sessions never clobber each other's updates.
    async fn mutate_index<F, R>(&self, mutator: F) -> Result<R>
    where
        F: FnOnce(&mut IndexManifest) -> Result<R> + Send + 'static,
        R: Send + 'static,
    {
        let index_path = self.paths().index_json();
        let mutex = self.locks().lock_for(&index_path);
        let _guard = mutex.lock().await;

        tokio::task::spawn_blocking(move || -> Result<R> {
            let mut manifest: IndexManifest = read_json_sync(&index_path)?;
            let outcome = mutator(&mut manifest)?;
            manifest.updated_at = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
            atomic_write_json(&index_path, &manifest)?;
            Ok(outcome)
        })
        .await
        .map_err(|e| OperonError::Session(format!("index update task failed: {e}")))?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::bootstrap_operon_dir;
    use crate::context::types::{ContentBlock, MessageFeedbackValue, MessageKind, MessageUsage};
    use base64::Engine as _;
    use uuid::Uuid;

    struct TempSessionEnv {
        dir: PathBuf,
        store: SessionStore,
    }
    impl TempSessionEnv {
        fn new(label: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("operon-sess-{label}-{}", Uuid::new_v4()));
            let paths = OperonPaths::from_root(&dir);
            bootstrap_operon_dir(&paths).unwrap();
            Self {
                dir,
                store: SessionStore::new(ConfigStore::new(paths)),
            }
        }
    }
    impl Drop for TempSessionEnv {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    #[tokio::test]
    async fn creates_updates_rolls_back_forks_and_deletes_sessions_with_media() {
        let env = TempSessionEnv::new("lifecycle");
        let summary = env
            .store
            .create_session(CreateSessionRequest {
                mode: SessionMode::Work,
                host: Some(HostKind::Desktop),
                workspace_dir: Some("~/.operon/workspace".into()),
                title: None,
                connector_id: None,
            })
            .await
            .unwrap();
        assert!(summary.id.starts_with("wrk_"));

        let mut bundle = env.store.load_bundle(&summary.id).await.unwrap();
        let sess_dir = env.store.session_dir_for_bundle(&bundle);
        let b64 = base64::engine::general_purpose::STANDARD.encode(b"fake-png-bytes");
        let media_ref = media::save_media_attachment(
            env.store.locks(),
            &sess_dir,
            "shot.png",
            "image/png",
            &b64,
        )
        .await
        .unwrap();
        let media_id = match &media_ref {
            ContentBlock::MediaRef { media_id, .. } => media_id.clone(),
            _ => panic!("expected media_ref"),
        };

        bundle.messages = vec![
            SessionMessage {
                id: "m_ts1".into(),
                role: MessageRole::System,
                kind: MessageKind::TurnTimestamp,
                timestamp: "2026-12-09T10:00:00Z".into(),
                provider: None,
                model: None,
                feedback: None,
                feedback_updated_at: None,
                usage: None,
                work_spans: None,
                cited_source_indices: None,
                compaction: None,
                content: vec![ContentBlock::Text {
                    text: "> ts 1".into(),
                }],
            },
            SessionMessage {
                id: "m_u1".into(),
                role: MessageRole::User,
                kind: MessageKind::Message,
                timestamp: "2026-12-09T10:00:00Z".into(),
                provider: None,
                model: None,
                feedback: None,
                feedback_updated_at: None,
                usage: None,
                work_spans: None,
                cited_source_indices: None,
                compaction: None,
                content: vec![ContentBlock::Text {
                    text: "First".into(),
                }],
            },
            SessionMessage {
                id: "m_a1".into(),
                role: MessageRole::Assistant,
                kind: MessageKind::Message,
                timestamp: "2026-12-09T10:00:02Z".into(),
                provider: Some("openai".into()),
                model: Some("gpt-4o".into()),
                feedback: None,
                feedback_updated_at: None,
                usage: Some(MessageUsage {
                    input_tokens: 120,
                    output_tokens: 15,
                }),
                work_spans: None,
                cited_source_indices: None,
                compaction: None,
                content: vec![ContentBlock::Text {
                    text: "Reply 1".into(),
                }],
            },
            SessionMessage {
                id: "m_ts2".into(),
                role: MessageRole::System,
                kind: MessageKind::TurnTimestamp,
                timestamp: "2026-12-09T10:01:00Z".into(),
                provider: None,
                model: None,
                feedback: None,
                feedback_updated_at: None,
                usage: None,
                work_spans: None,
                cited_source_indices: None,
                compaction: None,
                content: vec![ContentBlock::Text {
                    text: "> ts 2".into(),
                }],
            },
            SessionMessage {
                id: "m_u2".into(),
                role: MessageRole::User,
                kind: MessageKind::Message,
                timestamp: "2026-12-09T10:01:00Z".into(),
                provider: None,
                model: None,
                feedback: None,
                feedback_updated_at: None,
                usage: None,
                work_spans: None,
                cited_source_indices: None,
                compaction: None,
                content: vec![
                    ContentBlock::Text {
                        text: "Second".into(),
                    },
                    media_ref,
                ],
            },
        ];
        let synced = env.store.save_bundle_and_sync_index(&bundle).await.unwrap();
        assert_eq!(synced.message_count, 3);

        // Feedback toggle on `m_a1`.
        let fb = set_message_feedback(
            &env.store,
            &summary.id,
            "m_a1",
            Some(MessageFeedbackValue::Like),
        )
        .await
        .unwrap();
        assert_eq!(fb.feedback, Some(MessageFeedbackValue::Like));

        // Fork full session -> copies `med_*.media` into sibling folder!
        let forked = fork_session(&env.store, &summary.id, None).await.unwrap();
        assert!(forked.title.ends_with("(Fork)"));
        let forked_bundle = env.store.load_bundle(&forked.id).await.unwrap();
        let forked_dir = env.store.session_dir_for_bundle(&forked_bundle);
        assert!(forked_dir.join(format!("{media_id}.media")).is_file());

        // Rollback original session before `m_u2` -> strips `m_ts2` AND deletes orphan `.media`.
        let rolled = rollback_session(&env.store, &summary.id, "m_u2", false)
            .await
            .unwrap();
        assert_eq!(rolled.messages.len(), 3);
        assert_eq!(rolled.context.last_input_tokens, 120);
        assert!(!sess_dir.join(format!("{media_id}.media")).exists());

        // Delete forked session -> removes directory + index entry.
        env.store.delete_session(&forked.id).await.unwrap();
        let remaining = env.store.list_sessions(None, None).await.unwrap();
        assert_eq!(remaining.len(), 1);
    }

    #[tokio::test]
    async fn vscode_project_session_auto_adds_workspace_to_allowed_directories() {
        let env = TempSessionEnv::new("vscode-allow");
        let vs_proj = env.dir.join("vscode-repo");
        let desktop_proj = env.dir.join("desktop-repo");
        fs::create_dir_all(&vs_proj).unwrap();
        fs::create_dir_all(&desktop_proj).unwrap();

        let vs_summary = env
            .store
            .create_session(CreateSessionRequest {
                mode: SessionMode::Work,
                host: Some(HostKind::VsCode),
                workspace_dir: Some(vs_proj.to_string_lossy().into_owned()),
                title: None,
                connector_id: None,
            })
            .await
            .unwrap();

        let canon_vs = crate::policy::canonicalize_with_ancestor(&vs_proj).unwrap();
        let perms = env.store.config().load_permissions().await.unwrap();
        assert!(
            perms
                .allowed_directories
                .iter()
                .any(|d| d == &canon_vs.to_string_lossy()),
            "VS Code project directory should be auto-added to permissions.allowed_directories"
        );
        let vs_bundle = env.store.load_bundle(&vs_summary.id).await.unwrap();
        assert!(
            vs_bundle
                .initial_snapshot
                .unwrap()
                .allowed_directories
                .iter()
                .any(|d| d == &canon_vs.to_string_lossy())
        );

        // Desktop project sessions must NOT auto-mutate `allowed_directories`.
        let _desktop_summary = env
            .store
            .create_session(CreateSessionRequest {
                mode: SessionMode::Work,
                host: Some(HostKind::Desktop),
                workspace_dir: Some(desktop_proj.to_string_lossy().into_owned()),
                title: None,
                connector_id: None,
            })
            .await
            .unwrap();
        let canon_desktop = crate::policy::canonicalize_with_ancestor(&desktop_proj).unwrap();
        let perms_after = env.store.config().load_permissions().await.unwrap();
        assert!(
            !perms_after
                .allowed_directories
                .iter()
                .any(|d| d == &canon_desktop.to_string_lossy())
        );
    }
}
