//! Schema for `~/.operon/config/config.json` (UI fonts/themes/orb preferences,
//! `workspace.default_dir`, sync flags, and `behavior` defaults).
//!
//! How it connects:
//! - Matches `AppConfig` in `apps/ui/src/ts/shared/types.ts` 1:1.
//! - Supplies `ui` font/theme selections to `operon-bridge` -> UI, default workspace
//!   fallbacks to `session::runner::prompt`, and `max_media_sync_bytes` to `sync::drive`.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Current schema version for `config/config.json`.
pub const APP_CONFIG_SCHEMA_VERSION: u32 = 1;

/// Default maximum synced `.media` attachment size (10 MiB).
pub const DEFAULT_MAX_MEDIA_SYNC_BYTES: u64 = 10 * 1024 * 1024;

/// Default portable workspace directory path.
pub const DEFAULT_WORKSPACE_DIR: &str = "~/.operon/workspace";

/// Default start page URL for Operon's built-in browser.
pub const DEFAULT_BROWSER_HOME_URL: &str = "https://www.google.com/";

/// Bundled monospace font names persisted in `config/config.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MonoFontName {
    /// Bundled KodeMono typeface (default).
    #[default]
    KodeMono,
    /// Bundled JetBrains Mono typeface.
    #[serde(rename = "JetBrains Mono")]
    JetBrainsMono,
    /// Bundled Fira Code typeface.
    #[serde(rename = "Fira Code")]
    FiraCode,
}

/// Bundled assistant prose font names persisted in `config/config.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AssistantFontName {
    /// Bundled Literata serif typeface (default).
    #[default]
    Literata,
    /// Bundled Lora serif typeface.
    Lora,
    /// Bundled Merriweather serif typeface.
    Merriweather,
}

/// Bundled UI chrome font names persisted in `config/config.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiFontName {
    /// Bundled OpenSans typeface (default).
    #[default]
    OpenSans,
    /// Bundled Roboto typeface.
    Roboto,
    /// Bundled Inter typeface.
    Inter,
}

/// Code block syntax themes selectable in Appearance settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CodeBlockThemeId {
    /// GitHub Dark palette (default).
    #[default]
    GithubDark,
    /// Midnight OLED pure-black palette.
    MidnightOled,
    /// Tokyo Night palette.
    TokyoNight,
    /// Monokai Matrix palette.
    MonokaiMatrix,
}

/// Markdown table styles selectable in Appearance settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TableThemeId {
    /// GitHub Dark bordered table (default).
    #[default]
    GithubDark,
    /// Modern Minimal table.
    ModernMinimal,
    /// Alternating Zebra Striped table.
    ZebraStriped,
    /// Boxed Grid table.
    BoxedGrid,
}

/// Particle animation style for the 60fps Thinking Orb.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThinkingOrbStyleId {
    /// Undulating Ribbon (default).
    #[default]
    Composing,
    /// Morphing Geometry.
    Shaping,
    /// Planetary Orbits.
    Working,
    /// Neural Web.
    Connecting,
}

/// Desktop window close button action (`0` = Exit App, `1` = Minimize to Tray).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CloseButtonAction {
    /// Exit the desktop application.
    #[default]
    ExitApp = 0,
    /// Hide the main window to the system tray.
    MinimizeToTray = 1,
}

impl Serialize for CloseButtonAction {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u8(*self as u8)
    }
}

impl<'de> Deserialize<'de> for CloseButtonAction {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let code = u8::deserialize(deserializer)?;
        match code {
            0 => Ok(Self::ExitApp),
            1 => Ok(Self::MinimizeToTray),
            other => Err(serde::de::Error::custom(format!(
                "invalid close_button_action {other}: expected 0 or 1"
            ))),
        }
    }
}

