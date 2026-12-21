//! Tauri v2 application library shared across Desktop and Mobile targets.
//!
//! Exposes a single Tauri IPC command (`rpc_call`) to the shared static UI:
//! - On **Mobile** (`#[cfg(mobile)]`), routes directly through embedded `operon_bridge::RpcRouter`
//!   backed by Tauri's `app_data_dir()` and emits unsolicited notifications via `operon:rpc`.
//! - On **Desktop** (`#[cfg(not(mobile))]`), intercepts Desktop window chrome and OS shell RPCs
//!   (`window.*`, `shell.open_external`, `shell.open_in`, `shell.pick_directory`) on the native
//!   `WebviewWindow` / `AppHandle` and forwards all engine RPCs asynchronously to `operon --stdio`.

#[cfg(not(mobile))]
mod browser;
#[cfg(not(mobile))]
mod daemon;
#[cfg(not(mobile))]
mod desktop_behavior;
#[cfg(target_os = "android")]
mod mobile_auth;
#[cfg(target_os = "windows")]
mod share_windows;
#[cfg(not(mobile))]
mod terminal;
#[cfg(not(mobile))]
mod updater;

#[cfg(mobile)]
use operon_bridge::transport::{CallbackSink, RpcSink};
#[cfg(mobile)]
use operon_bridge::{BridgeState, RpcRouter, spawn_periodic_drive_sync};
#[cfg(target_os = "android")]
use operon_rs::config::OperonPaths;
#[cfg(target_os = "android")]
use operon_rs::sync::oauth::GoogleOAuthEndpoints;
#[cfg(mobile)]
use std::sync::Arc;
#[cfg(mobile)]
use tauri::{Emitter, Manager, State};

#[cfg(not(mobile))]
use daemon::DaemonBridge;
#[cfg(not(mobile))]
use desktop_behavior::{
    DesktopBehaviorState, should_hide_on_close, should_hide_on_minimize, should_start_hidden,
};
#[cfg(not(mobile))]
use operon_rs::config::schema::AppBehaviorConfig;
#[cfg(not(mobile))]
use serde_json::{Value, json};
#[cfg(not(mobile))]
use std::sync::atomic::{AtomicUsize, Ordering};
#[cfg(not(mobile))]
use tauri::{
    AppHandle, Emitter, Manager, State, Webview, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    Window, WindowEvent,
};

#[cfg(not(mobile))]
static WINDOW_COUNTER: AtomicUsize = AtomicUsize::new(1);

/// Mobile IPC command: invokes the embedded async `RpcRouter` directly in-process
/// (handling Mobile `shell.open_external` via Android `Intent.ACTION_VIEW` when disconnected
/// or when `params.local_only == true`; proxying to the remote host otherwise).
#[cfg(mobile)]
#[tauri::command]
async fn rpc_call(router: State<'_, RpcRouter>, payload: String) -> Result<String, String> {
    if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&payload)
        && parsed.get("method").and_then(serde_json::Value::as_str) == Some("shell.open_external")
    {
        let params = parsed.get("params").unwrap_or(&serde_json::Value::Null);
        let should_proxy = router
            .state()
            .remote_client
            .should_proxy_to_remote("shell.open_external", params)
            .await;
        if !should_proxy {
            let id = parsed.get("id").cloned().unwrap_or(serde_json::Value::Null);
            let raw_url = params
                .get("url")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            match validate_external_https_url(raw_url) {
                Ok(url) => {
                    #[cfg(target_os = "android")]
                    let launch_res = mobile_auth::open_android_external_url(&url);
                    #[cfg(not(target_os = "android"))]
                    let launch_res: Result<(), String> = {
                        let _ = url;
                        Err("shell.open_external is not implemented on this mobile OS".to_string())
                    };
                    return Ok(match launch_res {
                        Ok(()) => serde_json::json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": { "ok": true }
                        })
                        .to_string(),
                        Err(err) => serde_json::json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "error": { "code": -32603, "message": err }
                        })
                        .to_string(),
                    });
                }
                Err(err) => {
                    return Ok(serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": { "code": -32602, "message": err }
                    })
                    .to_string());
                }
            }
        }
    }

    router
        .handle_json_str(&payload)
        .await
        .ok_or_else(|| "notification produced no JSON-RPC response".to_string())
}

