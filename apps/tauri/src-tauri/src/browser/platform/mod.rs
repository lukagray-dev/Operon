//! Shared helpers for the native engine adapters. The native callback returns
//! through a oneshot so neither the Tauri event loop nor the JS UI waits inline.

use super::{Result, STOP_PICKER};
use serde_json::{Value, json};
use std::{ffi::OsStr, time::Duration};
use tauri::{Url, Webview};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "linux")]
pub(super) use linux::{
    capture, clear_all_cookies_and_site_data, clear_site_data, eval, navigation, state,
    watch_downloads, watch_load_errors,
};
#[cfg(target_os = "macos")]
pub(super) use macos::{
    capture, clear_all_cookies_and_site_data, clear_site_data, eval, navigation, state,
    supports_persistent_profile, watch_load_errors,
};
#[cfg(target_os = "windows")]
pub(super) use windows::{
    capture, clear_all_cookies_and_site_data, clear_site_data, eval, navigation, state,
    watch_load_errors, watch_security,
};

type Reply<T> = tokio::sync::oneshot::Receiver<Result<T>>;

async fn receive<T>(response: Reply<T>) -> Result<T> {
    tokio::time::timeout(Duration::from_secs(8), response)
        .await
        .map_err(|_| "The browser engine did not respond.".to_owned())?
        .map_err(|_| "The browser page closed before it responded.".to_owned())?
}

pub(super) async fn cancel_picker(view: &Webview) {
    let _ = eval(view, STOP_PICKER).await;
}

pub(super) fn open_external(target: &OsStr) -> Result<()> {
    #[cfg(target_os = "windows")]
    return windows::open(target);

    #[cfg(not(target_os = "windows"))]
    {
        #[cfg(target_os = "macos")]
        let launcher = "open";
        #[cfg(target_os = "linux")]
        let launcher = "xdg-open";
        std::process::Command::new(launcher)
            .arg(target)
            .spawn()
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
}

/// Keep the native location dialog on a separate apartment on Windows. The
/// engine's download hook can then wait for its decision without nesting a
/// Windows dialog message loop inside the WebView2 event callback.
pub(super) fn pick_download_folder(
    title: String,
    start: Option<std::path::PathBuf>,
) -> Result<Option<std::path::PathBuf>> {
    #[cfg(target_os = "windows")]
    {
        std::thread::Builder::new()
            .name("browser-download-folder".into())
            .spawn(move || windows::pick_folder(&title, start.as_deref()))
            .map_err(|error| error.to_string())?
            .join()
            .map_err(|_| "The folder picker closed unexpectedly.".to_owned())?
    }
    #[cfg(not(target_os = "windows"))]
    {
        crate::pick_native_directory(
            &title,
            start
                .as_deref()
                .and_then(std::path::Path::to_str)
                .unwrap_or(""),
        )
        .map(|folder| folder.map(std::path::PathBuf::from))
    }
}

/// Query the active document's permissions in the adapter's private script
/// world. Websites only supply browser-managed states, never cookie contents.
pub(super) async fn site_info(view: &Webview, url: &Url) -> Result<Value> {
    const QUERY: &str = r#"(() => {
        globalThis.__operonPermissions = null;
        const names = ["geolocation", "camera", "microphone", "notifications"];
        Promise.all(names.map(async name => {
            try {
                const permission = await navigator.permissions.query({name});
                return {name, state: permission.state};
            } catch { return {name, state: "unavailable"}; }
        })).then(permissions => { globalThis.__operonPermissions = permissions; });
        return true;
    })()"#;
    let mut permissions = Value::Null;
    if eval(view, QUERY).await.is_ok() {
        for _ in 0..5 {
            permissions = eval(view, "globalThis.__operonPermissions ?? null")
                .await
                .unwrap_or(Value::Null);
            if permissions.is_array() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }
    Ok(json!({
        "origin": url.origin().ascii_serialization(),
        "permissions": permissions,
    }))
}

/// WebKit groups persistent data by site. Match a complete host or parent
/// domain label and leave similarly named sites alone.
#[cfg(not(target_os = "windows"))]
fn matches_site_record(host: &str, record: &str) -> bool {
    let record = record.trim_start_matches('.');
    host.eq_ignore_ascii_case(record)
        || (record.contains('.')
            && host
                .strip_suffix(record)
                .is_some_and(|prefix| prefix.ends_with('.')))
}