/// Visual presentation preferences stored under `config.json -> ui`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppUiPreferences {
    /// Monospace font for code blocks and paths.
    pub mono_font: MonoFontName,
    /// Serif prose font for assistant responses.
    pub assistant_font: AssistantFontName,
    /// Sans-serif UI chrome font.
    pub ui_font: UiFontName,
    /// Code block color theme.
    pub code_block_theme: CodeBlockThemeId,
    /// Whether code blocks display line numbers.
    pub show_line_numbers: bool,
    /// Whether inline code spans are highlighted.
    pub highlight_inline_code: bool,
    /// Markdown table visual style.
    pub table_theme: TableThemeId,
    /// Active Thinking Orb particle animation style.
    pub thinking_orb_style: ThinkingOrbStyleId,
    /// Animation speed multiplier (`1.5`, `3.0`, `4.5`).
    pub orb_speed_multiplier: f64,
    /// Whether the live animated orb is displayed instead of a static badge.
    pub show_live_orb: bool,
}

impl Default for AppUiPreferences {
    fn default() -> Self {
        Self {
            mono_font: MonoFontName::KodeMono,
            assistant_font: AssistantFontName::Literata,
            ui_font: UiFontName::OpenSans,
            code_block_theme: CodeBlockThemeId::GithubDark,
            show_line_numbers: true,
            highlight_inline_code: true,
            table_theme: TableThemeId::GithubDark,
            thinking_orb_style: ThinkingOrbStyleId::Composing,
            orb_speed_multiplier: 3.0,
            show_live_orb: true,
        }
    }
}

/// Workspace defaults stored under `config.json -> workspace`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppWorkspaceConfig {
    /// Default working directory for non-project Work sessions.
    pub default_dir: String,
}

impl Default for AppWorkspaceConfig {
    fn default() -> Self {
        Self {
            default_dir: DEFAULT_WORKSPACE_DIR.to_string(),
        }
    }
}

/// Default setting for whether Desktop/VS Code exposes Remote Control when signed in.
const fn default_remote_enabled() -> bool {
    true
}

/// Default setting for whether connected Mobile may spawn remote terminals or launch external apps.
const fn default_remote_allow_terminal_and_apps() -> bool {
    true
}

/// Google Drive `appDataFolder` sync & Remote Control settings stored under `config.json -> sync`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSyncConfig {
    /// Whether automatic Google Drive `appDataFolder` sync is enabled.
    pub drive_enabled: bool,
    /// Maximum `.media` attachment size (bytes) eligible for Drive sync.
    pub max_media_sync_bytes: u64,
    /// Optional Google OAuth 2.0 Client ID overriding compile-time defaults (if `OPERON_GOOGLE_CLIENT_ID` env is unset).
    #[serde(default)]
    pub google_client_id: String,
    /// Optional Google OAuth 2.0 Client Secret for Desktop/Installed OAuth clients that expect one.
    #[serde(default)]
    pub google_client_secret: String,
    /// Whether Desktop / VS Code / Chrome exposes Remote Control over P2P WebRTC when signed in.
    #[serde(default = "default_remote_enabled")]
    pub remote_enabled: bool,
    /// Whether connected Mobile devices may spawn remote terminals (`terminal.spawn`) and launch
    /// external apps (`shell.open_in`) on this host.
    #[serde(default = "default_remote_allow_terminal_and_apps")]
    pub remote_allow_terminal_and_apps: bool,
    /// Optional Firebase Realtime Database URL override (defaults to compile-time `OPERON_FIREBASE_DATABASE_URL`).
    #[serde(default)]
    pub firebase_database_url: String,
}

impl Default for AppSyncConfig {
    fn default() -> Self {
        Self {
            drive_enabled: true,
            max_media_sync_bytes: DEFAULT_MAX_MEDIA_SYNC_BYTES,
            google_client_id: String::new(),
            google_client_secret: String::new(),
            remote_enabled: true,
            remote_allow_terminal_and_apps: true,
            firebase_database_url: String::new(),
        }
    }
}

fn default_compaction_threshold_ratio() -> f64 {
    crate::context::types::DEFAULT_COMPACTION_THRESHOLD_RATIO
}