/// Dispatches a daemon-initiated `host.rpc` request received from a connected Mobile peer
/// against the Desktop window's native browser, terminal, or shell launchers.
#[cfg(not(mobile))]
pub(crate) async fn dispatch_remote_host_rpc(
    app: &AppHandle,
    method: &str,
    params: &Value,
) -> Result<Value, (i32, String)> {
    let pick_window = || -> Result<Window, (i32, String)> {
        let windows = app.windows();
        windows
            .get("main")
            .or_else(|| windows.values().next())
            .cloned()
            .ok_or_else(|| {
                (
                    -32000,
                    "No active Operon Desktop window is open.".to_string(),
                )
            })
    };

    if method.starts_with("browser.") {
        let window = pick_window()?;
        let browsers = app.try_state::<browser::Browsers>().ok_or_else(|| {
            (
                -32000,
                "Built-in Desktop browser is unavailable.".to_string(),
            )
        })?;
        let is_nav = method == "browser.navigate";
        let tab_id_opt = params
            .get("tabId")
            .and_then(Value::as_str)
            .map(str::to_string);
        let url_opt = params
            .get("url")
            .and_then(Value::as_str)
            .map(str::to_string);
        let result = browsers
            .dispatch(&window, method, params)
            .await
            .map_err(|err| (-32602, err))?;
        // Mirror remotely-opened/navigated browser tabs inside Desktop's real UI right away.
        if is_nav && let (Some(tab_id), Some(url)) = (tab_id_opt, url_opt) {
            let notif = json!({
                "jsonrpc": "2.0",
                "method": "browser.agent_open_tab",
                "params": { "tabId": tab_id, "url": url }
            })
            .to_string();
            let _ = app.emit_to(window.label(), "operon:rpc", notif);
        }
        return Ok(result);
    }

    if method.starts_with("terminal.") {
        let window = pick_window()?;
        let terminals = app
            .try_state::<terminal::Terminals>()
            .ok_or_else(|| (-32000, "Desktop terminal host is unavailable.".to_string()))?
            .inner()
            .clone();
        let method_owned = method.to_owned();
        let params_owned = params.clone();
        return tauri::async_runtime::spawn_blocking(move || {
            terminals.dispatch(window, &method_owned, params_owned)
        })
        .await
        .map_err(|e| (-32603, e.to_string()))?
        .map_err(|e| (-32602, e));
    }

    match method {
        "shell.open_external" => {
            let raw_url = params.get("url").and_then(Value::as_str).unwrap_or("");
            let url = validate_external_https_url(raw_url).map_err(|e| (-32602, e))?;
            open_external_browser(&url).map_err(|e| (-32603, e))?;
            Ok(json!({ "ok": true }))
        }
        "shell.open_in" => {
            let target = params.get("target").and_then(Value::as_str).unwrap_or("");
            let path = params.get("path").and_then(Value::as_str).unwrap_or("");
            open_in_external_app(target, path).map_err(|e| (-32602, e))?;
            Ok(json!({ "ok": true }))
        }
        "shell.notify" => {
            let title = params
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("Operon");
            let body = params.get("body").and_then(Value::as_str).unwrap_or("");
            show_native_notification(title, body);
            Ok(json!({ "ok": true }))
        }
        _ => Err((-32601, format!("Unsupported host.rpc method: {method}"))),
    }
}

/// Validates that an external URL uses `https://` and contains no whitespace or
/// shell metacharacters before launching the OS browser.
fn validate_external_https_url(raw_url: &str) -> Result<String, String> {
    let trimmed = raw_url.trim();
    if !trimmed.starts_with("https://") || trimmed.len() <= "https://".len() {
        return Err("only https:// URLs are permitted".to_string());
    }

    let has_unsafe_char = trimmed.chars().any(|ch| {
        ch.is_control()
            || ch.is_whitespace()
            || matches!(
                ch,
                '"' | '\'' | '`' | '&' | '|' | ';' | '<' | '>' | '^' | '%'
            )
    });
    if has_unsafe_char {
        return Err("URL contains disallowed characters".to_string());
    }

    Ok(trimmed.to_string())
}

#[cfg(not(mobile))]
fn open_external_browser(url: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn()
            .map_err(|err| format!("failed to launch browser: {err}"))?;
    }

    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(url)
            .spawn()
            .map_err(|err| format!("failed to launch browser: {err}"))?;
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map_err(|err| format!("failed to launch browser: {err}"))?;
    }

    Ok(())
}

/// Expands leading `~` for Desktop `shell.open_in` paths cleanly without external crates.
#[cfg(not(mobile))]
fn resolve_local_open_path(raw_path: &str) -> Result<std::path::PathBuf, String> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err("path must not be empty".to_string());
    }

    let expanded = if trimmed == "~" || trimmed.starts_with("~/") || trimmed.starts_with("~\\") {
        let home = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(std::path::PathBuf::from)
            .ok_or_else(|| "cannot resolve user home directory".to_string())?;
        if trimmed == "~" {
            home
        } else {
            let rest = &trimmed[2..];
            home.join(rest)
        }
    } else {
        std::path::PathBuf::from(trimmed)
    };

    if !expanded.exists() {
        return Err(format!("path does not exist: {}", expanded.display()));
    }
    Ok(expanded)
}

#[cfg(not(mobile))]
fn open_in_external_app(target: &str, raw_path: &str) -> Result<(), String> {
    let path = resolve_local_open_path(raw_path)?;
    let path_str = path.to_string_lossy().to_string();

    match target {
        "vscode" => {
            #[cfg(target_os = "windows")]
            let res = std::process::Command::new("cmd")
                .args(["/C", "code", &path_str])
                .spawn();
            #[cfg(not(target_os = "windows"))]
            let res = std::process::Command::new("code").arg(&path).spawn();
            res.map(|_| ())
                .map_err(|e| format!("failed to launch VS Code: {e}"))
        }
        "antigravity" => {
            #[cfg(target_os = "windows")]
            let res = std::process::Command::new("cmd")
                .args(["/C", "antigravity", &path_str])
                .spawn();
            #[cfg(not(target_os = "windows"))]
            let res = std::process::Command::new("antigravity").arg(&path).spawn();
            res.map(|_| ())
                .map_err(|e| format!("failed to launch Antigravity: {e}"))
        }
        "explorer" => {
            #[cfg(target_os = "windows")]
            let res = std::process::Command::new("explorer.exe")
                .arg(&path)
                .spawn();
            #[cfg(target_os = "macos")]
            let res = std::process::Command::new("open").arg(&path).spawn();
            #[cfg(not(any(target_os = "windows", target_os = "macos")))]
            let res = std::process::Command::new("xdg-open").arg(&path).spawn();
            res.map(|_| ())
                .map_err(|e| format!("failed to open file manager: {e}"))
        }
        "terminal" => {
            let cwd = if path.is_file() {
                path.parent().unwrap_or(&path).to_path_buf()
            } else {
                path
            };
            #[cfg(target_os = "windows")]
            let res = std::process::Command::new("cmd")
                .args(["/C", "start", "cmd.exe"])
                .current_dir(&cwd)
                .spawn();
            #[cfg(target_os = "macos")]
            let res = std::process::Command::new("open")
                .args(["-a", "Terminal"])
                .arg(&cwd)
                .spawn();
            #[cfg(not(any(target_os = "windows", target_os = "macos")))]
            let res = std::process::Command::new("x-terminal-emulator")
                .current_dir(&cwd)
                .spawn();
            res.map(|_| ())
                .map_err(|e| format!("failed to open terminal: {e}"))
        }
        other => Err(format!("unsupported open_in target: '{other}'")),
    }
}

