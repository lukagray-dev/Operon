//! Desktop-only System & Window Behavior runtime (`apps/tauri/src-tauri/src/desktop_behavior.rs`).
//!
//! What this file does:
//! - Loads and normalizes `AppBehaviorConfig` from `~/.operon/config/config.json`.
//! - Manages the native OS system tray icon (`TrayIcon`) and its context menu
//!   (`Show Operon`, `New Window`, `Quit Operon`).
//! - Registers/unregisters OS login autostart (Windows Registry `Run`, macOS
//!   LaunchAgent `.plist`, Linux XDG `.desktop` entry).
//! - Provides pure decision helpers for startup visibility, minimize-to-tray, and
//!   close-button action (`ExitApp` vs. `MinimizeToTray`).
//!
//! How it connects:
//! - Managed as Tauri state (`DesktopBehaviorState`) in `lib.rs`.
//! - Updated immediately when `settings.save_app` succeeds in `lib.rs` or when
//!   `storage.changed` arrives from the `operon` daemon in `daemon.rs`.

use std::path::Path;
use std::sync::Mutex;

use operon_rs::config::OperonPaths;
use operon_rs::config::schema::{AppBehaviorConfig, AppConfig, CloseButtonAction};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

/// Stable tray icon identifier used when building the Tauri system tray item.
const TRAY_ICON_ID: &str = "operon-tray";

/// Tray context menu item IDs.
const MENU_SHOW_ID: &str = "tray-show";
const MENU_NEW_WINDOW_ID: &str = "tray-new-window";
const MENU_QUIT_ID: &str = "tray-quit";

/// Windows Registry Run key value name and subkey path.
#[cfg(any(target_os = "windows", test))]
const WINDOWS_RUN_KEY_NAME: &str = "Operon";
#[cfg(target_os = "windows")]
const WINDOWS_RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// macOS LaunchAgent identifier.
#[cfg(any(target_os = "macos", test))]
const MACOS_LAUNCH_AGENT_LABEL: &str = "dev.operon.client";

/// Holds live Desktop window/tray behavior state and the active OS tray handle.
pub struct DesktopBehaviorState {
    /// Current normalized `config.json -> behavior` snapshot.
    behavior: Mutex<AppBehaviorConfig>,
    /// Active system tray icon handle (`Some` only while `minimize_to_tray_enabled` is true).
    tray_icon: Mutex<Option<TrayIcon>>,
}

impl Default for DesktopBehaviorState {
    fn default() -> Self {
        Self {
            behavior: Mutex::new(AppBehaviorConfig::default()),
            tray_icon: Mutex::new(None),
        }
    }
}

impl DesktopBehaviorState {
    /// Creates a new `DesktopBehaviorState` seeded with `initial` config.
    #[must_use]
    pub fn new(initial: AppBehaviorConfig) -> Self {
        Self {
            behavior: Mutex::new(normalize_behavior(initial)),
            tray_icon: Mutex::new(None),
        }
    }

    /// Reads `~/.operon/config/config.json` from disk, falling back to defaults if
    /// the file does not exist yet (e.g., on first boot before daemon initialization).
    #[must_use]
    pub fn load_from_disk() -> AppBehaviorConfig {
        let Ok(paths) = OperonPaths::resolve_default() else {
            return AppBehaviorConfig::default();
        };
        load_behavior_from_path(&paths.app_config_json())
    }

    /// Returns a clone of the current normalized `AppBehaviorConfig`.
    #[must_use]
    pub fn current(&self) -> AppBehaviorConfig {
        self.behavior
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }

    /// Applies an updated `AppBehaviorConfig` to in-memory state, the system tray,
    /// and the OS autostart registration.
    pub fn apply_config(&self, app: &AppHandle, raw_next: AppBehaviorConfig) {
        let next = normalize_behavior(raw_next);
        let prev = {
            let mut guard = match self.behavior.lock() {
                Ok(g) => g,
                Err(_) => return,
            };
            let old = guard.clone();
            *guard = next.clone();
            old
        };

        // Reconcile the system tray icon first so turning tray OFF also reveals any
        // hidden `"main"` window before the tray handle is dropped.
        if let Err(err) = self.reconcile_tray(app, next.minimize_to_tray_enabled) {
            eprintln!("[DesktopBehavior] Failed to reconcile system tray: {err}");
        }

        // Sync OS autostart whenever the flag changes (or on initial boot if enabled).
        if prev.autostart_enabled != next.autostart_enabled || next.autostart_enabled {
            if let Err(err) = sync_autostart(next.autostart_enabled) {
                eprintln!("[DesktopBehavior] Failed to sync autostart: {err}");
            }
        }
    }

