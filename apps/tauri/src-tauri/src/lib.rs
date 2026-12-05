//! Tauri v2 application library shared across Desktop and Mobile targets.
//!
//! Exposes a single Tauri IPC command (`rpc_call`) to the shared static UI:
//! - On **Mobile** (`#[cfg(mobile)]`), routes directly through embedded `operon_bridge::RpcRouter`.
//! - On **Desktop** (`#[cfg(not(mobile))]`), intercepts Desktop window chrome RPCs
//!   (`window.*`, `shell.open_external`) on the native `WebviewWindow` / `AppHandle`
//!   and forwards all engine RPCs to the `operon` daemon over stdio.

#[cfg(not(mobile))]
mod daemon;

#[cfg(mobile)]
use operon_bridge::RpcRouter;
#[cfg(mobile)]
use tauri::State;

#[cfg(not(mobile))]
use daemon::DaemonBridge;
#[cfg(not(mobile))]
use serde_json::{Value, json};
#[cfg(not(mobile))]
use tauri::{AppHandle, Manager, State, WebviewWindow};

/// Mobile IPC command: invokes the embedded `RpcRouter` directly in-process.
#[cfg(mobile)]
#[tauri::command]
fn rpc_call(router: State<'_, RpcRouter>, payload: String) -> Result<String, String> {
    router
        .handle_json_str(&payload)
        .ok_or_else(|| "notification produced no JSON-RPC response".to_string())
}

/// Validates that an external URL uses `https://` and contains no whitespace or
/// Windows shell metacharacters before launching the OS browser.
#[cfg(not(mobile))]
fn validate_external_https_url(raw_url: &str) -> Result<String, String> {
    let trimmed = raw_url.trim();
    if !trimmed.starts_with("https://") || trimmed.len() <= "https://".len() {
        return Err("only https:// URLs are permitted".to_string());
    }

    let has_unsafe_char = trimmed.chars().any(|ch| {
        ch.is_control()
            || ch.is_whitespace()
            || matches!(ch, '"' | '\'' | '`' | '&' | '|' | ';' | '<' | '>' | '^' | '%')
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

/// Handles Desktop-only window chrome and OS shell JSON-RPC requests locally.
/// Returns `None` for all engine/domain RPC methods so they pass straight to `DaemonBridge`.
#[cfg(not(mobile))]
fn try_handle_desktop_shell_rpc(
    window: &WebviewWindow,
    app: &AppHandle,
    payload: &str,
) -> Option<String> {
    let parsed: Value = serde_json::from_str(payload).ok()?;
    let method = parsed.get("method").and_then(Value::as_str)?;
    let id = parsed.get("id").cloned().unwrap_or(Value::Null);

    match method {
        "window.minimize" => Some(match window.minimize() {
            Ok(()) => rpc_ok(id, json!({ "ok": true })),
            Err(err) => rpc_err(id, -32603, err.to_string()),
        }),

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

        "window.close" => Some(match window.close() {
            Ok(()) => rpc_ok(id, json!({ "ok": true })),
            Err(err) => rpc_err(id, -32603, err.to_string()),
        }),

        "window.start_dragging" => Some(match window.start_dragging() {
            Ok(()) => rpc_ok(id, json!({ "ok": true })),
            Err(err) => rpc_err(id, -32603, err.to_string()),
        }),

        "window.exit" => {
            app.exit(0);
            Some(rpc_ok(id, json!({ "ok": true })))
        }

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

        _ => None,
    }
}

/// Desktop IPC command: intercepts `window.*` / `shell.open_external` on the active
/// Tauri window and forwards all other JSON-RPC payloads to the `operon` child daemon.
#[cfg(not(mobile))]
#[tauri::command]
fn rpc_call(
    window: WebviewWindow,
    app: AppHandle,
    bridge: State<'_, DaemonBridge>,
    payload: String,
) -> Result<String, String> {
    if let Some(reply) = try_handle_desktop_shell_rpc(&window, &app, &payload) {
        return Ok(reply);
    }
    bridge.call(&payload)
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
    let builder = builder.manage(RpcRouter::new());

    #[cfg(not(mobile))]
    let builder = builder
        .manage(DaemonBridge::new())
        .setup(|app| {
            if let Some(main_window) = app.get_webview_window("main") {
                apply_window_dwm_styling(&main_window);
            }
            Ok(())
        });

    builder
        .invoke_handler(tauri::generate_handler![rpc_call])
        .run(tauri::generate_context!())
        .expect("error while running Operon Tauri application");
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