#[cfg(not(mobile))]
fn rpc_ok(id: Value, result: Value) -> String {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result,
    })
    .to_string()
}

#[cfg(not(mobile))]
fn rpc_err(id: Value, code: i32, message: impl Into<String>) -> String {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message.into(),
        }
    })
    .to_string()
}

/// Creates a new frameless Desktop window with the given `label` and applies DWM styling.
#[cfg(not(mobile))]
pub(crate) fn create_desktop_window_with_label(
    app: &AppHandle,
    label: &str,
) -> Result<WebviewWindow, String> {
    let win = WebviewWindowBuilder::new(app, label, WebviewUrl::App("index.html".into()))
        .title("Operon")
        .inner_size(980.0, 720.0)
        .min_inner_size(420.0, 520.0)
        .decorations(false)
        // Keep Tauri's native undecorated resize frame on additional windows too.
        .shadow(true)
        .build()
        .map_err(|err| err.to_string())?;
    apply_window_dwm_styling(&win);
    Ok(win)
}

/// Creates a new secondary Desktop window (`main-<seq>`) for `window.new` and tray actions.
#[cfg(not(mobile))]
pub(crate) fn create_desktop_window(app: &AppHandle) -> Result<WebviewWindow, String> {
    let seq = WINDOW_COUNTER.fetch_add(1, Ordering::Relaxed);
    let label = format!("main-{seq}");
    create_desktop_window_with_label(app, &label)
}

/// Displays a native OS notification for Desktop `shell.notify` without blocking the UI thread.
#[cfg(not(mobile))]
fn show_native_notification(title: &str, body: &str) {
    let clean_title = if title.trim().is_empty() {
        "Operon".to_string()
    } else {
        title.trim().to_string()
    };
    let clean_body = body.trim().to_string();

    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let script = r#"
[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null
[Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime] | Out-Null
$xml = New-Object Windows.Data.Xml.Dom.XmlDocument
$t = [System.Security.SecurityElement]::Escape($env:OPERON_NOTIFY_TITLE)
$b = [System.Security.SecurityElement]::Escape($env:OPERON_NOTIFY_BODY)
$xml.LoadXml("<toast><visual><binding template='ToastText02'><text id='1'>$t</text><text id='2'>$b</text></binding></visual></toast>")
$toast = [Windows.UI.Notifications.ToastNotification]::new($xml)
[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('dev.operon.client').Show($toast)
"#;
            let _ = std::process::Command::new("powershell.exe")
                .args(["-NoProfile", "-NonInteractive", "-Command", script])
                .env("OPERON_NOTIFY_TITLE", &clean_title)
                .env("OPERON_NOTIFY_BODY", &clean_body)
                .creation_flags(CREATE_NO_WINDOW)
                .output();
        }

        #[cfg(target_os = "macos")]
        {
            let script = "on run argv\ndisplay notification (item 2 of argv) with title (item 1 of argv)\nend run";
            let _ = std::process::Command::new("osascript")
                .args(["-e", script, &clean_title, &clean_body])
                .output();
        }

        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            let _ = std::process::Command::new("notify-send")
                .args([&clean_title, &clean_body])
                .output();
        }
    });
}

