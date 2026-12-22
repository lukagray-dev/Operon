//! Atomic JSON load/save helpers with cross-OS `allowed_directories` preservation.
//!
//! What this file does:
//! - Provides `ConfigStore`, the high-level async persistence facade over `~/.operon/`.
//! - Preserves foreign-OS entries in `permissions.json -> allowed_directories` verbatim
//!   when saving on any host OS.
//! - Preserves existing raw BYOK API keys when `save_profile` receives masked placeholders
//!   (`profile_redacted`).
//! - Automatically keeps `permissions.mcp_tools.servers` synchronized with `mcp.json`
//!   (defaulting newly added servers to `ask_all`).
//!
//! How it connects:
//! - Uses `config::atomic` and `config::schema`; called by `policy::approval`, `mcp::registry`,
//!   `providers`, and `operon-bridge` settings handlers.

use std::collections::HashSet;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::error::{OperonError, Result};
use crate::providers::{ApiCredentials, Provider, SecretString};

use super::super::atomic::{PathLockRegistry, read_json_locked, write_json_locked};
use super::super::paths::OperonPaths;
use super::super::schema::{
    APP_CONFIG_SCHEMA_VERSION, AppConfig, CRON_SCHEMA_VERSION, CronConfig,
    DEFAULT_ALLOWED_WORKSPACE, DEFAULT_WORKSPACE_DIR, INDEX_SCHEMA_VERSION, IndexManifest,
    MCP_SCHEMA_VERSION, McpConfig, PERMISSIONS_SCHEMA_VERSION, PROFILE_SCHEMA_VERSION,
    PermissionGroupMode, PermissionsConfig, ProfileConfig, ToolGroupPolicy,
};

/// Full configuration bundle returned by `settings.get` (`docs/RPC-AND-TRANSPORTS.md`).
///
/// Matches `SettingsBundle` in `apps/ui/src/ts/shared/types.ts` 1:1.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SettingsBundle {
    /// Application & UI preferences (`config/config.json`).
    pub app: AppConfig,
    /// Redacted identity, BYOK credentials, defaults & autofill (`config/profile.json`).
    pub profile_redacted: ProfileConfig,
    /// Security rules & directory allowlists (`config/permissions.json`).
    pub permissions: PermissionsConfig,
    /// Unified MCP connectors (`config/mcp.json`).
    pub mcp: McpConfig,
    /// Scheduled jobs (`config/cron.json`).
    pub cron: CronConfig,
}

/// Async, lock-serialized persistence store for `~/.operon/` configuration files.
#[derive(Debug, Clone)]
pub struct ConfigStore {
    paths: OperonPaths,
    locks: Arc<PathLockRegistry>,
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    mcp_descriptions: Arc<crate::tools::session_tools::mcp::list_mcp::Descriptions>,
}

impl ConfigStore {
    /// Creates a new `ConfigStore` using a fresh per-path lock registry.
    #[must_use]
    pub fn new(paths: OperonPaths) -> Self {
        Self {
            paths,
            locks: Arc::new(PathLockRegistry::new()),
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            mcp_descriptions: Arc::default(),
        }
    }

    /// Creates a `ConfigStore` sharing an existing [`PathLockRegistry`] (e.g. with `SessionStore`).
    #[must_use]
    pub fn with_locks(paths: OperonPaths, locks: Arc<PathLockRegistry>) -> Self {
        Self {
            paths,
            locks,
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            mcp_descriptions: Arc::default(),
        }
    }

