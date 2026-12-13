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
    /// Whether Desktop / VS Code connects outbound to the Remote Control relay when signed in.
    #[serde(default = "default_remote_enabled")]
    pub remote_enabled: bool,
    /// WebSocket URL (`wss://...` or `ws://...`) of the stateless `operon-relay` server.
    #[serde(default)]
    pub remote_relay_url: String,
}

impl Default for AppSyncConfig {
    fn default() -> Self {
        Self {
            drive_enabled: true,
            max_media_sync_bytes: DEFAULT_MAX_MEDIA_SYNC_BYTES,
            google_client_id: String::new(),
            google_client_secret: String::new(),
            remote_enabled: true,
            remote_relay_url: String::new(),
        }
    }
}

/// Desktop & session behavior defaults stored under `config.json -> behavior`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
        }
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
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            version: APP_CONFIG_SCHEMA_VERSION,
            ui: AppUiPreferences::default(),
            workspace: AppWorkspaceConfig::default(),
            sync: AppSyncConfig::default(),
            behavior: AppBehaviorConfig::default(),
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
}