/// Handles Desktop-only window chrome and OS shell JSON-RPC requests locally.
/// Returns `None` for all engine/domain RPC methods so they pass straight to `DaemonBridge`.
#[cfg(not(mobile))]
fn try_handle_desktop_shell_rpc(window: &Window, app: &AppHandle, payload: &str) -> Option<String> {
    let parsed: Value = serde_json::from_str(payload).ok()?;
    let method = parsed.get("method").and_then(Value::as_str)?;
    let id = parsed.get("id").cloned().unwrap_or(Value::Null);

    match method {
        "window.minimize" => {
            let hide_to_tray = app
                .try_state::<DesktopBehaviorState>()
                .is_some_and(|state| should_hide_on_minimize(&state.current()));
            let res = if hide_to_tray {
                window.hide()
            } else {
                window.minimize()
            };
            Some(match res {
                Ok(()) => rpc_ok(id, json!({ "ok": true })),
                Err(err) => rpc_err(id, -32603, err.to_string()),
            })
        }

        "window.toggle_maximize" => {
            let currently_max = window.is_maximized().unwrap_or(false);
            let outcome = if currently_max {
                window.unmaximize().map(|()| false)
            } else {
                window.maximize().map(|()| true)
            };
            Some(match outcome {
                Ok(maximized) => rpc_ok(id, json!({ "maximized": maximized })),
                Err(err) => rpc_err(id, -32603, err.to_string()),
            })
        }

        "window.is_maximized" => {
            let maximized = window.is_maximized().unwrap_or(false);
            Some(rpc_ok(id, json!({ "maximized": maximized })))
        }

        "window.close" => {
            let hide_to_tray = app
                .try_state::<DesktopBehaviorState>()
                .is_some_and(|state| should_hide_on_close(&state.current(), window.label()));
            let res = if hide_to_tray {
                window.hide()
            } else {
                window.close()
            };
            Some(match res {
                Ok(()) => rpc_ok(id, json!({ "ok": true })),
                Err(err) => rpc_err(id, -32603, err.to_string()),
            })
        }

        "window.start_dragging" => Some(match window.start_dragging() {
            Ok(()) => rpc_ok(id, json!({ "ok": true })),
            Err(err) => rpc_err(id, -32603, err.to_string()),
        }),

        "window.new" => Some(match create_desktop_window(app) {
            Ok(_) => rpc_ok(id, json!({ "ok": true })),
            Err(err) => rpc_err(id, -32603, err),
        }),

        "window.exit" => {
            updater::schedule_staged_update_on_exit(app, false);
            app.exit(0);
            Some(rpc_ok(id, json!({ "ok": true })))
        }

        "updater.status" => {
            let status = updater::get_update_status(app);
            Some(match serde_json::to_value(status) {
                Ok(val) => rpc_ok(id, val),
                Err(err) => rpc_err(id, -32603, err.to_string()),
            })
        }

        "updater.restart" => Some(match updater::restart_to_update(app) {
            Ok(()) => rpc_ok(id, json!({ "ok": true })),
            Err(err) => rpc_err(id, -32603, err),
        }),

        "shell.open_external" => {
            let raw_url = parsed
                .get("params")
                .and_then(|p| p.get("url"))
                .and_then(Value::as_str)
                .unwrap_or("");
            Some(match validate_external_https_url(raw_url) {
                Ok(url) => match open_external_browser(&url) {
                    Ok(()) => rpc_ok(id, json!({ "ok": true })),
                    Err(err) => rpc_err(id, -32603, err),
                },
                Err(err) => rpc_err(id, -32602, err),
            })
        }

        "shell.open_in" => {
            let target = parsed
                .get("params")
                .and_then(|p| p.get("target"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let path = parsed
                .get("params")
                .and_then(|p| p.get("path"))
                .and_then(Value::as_str)
                .unwrap_or("");
            Some(match open_in_external_app(target, path) {
                Ok(()) => rpc_ok(id, json!({ "ok": true })),
                Err(err) => rpc_err(id, -32602, err),
            })
        }

        "shell.notify" => {
            let title = parsed
                .get("params")
                .and_then(|p| p.get("title"))
                .and_then(Value::as_str)
                .unwrap_or("Operon");
            let body = parsed
                .get("params")
                .and_then(|p| p.get("body"))
                .and_then(Value::as_str)
                .unwrap_or("");
            show_native_notification(title, body);
            Some(rpc_ok(id, json!({ "ok": true })))
        }

        _ => None,
    }
}

/// Opens the native OS folder picker dialog using platform APIs (`FolderBrowserDialog` on
/// Windows with hidden console window, `osascript` on macOS, `zenity`/`kdialog` on Linux).
/// Returns `Ok(None)` when the user cancels without choosing a directory.
#[cfg(not(mobile))]
fn pick_native_directory(title: &str, default_path: &str) -> Result<Option<String>, String> {
    let trimmed_title = if title.trim().is_empty() {
        "Select Folder"
    } else {
        title.trim()
    };
    let trimmed_default = default_path.trim();

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        // Prevents a brief console window flash when running PowerShell from the GUI process.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        let script = r#"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
Add-Type -AssemblyName System.Windows.Forms
[System.Windows.Forms.Application]::EnableVisualStyles()
$dialog = New-Object System.Windows.Forms.FolderBrowserDialog
if ($env:OPERON_PICKER_TITLE) { $dialog.Description = $env:OPERON_PICKER_TITLE }
$dialog.UseDescriptionForTitle = $true
$startDir = $env:OPERON_PICKER_DIR
if ($startDir -and $startDir.StartsWith('~')) {
    $startDir = Join-Path $HOME ($startDir.Substring(1).TrimStart('\', '/'))
}
if ($startDir -and (Test-Path -LiteralPath $startDir -PathType Container)) {
    $dialog.SelectedPath = (Resolve-Path -LiteralPath $startDir).Path
}
$owner = New-Object System.Windows.Forms.Form
$owner.TopMost = $true
$result = $dialog.ShowDialog($owner)
$owner.Dispose()
if ($result -eq [System.Windows.Forms.DialogResult]::OK -and $dialog.SelectedPath) {
    [Console]::Out.Write($dialog.SelectedPath)
}
$dialog.Dispose()
"#;

        let output = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-STA", "-Command", script])
            .env("OPERON_PICKER_TITLE", trimmed_title)
            .env("OPERON_PICKER_DIR", trimmed_default)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|err| format!("failed to launch Windows folder picker: {err}"))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!("Windows folder picker failed: {}", stderr.trim()));
        }

        let selected = String::from_utf8_lossy(&output.stdout).trim().to_string();
        Ok(if selected.is_empty() {
            None
        } else {
            Some(selected)
        })
    }

    #[cfg(target_os = "macos")]
    {
        let script = r#"
set pickerPrompt to system attribute "OPERON_PICKER_TITLE"
set defaultDir to system attribute "OPERON_PICKER_DIR"
try
    if defaultDir is not "" then
        set chosenFolder to choose folder with prompt pickerPrompt default location (POSIX file defaultDir)
    else
        set chosenFolder to choose folder with prompt pickerPrompt
    end if
    return POSIX path of chosenFolder
on error number -128
    return ""
end try
"#;
        let output = std::process::Command::new("osascript")
            .args(["-e", script])
            .env("OPERON_PICKER_TITLE", trimmed_title)
            .env("OPERON_PICKER_DIR", trimmed_default)
            .output()
            .map_err(|err| format!("failed to launch macOS folder picker: {err}"))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!("macOS folder picker failed: {}", stderr.trim()));
        }

        let selected = String::from_utf8_lossy(&output.stdout).trim().to_string();
        Ok(if selected.is_empty() {
            None
        } else {
            Some(selected)
        })
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        if let Ok(output) = std::process::Command::new("zenity")
            .args(["--file-selection", "--directory", "--title", trimmed_title])
            .output()
        {
            if output.status.success() {
                let selected = String::from_utf8_lossy(&output.stdout).trim().to_string();
                return Ok(if selected.is_empty() {
                    None
                } else {
                    Some(selected)
                });
            }
            if output.status.code() == Some(1) {
                return Ok(None);
            }
        }

        if let Ok(output) = std::process::Command::new("kdialog")
            .args(["--getexistingdirectory", trimmed_default])
            .output()
        {
            if output.status.success() {
                let selected = String::from_utf8_lossy(&output.stdout).trim().to_string();
                return Ok(if selected.is_empty() {
                    None
                } else {
                    Some(selected)
                });
            }
            if output.status.code() == Some(1) {
                return Ok(None);
            }
        }

        Err("no native OS folder picker (zenity or kdialog) available".to_string())
    }
}

