//! Comment-free `serde_json` schemas (`version: 1`) for all files in `~/.operon/config/` and `index.json`.
//!
//! How it connects:
//! - Loaded and saved via `config::loader::persistence` and synced via `sync::drive`.

pub mod app;
pub mod cron;
pub mod index;
pub mod mcp;
pub mod permissions;
pub mod profile;

pub use app::{
    APP_CONFIG_SCHEMA_VERSION, AgentBrowserTarget, AppBehaviorConfig, AppBrowserConfig, AppConfig,
    AppSyncConfig, AppUiPreferences, AppWorkspaceConfig, AssistantFontName, BrowserLinkTarget,
    BrowserPopupPolicy, BrowserSearchEngine, CloseButtonAction, CodeBlockThemeId,
    DEFAULT_BROWSER_HOME_URL, DEFAULT_MAX_MEDIA_SYNC_BYTES, DEFAULT_WORKSPACE_DIR, MonoFontName,
    TableThemeId, ThinkingOrbStyleId, UiFontName, validate_browser_http_url,
};
pub use cron::{
    CRON_SCHEMA_VERSION, CronConfig, CronDeliveryConfig, CronJobConfig, CronModelConfig,
};
pub use index::{
    HostKind, INDEX_SCHEMA_VERSION, IndexManifest, SessionMode, SessionSummary,
    compute_content_hash,
};
pub use mcp::{
    MCP_SCHEMA_VERSION, McpConfig, McpInboundConfig, McpPresentation, McpServerConfig,
    McpSkillConfig, McpTransport,
};
pub use permissions::{
    BROWSER_TOOL_NAMES, DEFAULT_ALLOWED_WORKSPACE, FS_TOOL_NAMES, GLOBAL_TOOL_NAMES,
    McpToolsPolicy, PERMISSIONS_SCHEMA_VERSION, PermissionGroupMode, PermissionPolicyDecision,
    PermissionsConfig, ToolGroupPolicy,
};
pub use profile::{
    AutofillLinks, AutofillProfile, GoogleAccountProfile, PROFILE_SCHEMA_VERSION, ProfileConfig,
    ProviderConfigEntry, ProviderListDefaults,
};