/// Desktop & session behavior defaults stored under `config.json -> behavior`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppBehaviorConfig {
    /// Launch Operon Desktop automatically on OS login.
    pub autostart_enabled: bool,
    /// Enable system tray icon when minimizing/closing.
    pub minimize_to_tray_enabled: bool,
    /// Start Desktop minimized to the system tray.
    pub start_minimized: bool,
    /// Action taken when clicking the Desktop window close button (`0` or `1`).
    pub close_button_action: CloseButtonAction,
    /// Default state of the Auto-Approve toggle for new sessions.
    pub global_auto_approve_default: bool,
    /// Automatically scroll chat viewport while tokens stream.
    pub auto_scroll_stream: bool,
    /// Show OS notification when an interactive tool approval is needed.
    pub notify_on_permission_request: bool,
    /// Show OS notification when an assistant response finishes.
    pub notify_on_response_complete: bool,
    /// Auto-collapse reasoning and tool cards after a turn completes.
    pub auto_collapse_reasoning_tools: bool,
    /// Periodically check for Operon updates.
    pub auto_update_checks: bool,
    /// Opt-in telemetry flag (off by default).
    pub telemetry_enabled: bool,
    /// Fraction of `context_window_limit` that triggers automatic compaction (`0.50..=0.95` in UI, `0.1..=1.0` accepted).
    #[serde(default = "default_compaction_threshold_ratio")]
    pub compaction_threshold_ratio: f64,
}

impl Default for AppBehaviorConfig {
    fn default() -> Self {
        Self {
            autostart_enabled: false,
            minimize_to_tray_enabled: false,
            start_minimized: false,
            close_button_action: CloseButtonAction::ExitApp,
            global_auto_approve_default: false,
            auto_scroll_stream: true,
            notify_on_permission_request: true,
            notify_on_response_complete: true,
            auto_collapse_reasoning_tools: false,
            auto_update_checks: true,
            telemetry_enabled: false,
            compaction_threshold_ratio: default_compaction_threshold_ratio(),
        }
    }
}

/// Target browser used when opening web links from chat or UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrowserLinkTarget {
    /// Host built-in browser (Operon WebView on Desktop, Simple Browser on VS Code).
    #[default]
    Builtin,
    /// OS default external browser.
    External,
}

/// Target browser used when executing agent `browser_*` automation tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentBrowserTarget {
    /// Built-in browser (Operon WebView on Desktop, active Chrome window on Chrome).
    #[default]
    Builtin,
    /// External Chromium browser connected over CDP.
    External,
}

/// Policy for `window.open` / `target="_blank"` popups inside Desktop's built-in browser.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrowserPopupPolicy {
    /// Block popups and show a non-intrusive toast notification.
    #[default]
    BlockNotify,
    /// Open popups automatically in a new Right Sidebar Browser tab.
    NewTab,
    /// Open popups in the OS default external browser.
    External,
}

/// Search engine used for non-URL omnibox queries in the built-in browser.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrowserSearchEngine {
    /// Google Search (`https://www.google.com/search?q=...`).
    #[default]
    Google,
    /// DuckDuckGo (`https://duckduckgo.com/?q=...`).
    Duckduckgo,
    /// Bing (`https://www.bing.com/search?q=...`).
    Bing,
    /// User-supplied template URL containing `{query}`.
    Custom,
}

const fn default_true() -> bool {
    true
}

fn default_browser_home_url() -> String {
    DEFAULT_BROWSER_HOME_URL.to_string()
}