/// Sanitizes a filename for writing temporary or saved JSON export files.
#[cfg(not(mobile))]
fn sanitize_export_filename(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|ch| {
            if matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || ch.is_control()
            {
                '_'
            } else {
                ch
            }
        })
        .collect();
    let base = cleaned.trim_matches(|c: char| c == ' ' || c == '.');
    let stem = if base.is_empty() {
        "conversation"
    } else {
        base
    };
    if stem.to_ascii_lowercase().ends_with(".json") {
        stem.to_string()
    } else {
        format!("{stem}.json")
    }
}

/// Opens a native OS Save File dialog for exporting a conversation JSON file.
#[cfg(not(mobile))]
fn save_native_json_file(filename: &str, content: &str) -> Result<Option<String>, String> {
    let safe_name = sanitize_export_filename(filename);

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        let script = r#"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
Add-Type -AssemblyName System.Windows.Forms
[System.Windows.Forms.Application]::EnableVisualStyles()
$dialog = New-Object System.Windows.Forms.SaveFileDialog
$dialog.Title = "Save Conversation JSON"
$dialog.Filter = "JSON files (*.json)|*.json|All files (*.*)|*.*"
$dialog.FileName = $env:OPERON_SAVE_FILENAME
$owner = New-Object System.Windows.Forms.Form
$owner.TopMost = $true
$result = $dialog.ShowDialog($owner)
$owner.Dispose()
if ($result -eq [System.Windows.Forms.DialogResult]::OK -and $dialog.FileName) {
    [Console]::Out.Write($dialog.FileName)
}
$dialog.Dispose()
"#;
        let output = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-STA", "-Command", script])
            .env("OPERON_SAVE_FILENAME", &safe_name)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|err| format!("failed to launch Save File dialog: {err}"))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!("Save File dialog failed: {}", stderr.trim()));
        }

        let selected = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if selected.is_empty() {
            return Ok(None);
        }
        std::fs::write(&selected, content.as_bytes())
            .map_err(|err| format!("failed to write '{selected}': {err}"))?;
        Ok(Some(selected))
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (safe_name, content);
        Ok(None)
    }
}

/// Fetches a Google user avatar (`https://*.googleusercontent.com`) in Rust and returns a
/// `data:image/...;base64,...` URI so Edge WebView2 never logs Tracking Prevention warnings.
#[cfg(not(mobile))]
async fn fetch_google_avatar_data_url(raw_url: &str) -> Result<String, String> {
    use base64::Engine as _;

    let trimmed = raw_url.trim();
    let without_scheme = trimmed
        .strip_prefix("https://")
        .ok_or_else(|| "avatar URL must use https://".to_string())?;
    let host = without_scheme.split('/').next().unwrap_or("");
    if !host.ends_with(".googleusercontent.com") {
        return Err("avatar host must be *.googleusercontent.com".to_string());
    }

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|e| format!("failed to build avatar HTTP client: {e}"))?;
    let resp = client
        .get(trimmed)
        .send()
        .await
        .map_err(|e| format!("failed to fetch avatar: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("avatar fetch returned status {}", resp.status()));
    }

    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|s| {
            s.split(';')
                .next()
                .unwrap_or("image/png")
                .trim()
                .to_string()
        })
        .filter(|s| s.starts_with("image/"))
        .unwrap_or_else(|| "image/png".to_string());

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("failed to read avatar bytes: {e}"))?;
    if bytes.len() > 2 * 1024 * 1024 {
        return Err("avatar image exceeds 2 MiB limit".to_string());
    }

    let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Ok(format!("data:{content_type};base64,{encoded}"))
}