    /// Reloads `~/.operon/config/config.json` from disk and applies any changes.
    /// Called when the daemon emits `storage.changed` (e.g., external edit from VS Code).
    pub fn reload_from_disk(&self, app: &AppHandle) {
        let loaded = Self::load_from_disk();
        self.apply_config(app, loaded);
    }

    /// Creates or destroys the OS system tray icon to match `enabled`.
    fn reconcile_tray(&self, app: &AppHandle, enabled: bool) -> Result<(), String> {
        let mut tray_guard = self
            .tray_icon
            .lock()
            .map_err(|_| "tray icon mutex poisoned".to_string())?;

        if enabled {
            if tray_guard.is_none() {
                let tray = build_tray_icon(app)?;
                *tray_guard = Some(tray);
            }
        } else {
            // Drop the tray icon handle to remove it from the OS notification area,
            // and ensure the main window is visible so the user isn't left stranded.
            if tray_guard.take().is_some() {
                restore_main_window(app);
            }
        }

        Ok(())
    }
}

/// Reads and normalizes `AppBehaviorConfig` from an explicit `config.json` path.
#[must_use]
pub fn load_behavior_from_path(path: &Path) -> AppBehaviorConfig {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return AppBehaviorConfig::default();
    };
    let Ok(parsed) = serde_json::from_str::<AppConfig>(&raw) else {
        return AppBehaviorConfig::default();
    };
    normalize_behavior(parsed.behavior)
}

/// Enforces cross-field invariants on `AppBehaviorConfig`:
/// `start_minimized` and `CloseButtonAction::MinimizeToTray` both require
/// `minimize_to_tray_enabled == true`.
#[must_use]
pub fn normalize_behavior(mut cfg: AppBehaviorConfig) -> AppBehaviorConfig {
    if !cfg.minimize_to_tray_enabled {
        cfg.start_minimized = false;
        cfg.close_button_action = CloseButtonAction::ExitApp;
    }
    cfg
}

/// Returns `true` when the `"main"` window should remain hidden on startup.
#[must_use]
pub fn should_start_hidden(cfg: &AppBehaviorConfig) -> bool {
    cfg.minimize_to_tray_enabled && cfg.start_minimized
}

/// Returns `true` when minimizing a window should hide it to the system tray.
#[must_use]
pub fn should_hide_on_minimize(cfg: &AppBehaviorConfig) -> bool {
    cfg.minimize_to_tray_enabled
}

/// Returns `true` when closing `window_label` should hide `"main"` to the tray
/// instead of closing/exiting. Secondary windows (`main-1`, etc.) always close normally.
#[must_use]
pub fn should_hide_on_close(cfg: &AppBehaviorConfig, window_label: &str) -> bool {
    window_label == "main"
        && cfg.minimize_to_tray_enabled
        && cfg.close_button_action == CloseButtonAction::MinimizeToTray
}

/// Unminimizes, shows, and focuses the `"main"` window (or recreates it if closed).
pub fn restore_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    } else if let Ok(window) = crate::create_desktop_window_with_label(app, "main") {
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Builds the OS system tray icon with left-click restore and context menu actions.
fn build_tray_icon(app: &AppHandle) -> Result<TrayIcon, String> {
    let show_item = MenuItem::with_id(app, MENU_SHOW_ID, "Show Operon", true, None::<&str>)
        .map_err(|e| format!("failed to create Show Operon tray item: {e}"))?;
    let new_win_item = MenuItem::with_id(app, MENU_NEW_WINDOW_ID, "New Window", true, None::<&str>)
        .map_err(|e| format!("failed to create New Window tray item: {e}"))?;
    let separator = PredefinedMenuItem::separator(app)
        .map_err(|e| format!("failed to create tray separator: {e}"))?;
    let quit_item = MenuItem::with_id(app, MENU_QUIT_ID, "Quit Operon", true, None::<&str>)
        .map_err(|e| format!("failed to create Quit Operon tray item: {e}"))?;

    let menu = Menu::with_items(app, &[&show_item, &new_win_item, &separator, &quit_item])
        .map_err(|e| format!("failed to build tray menu: {e}"))?;

    let icon = app
        .default_window_icon()
        .cloned()
        .ok_or_else(|| "missing default window icon for system tray".to_string())?;

    TrayIconBuilder::with_id(TRAY_ICON_ID)
        .icon(icon)
        .tooltip("Operon")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            MENU_SHOW_ID => restore_main_window(app),
            MENU_NEW_WINDOW_ID => {
                let _ = crate::create_desktop_window(app);
            }
            MENU_QUIT_ID => {
                crate::updater::schedule_staged_update_on_exit(app, false);
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                restore_main_window(tray.app_handle());
            }
        })
        .build(app)
        .map_err(|e| format!("failed to build system tray icon: {e}"))
}