/// Built-in & agent browser preferences stored under `config.json -> browser`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppBrowserConfig {
    /// Where clicking web links opens (`builtin` or `external`).
    pub open_links_in: BrowserLinkTarget,
    /// Where agent `browser_*` tools execute (`builtin` or `external`).
    pub agent_browser_target: AgentBrowserTarget,
    /// Default search engine for non-URL queries in the built-in browser.
    pub search_engine: BrowserSearchEngine,
    /// Custom search URL template containing `{query}` when `search_engine == custom`.
    pub custom_search_url: String,
    /// Start page URL opened for blank built-in browser tabs on Desktop.
    #[serde(default = "default_browser_home_url")]
    pub home_url: String,
    /// Prompt for a folder before saving every download on Desktop.
    #[serde(default = "default_true")]
    pub ask_download_location: bool,
    /// Optional default download directory when `ask_download_location` is `false`.
    pub default_download_dir: String,
    /// Popup handling policy for Desktop's built-in browser.
    pub popup_policy: BrowserPopupPolicy,
    /// Keep cookies and site data across sessions in Desktop's built-in browser.
    #[serde(default = "default_true")]
    pub persistent_profile: bool,
    /// Enable DevTools inspection on newly opened Desktop built-in browser tabs.
    pub devtools_enabled: bool,
    /// Run agent browser automation without opening the right sidebar or a visible browser window.
    pub headless_browser: bool,
}

impl Default for AppBrowserConfig {
    fn default() -> Self {
        Self {
            open_links_in: BrowserLinkTarget::Builtin,
            agent_browser_target: AgentBrowserTarget::Builtin,
            search_engine: BrowserSearchEngine::Google,
            custom_search_url: String::new(),
            home_url: DEFAULT_BROWSER_HOME_URL.to_string(),
            ask_download_location: true,
            default_download_dir: String::new(),
            popup_policy: BrowserPopupPolicy::BlockNotify,
            persistent_profile: true,
            devtools_enabled: false,
            headless_browser: false,
        }
    }
}

/// Validates an HTTP(S) URL without embedded credentials (used for `home_url` and search templates).
pub fn validate_browser_http_url(raw: &str, label: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    let parsed = url::Url::parse(trimmed)
        .map_err(|_| format!("Invalid {label}: expected an HTTP or HTTPS URL."))?;
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return Err(format!(
            "Invalid {label}: only HTTP and HTTPS URLs without credentials are supported."
        ));
    }
    Ok(trimmed.to_string())
}

impl AppBrowserConfig {
    /// Normalizes defaults and validates URLs before persisting `config/config.json`.
    pub fn validate_and_normalize(&mut self) -> Result<(), String> {
        let home = self.home_url.trim();
        self.home_url = if home.is_empty() {
            DEFAULT_BROWSER_HOME_URL.to_string()
        } else {
            validate_browser_http_url(home, "home_url")?
        };
        let custom = self.custom_search_url.trim();
        if !custom.is_empty() {
            if !custom.contains("{query}") {
                return Err(
                    "Invalid custom_search_url: template must include the {query} placeholder."
                        .to_string(),
                );
            }
            let sample = custom.replace("{query}", "operon");
            validate_browser_http_url(&sample, "custom_search_url")?;
            self.custom_search_url = custom.to_string();
        } else if self.search_engine == BrowserSearchEngine::Custom {
            return Err(
                "Invalid custom_search_url: provide a URL template with {query} when search_engine is custom."
                    .to_string(),
            );
        } else {
            self.custom_search_url.clear();
        }
        self.default_download_dir = self.default_download_dir.trim().to_string();
        Ok(())
    }
}