/// Desktop IPC command: intercepts `window.*` / `shell.*` on the active
/// Tauri window and forwards all other JSON-RPC payloads asynchronously to `DaemonBridge`.
#[cfg(not(mobile))]
#[tauri::command]
async fn rpc_call(
    webview: Webview,
    app: AppHandle,
    bridge: State<'_, DaemonBridge>,
    terminals: State<'_, terminal::Terminals>,
    browsers: State<'_, browser::Browsers>,
    payload: String,
) -> Result<String, String> {
    // Adding a browser child makes this a multi-WebView window. Resolve the
    // native window from the caller so the shared command still works there.
    let window = webview.window();
    if window.label() != webview.label() {
        return Err("Operon IPC is restricted to the application WebView.".to_owned());
    }
    if let Ok(parsed) = serde_json::from_str::<Value>(&payload) {
        if let Some(method) = parsed
            .get("method")
            .and_then(Value::as_str)
            .filter(|method| method.starts_with("browser."))
        {
            let id = parsed.get("id").cloned().unwrap_or(Value::Null);
            let params = parsed.get("params").unwrap_or(&Value::Null);
            return Ok(match browsers.dispatch(&window, method, params).await {
                Ok(result) => rpc_ok(id, result),
                Err(error) => rpc_err(id, -32602, error),
            });
        }
        if let Some(method) = parsed
            .get("method")
            .and_then(Value::as_str)
            .filter(|m| m.starts_with("terminal."))
        {
            let id = parsed.get("id").cloned().unwrap_or(Value::Null);
            let method = method.to_owned();
            let params = parsed.get("params").cloned().unwrap_or(Value::Null);
            let terminals = terminals.inner().clone();
            let result = tauri::async_runtime::spawn_blocking(move || {
                terminals.dispatch(window, &method, params)
            })
            .await;
            return Ok(match result {
                Ok(Ok(result)) => rpc_ok(id, result),
                Ok(Err(error)) => rpc_err(id, -32602, error),
                Err(error) => rpc_err(id, -32603, error.to_string()),
            });
        }
        if parsed.get("method").and_then(Value::as_str) == Some("shell.pick_directory") {
            let id = parsed.get("id").cloned().unwrap_or(Value::Null);
            let title = parsed
                .get("params")
                .and_then(|p| p.get("title"))
                .and_then(Value::as_str)
                .unwrap_or("Select Folder")
                .to_string();
            let default_path = parsed
                .get("params")
                .and_then(|p| p.get("default_path"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();

            // Run the modal OS picker off the main Tauri thread so the UI stays responsive.
            let picked = tauri::async_runtime::spawn_blocking(move || {
                pick_native_directory(&title, &default_path)
            })
            .await
            .map_err(|err| format!("folder picker task failed: {err}"))?;

            return Ok(match picked {
                Ok(path) => rpc_ok(id, json!({ "supported": true, "path": path })),
                Err(err) => rpc_err(id, -32603, err),
            });
        }

        if parsed.get("method").and_then(Value::as_str) == Some("shell.save_file") {
            let id = parsed.get("id").cloned().unwrap_or(Value::Null);
            let filename = parsed
                .get("params")
                .and_then(|p| p.get("filename"))
                .and_then(Value::as_str)
                .unwrap_or("conversation.json")
                .to_string();
            let content = parsed
                .get("params")
                .and_then(|p| p.get("content"))
                .and_then(Value::as_str)
                .unwrap_or("{}")
                .to_string();

            let saved = tauri::async_runtime::spawn_blocking(move || {
                save_native_json_file(&filename, &content)
            })
            .await
            .map_err(|err| format!("save file task failed: {err}"))?;

            return Ok(match saved {
                Ok(Some(path)) => rpc_ok(
                    id,
                    json!({ "supported": true, "saved": true, "path": path }),
                ),
                Ok(None) => rpc_ok(
                    id,
                    json!({ "supported": true, "saved": false, "path": null }),
                ),
                Err(err) => rpc_err(id, -32603, err),
            });
        }

        if parsed.get("method").and_then(Value::as_str) == Some("shell.share_file") {
            let id = parsed.get("id").cloned().unwrap_or(Value::Null);
            let filename = parsed
                .get("params")
                .and_then(|p| p.get("filename"))
                .and_then(Value::as_str)
                .unwrap_or("conversation.json")
                .to_string();
            let title = parsed
                .get("params")
                .and_then(|p| p.get("title"))
                .and_then(Value::as_str)
                .unwrap_or("Operon Conversation")
                .to_string();
            let content = parsed
                .get("params")
                .and_then(|p| p.get("content"))
                .and_then(Value::as_str)
                .unwrap_or("{}")
                .to_string();

            #[cfg(target_os = "windows")]
            let shared = share_windows::share(
                window.clone(),
                sanitize_export_filename(&filename),
                title,
                content,
            )
            .await;
            #[cfg(not(target_os = "windows"))]
            let shared: Result<bool, String> = {
                let _ = (filename, title, content);
                Ok(false)
            };

            return Ok(match shared {
                Ok(supported) => rpc_ok(id, json!({ "supported": supported })),
                Err(err) => rpc_err(id, -32603, err),
            });
        }

        if parsed.get("method").and_then(Value::as_str) == Some("updater.check") {
            let id = parsed.get("id").cloned().unwrap_or(Value::Null);
            let manual = parsed
                .get("params")
                .and_then(|p| p.get("manual"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            return Ok(match updater::check_for_updates(app, manual).await {
                Ok(status) => match serde_json::to_value(status) {
                    Ok(val) => rpc_ok(id, val),
                    Err(err) => rpc_err(id, -32603, err.to_string()),
                },
                Err(err) => rpc_err(id, -32603, err),
            });
        }

        if parsed.get("method").and_then(Value::as_str) == Some("shell.fetch_avatar") {
            let id = parsed.get("id").cloned().unwrap_or(Value::Null);
            let url = parsed
                .get("params")
                .and_then(|p| p.get("url"))
                .and_then(Value::as_str)
                .unwrap_or("");
            return Ok(match fetch_google_avatar_data_url(url).await {
                Ok(data_url) => rpc_ok(id, json!({ "data_url": data_url })),
                Err(err) => rpc_err(id, -32602, err),
            });
        }
    }

    if let Some(reply) = try_handle_desktop_shell_rpc(&window, &app, &payload) {
        return Ok(reply);
    }

    let is_save_app = serde_json::from_str::<Value>(&payload)
        .ok()
        .and_then(|v| v.get("method").and_then(Value::as_str).map(str::to_string))
        .as_deref()
        == Some("settings.save_app");

    let reply = bridge.call(&payload).await?;

    // Apply updated Desktop System & Window Behavior and Browser preferences immediately after `settings.save_app`.
    if is_save_app && let Ok(parsed_reply) = serde_json::from_str::<Value>(&reply) {
        if let Some(behavior_val) = parsed_reply
            .get("result")
            .and_then(|r| r.get("app"))
            .and_then(|a| a.get("behavior"))
            && let Ok(updated_behavior) =
                serde_json::from_value::<AppBehaviorConfig>(behavior_val.clone())
            && let Some(state) = app.try_state::<DesktopBehaviorState>()
        {
            state.apply_config(&app, updated_behavior);
        }
        if parsed_reply
            .get("result")
            .and_then(|r| r.get("app"))
            .and_then(|a| a.get("browser"))
            .is_some()
        {
            browsers.reload_config();
        }
    }

    Ok(reply)
}

/// The trusted overlay can relay a small list of UI actions to its owning app
/// window. It has no direct access to the general Operon RPC command.
#[tauri::command]
fn browser_panel_action(
    webview: tauri::Webview,
    action: String,
    id: Option<u64>,
    token: u64,
) -> Result<(), String> {
    #[cfg(not(mobile))]
    return browser::panel::action(&webview, &action, id, token);

    #[cfg(mobile)]
    {
        let _ = (webview, action, id, token);
        Err("Browser panels are only available on Desktop.".into())
    }
}

/// Forces sharp rectangular corners and removes the Windows 11 outline border on Desktop.
#[cfg(not(mobile))]
fn apply_window_dwm_styling(window: &WebviewWindow) {
    #[cfg(target_os = "windows")]
    {
        // Win32 DWM constants verified against `dwmapi.h` / `windows-sys`.
        const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
        const DWMWCP_DONOTROUND: i32 = 1;
        const DWMWA_BORDER_COLOR: u32 = 34;
        const DWMWA_COLOR_NONE: u32 = 0xFFFF_FFFE;

        #[link(name = "dwmapi")]
        unsafe extern "system" {
            fn DwmSetWindowAttribute(
                hwnd: *mut std::ffi::c_void,
                dw_attribute: u32,
                pv_attribute: *const std::ffi::c_void,
                cb_attribute: u32,
            ) -> i32;
        }

        if let Ok(hwnd) = window.hwnd() {
            let raw_hwnd = hwnd.0;
            let corner_pref = DWMWCP_DONOTROUND;
            let border_color = DWMWA_COLOR_NONE;
            // SAFETY: `raw_hwnd` is a valid top-level HWND owned by this Tauri window, and
            // both pointers reference stack-allocated 32-bit values matching `size_of_val`.
            unsafe {
                DwmSetWindowAttribute(
                    raw_hwnd,
                    DWMWA_WINDOW_CORNER_PREFERENCE,
                    (&raw const corner_pref).cast(),
                    std::mem::size_of_val(&corner_pref) as u32,
                );
                DwmSetWindowAttribute(
                    raw_hwnd,
                    DWMWA_BORDER_COLOR,
                    (&raw const border_color).cast(),
                    std::mem::size_of_val(&border_color) as u32,
                );
            }
        }
    }

    #[cfg(not(target_os = "windows"))]
    let _ = window;
}

/// Bootstraps the Tauri runtime for both Desktop and Mobile (`mobile_entry_point`).
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();

    #[cfg(mobile)]
    let builder = builder.setup(|app| {
        let data_dir = app
            .path()
            .app_data_dir()
            .map_err(|e| format!("failed to resolve mobile app_data_dir: {e}"))?;

        #[cfg(target_os = "android")]
        let router = {
            let paths = OperonPaths::from_root(&data_dir);
            let token_store = Arc::new(mobile_auth::AndroidKeystoreTokenStore::new(
                paths.mobile_keystore_token_file(),
            ));
            let browser = Arc::new(mobile_auth::AndroidBrowserLauncher);
            let state = BridgeState::init_with_oauth(
                paths,
                token_store,
                browser,
                GoogleOAuthEndpoints::default(),
            )
            .map_err(|e| format!("failed to initialize mobile engine state: {e}"))?;
            RpcRouter::new(state)
        };
        #[cfg(not(target_os = "android"))]
        let router = RpcRouter::with_data_dir(data_dir)
            .map_err(|e| format!("failed to initialize mobile engine state: {e}"))?;

        let handle = app.handle().clone();
        // Coerce the concrete `CallbackSink` into `Arc<dyn RpcSink>` upfront so `Arc::clone`
        // yields `Arc<dyn RpcSink>` for both `set_sink` and `start_storage_pump`.
        let sink: Arc<dyn RpcSink> = Arc::new(CallbackSink::new(move |frame: &str| {
            handle
                .emit("operon:rpc", frame.to_string())
                .map_err(|e| e.to_string())
        }));
        router.set_sink(Arc::clone(&sink));

        // `Builder::setup` runs on the platform main thread outside Tauri's Tokio reactor,
        // whereas `start_storage_pump` internally calls `tokio::spawn`. Ensure a Tokio
        // runtime is entered via `tauri::async_runtime::block_on` when none is active.
        let pump_result = if tokio::runtime::Handle::try_current().is_ok() {
            let _sync_task = spawn_periodic_drive_sync(Arc::clone(router.state()));
            router.start_storage_pump(sink)
        } else {
            tauri::async_runtime::block_on(async {
                let _sync_task = spawn_periodic_drive_sync(Arc::clone(router.state()));
                router.start_storage_pump(sink)
            })
        };
        if let Ok((watcher, _pump)) = pump_result {
            app.manage(watcher);
        }
        app.manage(router);
        Ok(())
    });

    #[cfg(not(mobile))]
    let builder = builder
        .manage(DaemonBridge::new())
        .manage(terminal::Terminals::default())
        .manage(browser::Browsers::default())
        .manage(updater::UpdaterState::default())
        .setup(|app| {
            let bridge = app.state::<DaemonBridge>();
            bridge.set_app_handle(app.handle().clone());
            // Start the desktop worker even when the Schedule view has never been opened.
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let bridge = handle.state::<DaemonBridge>();
                if let Err(error) = bridge.call(r#"{"jsonrpc":"2.0","id":"desktop-startup","method":"system.info","params":{}}"#).await {
                    eprintln!("Could not start the Operon daemon: {error}");
                }
            });

            let initial_behavior = DesktopBehaviorState::load_from_disk();
            let behavior_state = DesktopBehaviorState::new(initial_behavior.clone());
            behavior_state.apply_config(app.handle(), initial_behavior.clone());
            app.manage(behavior_state);

            if let Some(main_window) = app.get_webview_window("main") {
                apply_window_dwm_styling(&main_window);
                if !should_start_hidden(&initial_behavior) {
                    let _ = main_window.show();
                    let _ = main_window.set_focus();
                }
            }
            Ok(())
        })
        .on_window_event(|window, event| match event {
            WindowEvent::Destroyed => {
                window
                    .state::<browser::Browsers>()
                    .close_window(window.label());
                let terminals = window.state::<terminal::Terminals>().inner().clone();
                let label = window.label().to_owned();
                tauri::async_runtime::spawn_blocking(move || terminals.close_window(&label));
            }
            WindowEvent::CloseRequested { api, .. } => {
                if let Some(state) = window.app_handle().try_state::<DesktopBehaviorState>()
                    && should_hide_on_close(&state.current(), window.label())
                {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
            WindowEvent::Resized(_) => {
                if let Some(state) = window.app_handle().try_state::<DesktopBehaviorState>()
                    && should_hide_on_minimize(&state.current())
                    && window.is_minimized().unwrap_or(false)
                {
                    let _ = window.hide();
                }
            }
            _ => {}
        });

    let app = builder
        .invoke_handler(tauri::generate_handler![rpc_call, browser_panel_action])
        .build(tauri::generate_context!())
        .expect("error while building Operon Tauri application");

    app.run(|_app_handle, _event| {
        #[cfg(not(mobile))]
        if let tauri::RunEvent::Exit = _event {
            _app_handle.state::<terminal::Terminals>().close_all();
            _app_handle.state::<DaemonBridge>().shutdown_graceful();
            updater::schedule_staged_update_on_exit(_app_handle, false);
        }
    });
}

#[cfg(all(test, not(mobile)))]
mod tests {
    use super::*;

    #[test]
    fn validate_external_https_url_allows_clean_https_links() {
        let valid = validate_external_https_url("  https://github.com/lukagray-dev/Operon  ")
            .expect("valid https url");
        assert_eq!(valid, "https://github.com/lukagray-dev/Operon");
    }

    #[test]
    fn validate_external_https_url_rejects_unsafe_schemes_and_shell_chars() {
        assert!(validate_external_https_url("http://example.com").is_err());
        assert!(validate_external_https_url("file:///C:/Windows/System32").is_err());
        assert!(validate_external_https_url("https://example.com/?a=1&calc.exe").is_err());
        assert!(validate_external_https_url("https://").is_err());
    }
}