    /// Shares server descriptions between catalog requests and Work turns.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pub(crate) fn mcp_descriptions(
        &self,
    ) -> &crate::tools::session_tools::mcp::list_mcp::Descriptions {
        &self.mcp_descriptions
    }

    /// Returns the underlying [`OperonPaths`].
    #[must_use]
    pub fn paths(&self) -> &OperonPaths {
        &self.paths
    }

    /// Returns the shared [`PathLockRegistry`].
    #[must_use]
    pub fn locks(&self) -> &Arc<PathLockRegistry> {
        &self.locks
    }

    /// Loads `index.json` atomically.
    pub async fn load_index(&self) -> Result<IndexManifest> {
        read_json_locked(&self.locks, &self.paths.index_json()).await
    }

    /// Validates and saves `index.json` atomically.
    pub async fn save_index(&self, manifest: &IndexManifest) -> Result<()> {
        validate_version("index.json", manifest.version, INDEX_SCHEMA_VERSION)?;
        write_json_locked(&self.locks, &self.paths.index_json(), manifest).await
    }

    /// Loads `config/config.json`.
    pub async fn load_app(&self) -> Result<AppConfig> {
        read_json_locked(&self.locks, &self.paths.app_config_json()).await
    }

    /// Validates and saves `config/config.json`.
    pub async fn save_app(&self, mut next: AppConfig) -> Result<AppConfig> {
        validate_version(
            "config/config.json",
            next.version,
            APP_CONFIG_SCHEMA_VERSION,
        )?;
        if next.workspace.default_dir.trim().is_empty() {
            next.workspace.default_dir = DEFAULT_WORKSPACE_DIR.to_string();
        }
        next.browser.validate_and_normalize().map_err(|msg| {
            OperonError::Validation(format!("{msg} (config/config.json -> browser)"))
        })?;
        if !next.behavior.compaction_threshold_ratio.is_finite()
            || !(0.1..=1.0).contains(&next.behavior.compaction_threshold_ratio)
        {
            return Err(OperonError::Validation(
                "compaction_threshold_ratio must be a finite number between 0.1 and 1.0 (config/config.json -> behavior)".to_string(),
            ));
        }
        write_json_locked(&self.locks, &self.paths.app_config_json(), &next).await?;
        Ok(next)
    }

    /// Loads raw `config/profile.json` (including unmasked BYOK API keys).
    pub async fn load_profile_raw(&self) -> Result<ProfileConfig> {
        read_json_locked(&self.locks, &self.paths.profile_json()).await
    }

    /// Validates and saves `config/profile.json`, preserving stored raw API keys whenever
    /// incoming entries still hold masked `profile_redacted` placeholders.
    ///
    /// Returns the redacted view (`profile_redacted`) ready for UI responses.
    pub async fn save_profile(&self, mut next: ProfileConfig) -> Result<ProfileConfig> {
        validate_version("config/profile.json", next.version, PROFILE_SCHEMA_VERSION)?;
        if self.paths.profile_json().exists() {
            let existing = self.load_profile_raw().await?;
            next.preserve_masked_secrets(&existing);
        }
        write_json_locked(&self.locks, &self.paths.profile_json(), &next).await?;
        Ok(next.redacted())
    }

    /// Loads `config/permissions.json`, strips any legacy Windows `\\?\` verbatim prefixes,
    /// and migrates legacy tool keys (such as `"read_files"` -> `"read_file"`).
    pub async fn load_permissions(&self) -> Result<PermissionsConfig> {
        let mut perms: PermissionsConfig =
            read_json_locked(&self.locks, &self.paths.permissions_json()).await?;
        perms.allowed_directories = normalize_preserved_directories(perms.allowed_directories);
        perms.migrate_legacy_tool_names();
        Ok(perms)
    }

    /// Validates and saves `config/permissions.json` while preserving all entries in
    /// `allowed_directories` (including foreign-OS paths synced from other devices).
    pub async fn save_permissions(&self, mut next: PermissionsConfig) -> Result<PermissionsConfig> {
        validate_version(
            "config/permissions.json",
            next.version,
            PERMISSIONS_SCHEMA_VERSION,
        )?;
        next.allowed_directories = normalize_preserved_directories(next.allowed_directories);
        next.migrate_legacy_tool_names();
        write_json_locked(&self.locks, &self.paths.permissions_json(), &next).await?;
        Ok(next)
    }

    /// Appends `dir_path` to `allowed_directories` in `config/permissions.json` if absent,
    /// preserving all existing local and foreign-OS entries verbatim (while stripping Windows `\\?\`).
    ///
    /// For locally existing paths (excluding `~` shorthand), canonicalizes the path so
    /// trailing slashes or Windows drive-letter casing (`d:\repo` vs `D:\repo`) resolve to
    /// one consistent entry without duplicates.
    pub async fn add_allowed_directory(&self, dir_path: &str) -> Result<PermissionsConfig> {
        let cleaned = crate::policy::strip_verbatim_str(dir_path.trim());
        let trimmed = cleaned.trim();
        if trimmed.is_empty() {
            return Err(OperonError::Validation(
                "allowed directory path must not be empty".to_string(),
            ));
        }

        // Normalize existing local filesystem paths (except explicit `~` shorthands) so
        // equivalent spellings like `d:\Operon\` and `D:\Operon` collapse cleanly.
        let mut candidate = trimmed.to_string();
        let mut canonical_candidate: Option<std::path::PathBuf> = None;
        if !crate::config::paths::is_foreign_os_path(trimmed)
            && let Ok(expanded) = self.paths.expand_tilde(trimmed)
            && expanded.exists()
            && let Ok(canon) = crate::policy::canonicalize_with_ancestor(&expanded)
        {
            if !trimmed.starts_with('~') {
                candidate = canon.to_string_lossy().into_owned();
            }
            canonical_candidate = Some(canon);
        }

        let mut perms = self.load_permissions().await?;
        let exact_match = perms.allowed_directories.iter().any(|d| d == &candidate);
        let canonical_match = canonical_candidate.as_ref().is_some_and(|canon| {
            crate::policy::canonicalize_allowed_directories(&self.paths, &perms.allowed_directories)
                .iter()
                .any(|existing| existing == canon)
        });

        if exact_match || canonical_match {
            return Ok(perms);
        }

        perms.allowed_directories.push(candidate);
        self.save_permissions(perms).await
    }

    /// Loads `config/mcp.json`.
    pub async fn load_mcp(&self) -> Result<McpConfig> {
        read_json_locked(&self.locks, &self.paths.mcp_json()).await
    }

    /// Validates and saves `config/mcp.json` and synchronizes `permissions.mcp_tools.servers`
    /// so newly added servers initialize with `ask_all` and removed servers are cleaned up.
    pub async fn save_mcp(&self, next: McpConfig) -> Result<McpConfig> {
        validate_version("config/mcp.json", next.version, MCP_SCHEMA_VERSION)?;
        self.update_mcp(false, move |_| Ok((next, ())))
            .await
            .map(|(config, ())| config)
    }

    /// Merge new connectors into current settings under the same lock used
    /// by manual saves. Each installed connector gets its own stable ID.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pub(crate) async fn add_mcp_servers(
        &self,
        servers: Vec<(String, super::super::schema::McpServerConfig)>,
    ) -> Result<(McpConfig, Vec<String>)> {
        self.update_mcp(true, move |mut config| {
            let mut ids = Vec::with_capacity(servers.len());
            for (base, server) in servers {
                let mut id = base.clone();
                for suffix in 2.. {
                    let Some(existing) = config.servers.get(&id) else {
                        break;
                    };
                    if existing == &server || (server.url.is_some() && existing.url == server.url) {
                        break;
                    }
                    id = format!("{base}_{suffix}");
                }
                config.servers.entry(id.clone()).or_insert(server);
                ids.push(id);
            }
            Ok((config, ids))
        })
        .await
    }

    /// Save artwork observed in a successful handshake only if the tested
    /// connector is still the same one and has no publisher artwork yet.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pub(crate) async fn remember_mcp_icon(
        &self,
        id: String,
        expected: super::super::schema::McpServerConfig,
        icon: String,
    ) -> Result<()> {
        self.update_mcp(true, move |mut config| {
            if let Some(server) = config.servers.get_mut(&id)
                && *server == expected
            {
                let presentation = server.presentation.get_or_insert_with(Default::default);
                if presentation.icon.is_none() {
                    presentation.icon = Some(icon);
                }
            }
            Ok((config, ()))
        })
        .await
        .map(|(_, ())| ())
    }

    async fn update_mcp<T: Send + 'static>(
        &self,
        append: bool,
        edit: impl FnOnce(McpConfig) -> Result<(McpConfig, T)> + Send + 'static,
    ) -> Result<(McpConfig, T)> {
        let mcp_path = self.paths.mcp_json();
        let permissions_path = self.paths.permissions_json();
        // Share the registry's lock order so connector saves cannot overwrite
        // tool rules discovered concurrently or resurrect a deleted connector.
        let mcp_guard = self.locks.lock_for(&mcp_path).lock_owned().await;
        let permissions_guard = self.locks.lock_for(&permissions_path).lock_owned().await;
        tokio::task::spawn_blocking(move || {
            use super::super::atomic::{atomic_write_json, read_json_sync};

            let (_mcp_guard, _permissions_guard) = (mcp_guard, permissions_guard);
            let current = if append {
                read_json_sync(&mcp_path)?
            } else {
                McpConfig::default()
            };
            let (next, output) = edit(current)?;
            validate_version("config/mcp.json", next.version, MCP_SCHEMA_VERSION)?;
            let mut permission_update = None;
            if permissions_path.exists() {
                let mut permissions: PermissionsConfig = read_json_sync(&permissions_path)?;
                let servers = &mut permissions.mcp_tools.servers;
                let mut changed = false;
                for server_id in next.servers.keys() {
                    if let std::collections::btree_map::Entry::Vacant(entry) =
                        servers.entry(server_id.clone())
                    {
                        entry.insert(ToolGroupPolicy {
                            mode: PermissionGroupMode::AskAll,
                            tools: Default::default(),
                        });
                        changed = true;
                    }
                }
                let before = servers.len();
                servers.retain(|server_id, _| next.servers.contains_key(server_id));
                if changed || servers.len() != before {
                    permission_update = Some(permissions);
                }
            }
            // On install, write permission defaults before committing the
            // connector so a failed write cannot leave it pointing at a rolled-back install.
            if append && let Some(permissions) = &permission_update {
                atomic_write_json(&permissions_path, permissions)?;
            }
            atomic_write_json(&mcp_path, &next)?;
            if !append && let Some(permissions) = permission_update {
                atomic_write_json(&permissions_path, &permissions)?;
            }
            Ok((next, output))
        })
        .await
        .map_err(|error| OperonError::Session(format!("MCP configuration save failed: {error}")))?
    }

    /// Loads `config/cron.json`.
    pub async fn load_cron(&self) -> Result<CronConfig> {
        read_json_locked(&self.locks, &self.paths.cron_json()).await
    }

    /// Validates and saves `config/cron.json`.
    pub async fn save_cron(&self, next: CronConfig) -> Result<CronConfig> {
        validate_version("config/cron.json", next.version, CRON_SCHEMA_VERSION)?;
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        return crate::cron::jobs::mutate(self, move |current| {
            // Legacy clients save the full document. Keep the runtime fields
            // from disk so a stale Settings snapshot cannot undo a run claim.
            let mut next = next;
            let mut ids = std::collections::HashSet::new();
            for job in &mut next.jobs {
                if !ids.insert(job.id.clone()) {
                    return Err(OperonError::Validation(format!(
                        "Duplicate schedule ID: {}",
                        job.id
                    )));
                }
                let current_job = current.jobs.iter().find(|existing| existing.id == job.id);
                job.last_run_at = current_job.and_then(|old| old.last_run_at.clone());
                job.last_status = current_job.and_then(|old| old.last_status.clone());
                job.last_session_id = current_job.and_then(|old| old.last_session_id.clone());
            }
            *current = next;
            Ok(current.clone())
        })
        .await;
        #[cfg(any(target_os = "android", target_os = "ios"))]
        {
            write_json_locked(&self.locks, &self.paths.cron_json(), &next).await?;
            Ok(next)
        }
    }

    /// Loads all 5 config files into a [`SettingsBundle`] with `profile_redacted` masked.
    pub async fn load_all_settings(&self) -> Result<SettingsBundle> {
        let (app, profile, permissions, mcp, cron) = tokio::try_join!(
            self.load_app(),
            self.load_profile_raw(),
            self.load_permissions(),
            self.load_mcp(),
            self.load_cron(),
        )?;

        Ok(SettingsBundle {
            app,
            profile_redacted: profile.redacted(),
            permissions,
            mcp,
            cron,
        })
    }

    /// Resolves live [`ApiCredentials`] for `provider_id`, preferring non-masked overrides
    /// passed by the UI while falling back to the stored raw key in `profile.json` when
    /// `override_api_key` is omitted or still holds a masked `••••` placeholder.
    pub async fn resolve_provider_credentials(
        &self,
        provider_id: &str,
        override_base_url: Option<&str>,
        override_api_key: Option<&str>,
    ) -> Result<ApiCredentials> {
        let provider = Provider::from_id(provider_id).ok_or_else(|| {
            OperonError::Validation(format!("unsupported provider id: '{provider_id}'"))
        })?;

        let profile = if self.paths.profile_json().exists() {
            self.load_profile_raw().await?
        } else {
            ProfileConfig::default()
        };
        let stored = profile.providers.get(provider.id());

        let base_url = override_base_url
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| stored.map(|e| e.base_url.clone()))
            .unwrap_or_else(|| provider.default_base_url().to_string());

        let api_key = match override_api_key.map(str::trim) {
            Some(candidate) if !candidate.is_empty() => {
                if let Some(prev) = stored
                    && SecretString::is_masked_placeholder(candidate, &prev.api_key)
                {
                    prev.api_key.clone()
                } else {
                    SecretString::new(candidate)
                }
            }
            _ => stored.map(|e| e.api_key.clone()).unwrap_or_default(),
        };

        Ok(ApiCredentials::new(provider, api_key, base_url))
    }
}