/// Root `~/.operon/config/config.json` application configuration schema.
///
/// Matches `AppConfig` in `apps/ui/src/ts/shared/types.ts` 1:1.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppConfig {
    /// Schema version (`1`).
    pub version: u32,
    /// Typography, code/table themes, and orb preferences.
    pub ui: AppUiPreferences,
    /// Default non-project workspace directory.
    pub workspace: AppWorkspaceConfig,
    /// Google Drive sync settings.
    pub sync: AppSyncConfig,
    /// Desktop and session behavior flags.
    pub behavior: AppBehaviorConfig,
    /// Built-in and agent browser preferences.
    #[serde(default)]
    pub browser: AppBrowserConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            version: APP_CONFIG_SCHEMA_VERSION,
            ui: AppUiPreferences::default(),
            workspace: AppWorkspaceConfig::default(),
            sync: AppSyncConfig::default(),
            behavior: AppBehaviorConfig::default(),
            browser: AppBrowserConfig::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_config_defaults_match_typescript_contract() {
        let cfg = AppConfig::default();
        let val = serde_json::to_value(&cfg).expect("serialize AppConfig");
        assert_eq!(val["version"], 1);
        assert_eq!(val["ui"]["mono_font"], "KodeMono");
        assert_eq!(val["ui"]["code_block_theme"], "github-dark");
        assert_eq!(val["workspace"]["default_dir"], "~/.operon/workspace");
        assert_eq!(val["sync"]["max_media_sync_bytes"], 10_485_760);
        assert_eq!(val["behavior"]["close_button_action"], 0);

        let back: AppConfig = serde_json::from_value(val).expect("deserialize AppConfig");
        assert_eq!(back, cfg);
    }

    #[test]
    fn close_button_action_rejects_invalid_numbers() {
        let err = serde_json::from_str::<CloseButtonAction>("2").unwrap_err();
        assert!(err.to_string().contains("invalid close_button_action"));
    }

    #[test]
    fn legacy_app_config_without_browser_section_uses_builtin_defaults() {
        let legacy = serde_json::json!({
            "version": 1,
            "ui": AppUiPreferences::default(),
            "workspace": AppWorkspaceConfig::default(),
            "sync": AppSyncConfig::default(),
            "behavior": AppBehaviorConfig::default(),
        });
        let cfg: AppConfig = serde_json::from_value(legacy).expect("deserialize legacy AppConfig");
        assert_eq!(cfg.browser.open_links_in, BrowserLinkTarget::Builtin);
        assert_eq!(
            cfg.browser.agent_browser_target,
            AgentBrowserTarget::Builtin
        );
        assert_eq!(cfg.browser.search_engine, BrowserSearchEngine::Google);
        assert_eq!(cfg.browser.home_url, DEFAULT_BROWSER_HOME_URL);
        assert!(cfg.browser.ask_download_location);
        assert_eq!(cfg.browser.popup_policy, BrowserPopupPolicy::BlockNotify);
        assert!(cfg.browser.persistent_profile);
        assert!(!cfg.browser.devtools_enabled);
        assert!(!cfg.browser.headless_browser);
    }

    #[test]
    fn legacy_app_behavior_without_compaction_threshold_defaults_to_95_percent() {
        let mut behavior_val = serde_json::to_value(AppBehaviorConfig::default()).unwrap();
        behavior_val
            .as_object_mut()
            .unwrap()
            .remove("compaction_threshold_ratio");
        let cfg: AppBehaviorConfig =
            serde_json::from_value(behavior_val).expect("deserialize legacy AppBehaviorConfig");
        assert!((cfg.compaction_threshold_ratio - 0.95).abs() < f64::EPSILON);
    }

    #[test]
    fn browser_config_validates_home_and_custom_search_urls() {
        let mut bad_home = AppBrowserConfig {
            home_url: "javascript:alert(1)".to_string(),
            ..Default::default()
        };
        assert!(bad_home.validate_and_normalize().is_err());

        let mut cred_home = AppBrowserConfig {
            home_url: "https://user:pass@example.com".to_string(),
            ..Default::default()
        };
        assert!(cred_home.validate_and_normalize().is_err());

        let mut missing_placeholder = AppBrowserConfig {
            search_engine: BrowserSearchEngine::Custom,
            custom_search_url: "https://kagi.com/search?q=test".to_string(),
            ..Default::default()
        };
        assert!(missing_placeholder.validate_and_normalize().is_err());

        let mut ok_custom = AppBrowserConfig {
            search_engine: BrowserSearchEngine::Custom,
            custom_search_url: "https://kagi.com/search?q={query}".to_string(),
            home_url: "   ".to_string(),
            ..Default::default()
        };
        ok_custom
            .validate_and_normalize()
            .expect("valid custom search");
        assert_eq!(ok_custom.home_url, DEFAULT_BROWSER_HOME_URL);
    }
}