/// Formats the quoted executable command stored in Windows `HKCU\...\Run`.
#[cfg(any(target_os = "windows", test))]
#[must_use]
fn format_windows_run_command(exe_path: &Path) -> String {
    format!("\"{}\"", exe_path.display())
}

/// Generates a macOS `LaunchAgent` plist launching `exe_path` on login.
#[cfg(any(target_os = "macos", test))]
#[must_use]
fn build_macos_launch_agent_plist(exe_path: &Path) -> String {
    let escaped = exe_path
        .display()
        .to_string()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{MACOS_LAUNCH_AGENT_LABEL}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{escaped}</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
</dict>
</plist>
"#
    )
}

/// Generates a Linux XDG autostart `.desktop` file launching `exe_path` on login.
#[cfg(any(not(any(target_os = "windows", target_os = "macos")), test))]
#[must_use]
fn build_linux_desktop_entry(exe_path: &Path) -> String {
    let escaped = exe_path.display().to_string().replace('"', "\\\"");
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Operon\n\
         Comment=Operon Desktop AI Assistant\n\
         Exec=\"{escaped}\"\n\
         Terminal=false\n\
         X-GNOME-Autostart-enabled=true\n"
    )
}

/// Registers or unregisters Operon Desktop in the current user's OS login startup.
pub fn sync_autostart(enabled: bool) -> Result<(), String> {
    let exe_path = std::env::current_exe()
        .map_err(|e| format!("failed to resolve current executable path: {e}"))?;

    #[cfg(target_os = "windows")]
    {
        use winreg::RegKey;
        use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};

        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        if enabled {
            let (run_key, _) = hkcu
                .create_subkey(WINDOWS_RUN_SUBKEY)
                .map_err(|e| format!("failed to open Windows Run registry key: {e}"))?;
            let command = format_windows_run_command(&exe_path);
            run_key
                .set_value(WINDOWS_RUN_KEY_NAME, &command)
                .map_err(|e| format!("failed to write Windows Run registry value: {e}"))?;
        } else {
            match hkcu.open_subkey_with_flags(WINDOWS_RUN_SUBKEY, KEY_SET_VALUE) {
                Ok(run_key) => match run_key.delete_value(WINDOWS_RUN_KEY_NAME) {
                    Ok(()) => {}
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                    Err(err) => {
                        return Err(format!(
                            "failed to remove Windows Run registry value: {err}"
                        ));
                    }
                },
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => {
                    return Err(format!("failed to open Windows Run registry key: {err}"));
                }
            }
        }
        Ok(())
    }

    #[cfg(target_os = "macos")]
    {
        let home = std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .ok_or_else(|| "cannot resolve HOME directory for LaunchAgent".to_string())?;
        let agents_dir = home.join("Library").join("LaunchAgents");
        let plist_path = agents_dir.join(format!("{MACOS_LAUNCH_AGENT_LABEL}.plist"));
        if enabled {
            std::fs::create_dir_all(&agents_dir)
                .map_err(|e| format!("failed to create LaunchAgents directory: {e}"))?;
            let plist = build_macos_launch_agent_plist(&exe_path);
            std::fs::write(&plist_path, plist)
                .map_err(|e| format!("failed to write LaunchAgent plist: {e}"))?;
        } else if plist_path.exists() {
            std::fs::remove_file(&plist_path)
                .map_err(|e| format!("failed to remove LaunchAgent plist: {e}"))?;
        }
        Ok(())
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let config_dir = std::env::var_os("XDG_CONFIG_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config"))
            })
            .ok_or_else(|| "cannot resolve XDG config directory for autostart".to_string())?;
        let autostart_dir = config_dir.join("autostart");
        let desktop_path = autostart_dir.join("operon.desktop");
        if enabled {
            std::fs::create_dir_all(&autostart_dir)
                .map_err(|e| format!("failed to create XDG autostart directory: {e}"))?;
            let entry = build_linux_desktop_entry(&exe_path);
            std::fs::write(&desktop_path, entry)
                .map_err(|e| format!("failed to write XDG autostart entry: {e}"))?;
        } else if desktop_path.exists() {
            std::fs::remove_file(&desktop_path)
                .map_err(|e| format!("failed to remove XDG autostart entry: {e}"))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn normalize_behavior_clears_dependent_flags_when_tray_disabled() {
        let raw = AppBehaviorConfig {
            autostart_enabled: true,
            minimize_to_tray_enabled: false,
            start_minimized: true,
            close_button_action: CloseButtonAction::MinimizeToTray,
            ..AppBehaviorConfig::default()
        };

        let normalized = normalize_behavior(raw);
        assert!(normalized.autostart_enabled);
        assert!(!normalized.minimize_to_tray_enabled);
        assert!(!normalized.start_minimized);
        assert_eq!(normalized.close_button_action, CloseButtonAction::ExitApp);
    }

    #[test]
    fn window_decision_helpers_respect_tray_and_label() {
        let mut cfg = AppBehaviorConfig {
            minimize_to_tray_enabled: true,
            start_minimized: true,
            close_button_action: CloseButtonAction::MinimizeToTray,
            ..AppBehaviorConfig::default()
        };

        assert!(should_start_hidden(&cfg));
        assert!(should_hide_on_minimize(&cfg));
        assert!(should_hide_on_close(&cfg, "main"));
        assert!(!should_hide_on_close(&cfg, "main-1"));

        cfg.close_button_action = CloseButtonAction::ExitApp;
        assert!(!should_hide_on_close(&cfg, "main"));

        cfg.minimize_to_tray_enabled = false;
        let normalized = normalize_behavior(cfg);
        assert!(!should_start_hidden(&normalized));
        assert!(!should_hide_on_minimize(&normalized));
        assert!(!should_hide_on_close(&normalized, "main"));
    }

    #[test]
    fn load_behavior_from_path_reads_valid_json_and_falls_back_on_missing() {
        let missing = PathBuf::from("/nonexistent/operon/config.json");
        assert_eq!(
            load_behavior_from_path(&missing),
            AppBehaviorConfig::default()
        );

        let temp_dir = std::env::temp_dir().join(format!(
            "operon_desktop_behavior_test_{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&temp_dir).expect("create temp dir");
        let cfg_path = temp_dir.join("config.json");

        let mut cfg = AppConfig::default();
        cfg.behavior.autostart_enabled = true;
        cfg.behavior.minimize_to_tray_enabled = true;
        cfg.behavior.start_minimized = true;
        cfg.behavior.close_button_action = CloseButtonAction::MinimizeToTray;
        std::fs::write(&cfg_path, serde_json::to_string_pretty(&cfg).unwrap())
            .expect("write temp config");

        let loaded = load_behavior_from_path(&cfg_path);
        assert_eq!(loaded, cfg.behavior);

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn autostart_payload_builders_quote_and_escape_paths_with_spaces() {
        let win_path = PathBuf::from(r"C:\Program Files\Operon\operon-desktop.exe");
        assert_eq!(
            format_windows_run_command(&win_path),
            r#""C:\Program Files\Operon\operon-desktop.exe""#
        );

        let mac_path = PathBuf::from("/Applications/Operon & AI/Operon.app/Contents/MacOS/operon");
        let plist = build_macos_launch_agent_plist(&mac_path);
        assert!(plist.contains("<string>dev.operon.client</string>"));
        assert!(plist.contains("Operon &amp; AI"));
        assert!(plist.contains("<key>RunAtLoad</key>"));

        let linux_path = PathBuf::from("/opt/Operon Desktop/operon-desktop");
        let desktop = build_linux_desktop_entry(&linux_path);
        assert!(desktop.contains("Exec=\"/opt/Operon Desktop/operon-desktop\""));
        assert!(desktop.contains("X-GNOME-Autostart-enabled=true"));
    }
}