fn validate_version(file_label: &str, version: u32, expected: u32) -> Result<()> {
    if version != expected {
        return Err(OperonError::Validation(format!(
            "{file_label} schema version must be {expected}, got {version}"
        )));
    }
    Ok(())
}

/// Deduplicates, trims, and strips Windows `\\?\` prefixes from `allowed_directories`
/// without removing paths from other OSes.
fn normalize_preserved_directories(entries: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(entries.len());
    for raw in entries {
        let cleaned = crate::policy::strip_verbatim_str(raw.trim());
        let trimmed = cleaned.trim();
        if trimmed.is_empty() {
            continue;
        }
        if seen.insert(trimmed.to_string()) {
            out.push(trimmed.to_string());
        }
    }
    if out.is_empty() {
        out.push(DEFAULT_ALLOWED_WORKSPACE.to_string());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::loader::bootstrap_operon_dir;
    use crate::config::schema::{McpServerConfig, McpTransport};
    use std::fs;
    use std::path::PathBuf;
    use uuid::Uuid;

    struct TempStore {
        dir: PathBuf,
        store: ConfigStore,
    }
    impl TempStore {
        fn new(label: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("operon-store-{label}-{}", Uuid::new_v4()));
            let paths = OperonPaths::from_root(&dir);
            bootstrap_operon_dir(&paths).expect("bootstrap");
            Self {
                dir,
                store: ConfigStore::new(paths),
            }
        }
    }
    impl Drop for TempStore {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    #[tokio::test]
    async fn save_permissions_preserves_cross_os_allowed_directories_verbatim() {
        let ctx = TempStore::new("cross-os");
        let mut perms = ctx.store.load_permissions().await.expect("load perms");
        perms.allowed_directories = vec![
            "~/.operon/workspace".into(),
            r"D:\Operon".into(),
            "/Users/alex/projects/operon".into(),
            r"D:\Operon".into(), // duplicate should dedup cleanly
            "   ".into(),        // empty ignored
        ];

        let saved = ctx.store.save_permissions(perms).await.expect("save perms");
        assert_eq!(
            saved.allowed_directories,
            vec![
                "~/.operon/workspace",
                r"D:\Operon",
                "/Users/alex/projects/operon",
            ]
        );

        let reloaded = ctx.store.load_permissions().await.expect("reload perms");
        assert_eq!(reloaded.allowed_directories, saved.allowed_directories);
    }

    #[tokio::test]
    async fn save_profile_and_resolve_credentials_preserve_masked_api_keys() {
        let ctx = TempStore::new("profile-mask");
        let mut profile = ctx.store.load_profile_raw().await.expect("load raw");
        profile
            .providers
            .get_mut("anthropic")
            .expect("anthropic")
            .api_key = SecretString::new("sk-ant-real-secret-9988");
        profile
            .providers
            .get_mut("anthropic")
            .expect("anthropic")
            .enabled = true;

        let redacted = ctx.store.save_profile(profile).await.expect("save profile");
        assert_eq!(
            redacted.providers["anthropic"].api_key.expose(),
            "sk-••••9988"
        );

        // Saving the redacted bundle back (e.g., after editing autofill) must keep the real key.
        let mut edited = redacted.clone();
        edited.autofill.full_name = "Jane Doe".into();
        let redacted_after = ctx.store.save_profile(edited).await.expect("save edited");
        assert_eq!(
            redacted_after.providers["anthropic"].api_key.expose(),
            "sk-••••9988"
        );

        let raw_after = ctx.store.load_profile_raw().await.expect("reload raw");
        assert_eq!(
            raw_after.providers["anthropic"].api_key.expose(),
            "sk-ant-real-secret-9988"
        );
        assert_eq!(raw_after.autofill.full_name, "Jane Doe");

        // `resolve_provider_credentials` resolves the raw key even if UI passes the masked preview.
        let creds = ctx
            .store
            .resolve_provider_credentials("anthropic", None, Some("sk-••••9988"))
            .await
            .expect("resolve creds");
        assert_eq!(creds.api_key.expose(), "sk-ant-real-secret-9988");
    }

    #[tokio::test]
    async fn save_mcp_auto_registers_and_prunes_permissions_entries() {
        let ctx = TempStore::new("mcp-sync");
        let mut mcp = ctx.store.load_mcp().await.expect("load mcp");
        mcp.servers.insert(
            "mcp_github".into(),
            McpServerConfig {
                enabled: true,
                transport: McpTransport::Stdio,
                command: Some("npx".into()),
                args: Some(vec![
                    "-y".into(),
                    "@modelcontextprotocol/server-github".into(),
                ]),
                env: None,
                url: None,
                headers: None,
                inbound: None,
                presentation: None,
                skills: Vec::new(),
            },
        );
        ctx.store.save_mcp(mcp).await.expect("save mcp");

        let perms = ctx.store.load_permissions().await.expect("load perms");
        assert_eq!(
            perms.mcp_tools.servers["mcp_github"].mode,
            PermissionGroupMode::AskAll
        );

        // Removing the server from mcp.json removes it from permissions.json too.
        ctx.store
            .save_mcp(McpConfig::default())
            .await
            .expect("clear mcp");
        let perms_after = ctx.store.load_permissions().await.expect("reload perms");
        assert!(perms_after.mcp_tools.servers.is_empty());
    }

    #[tokio::test]
    async fn load_all_settings_returns_bundle_with_redacted_profile() {
        let ctx = TempStore::new("bundle");
        let bundle = ctx.store.load_all_settings().await.expect("load bundle");
        assert_eq!(bundle.app.version, 1);
        assert_eq!(bundle.profile_redacted.providers.len(), 13);
        assert_eq!(bundle.permissions.version, 1);
        assert_eq!(bundle.mcp.version, 1);
        assert_eq!(bundle.cron.version, 1);
    }

    #[tokio::test]
    async fn add_allowed_directory_deduplicates_equivalent_local_paths_and_keeps_foreign_entries() {
        let ctx = TempStore::new("allow-dedup");
        let project_dir = ctx.dir.join("workspace-proj");
        fs::create_dir_all(&project_dir).expect("create project dir");

        let mut perms = ctx.store.load_permissions().await.expect("load perms");
        perms
            .allowed_directories
            .push("/Users/alex/mac-proj".into());
        ctx.store.save_permissions(perms).await.expect("save perms");

        // Add once with trailing separator; subsequent equivalent call should not duplicate.
        let with_slash = format!("{}{}", project_dir.display(), std::path::MAIN_SEPARATOR);
        let first = ctx
            .store
            .add_allowed_directory(&with_slash)
            .await
            .expect("first add");
        let count_after_first = first.allowed_directories.len();

        let second = ctx
            .store
            .add_allowed_directory(&project_dir.to_string_lossy())
            .await
            .expect("second add");
        assert_eq!(second.allowed_directories.len(), count_after_first);
        assert!(
            second
                .allowed_directories
                .iter()
                .any(|d| d == "/Users/alex/mac-proj")
        );
    }
}
