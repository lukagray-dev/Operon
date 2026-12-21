//! Desktop browser commands terminate in Tauri. The daemon and browser agent
//! adapters continue to own their separate, external browsing sessions.

mod agent;
mod downloads;
pub(crate) mod panel;
mod platform;

use operon_rs::config::OperonPaths;
use operon_rs::config::schema::{AppBrowserConfig, AppConfig, BrowserPopupPolicy};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tauri::{
    Emitter, EventTarget, Manager, PhysicalPosition, PhysicalSize, Url, Webview, WebviewUrl,
    Window,
    webview::{NewWindowResponse, PageLoadEvent, WebviewBuilder},
};

use downloads::Download;

type BrowserKey = (String, String);
type Result<T> = std::result::Result<T, String>;
#[cfg(any(target_os = "windows", target_os = "macos"))]
const PROFILE: [u8; 16] = *b"operon-browser01";
const MAX_CAPTURE: usize = 32 * 1024 * 1024;
const PICKER: &str = include_str!("picker.js");
const STOP_PICKER: &str = "(() => { globalThis.__operonPicker?.stop(); delete globalThis.__operonPicker; return true; })()";

#[derive(Clone)]
pub(crate) struct Browsers {
    tabs: Arc<Mutex<HashMap<BrowserKey, Arc<Tab>>>>,
    downloads: Arc<Mutex<Vec<Download>>>,
    panels: panel::Panels,
    agent_tabs: Arc<Mutex<agent::AgentTabRegistry>>,
    config: Arc<Mutex<AppBrowserConfig>>,
    sequence: Arc<AtomicUsize>,
}

impl Default for Browsers {
    fn default() -> Self {
        let initial = load_browser_config_from_disk();
        Self {
            tabs: Arc::new(Mutex::new(HashMap::new())),
            downloads: Arc::new(Mutex::new(Vec::new())),
            panels: panel::Panels::default(),
            agent_tabs: Arc::new(Mutex::new(agent::AgentTabRegistry::default())),
            config: Arc::new(Mutex::new(initial)),
            sequence: Arc::new(AtomicUsize::new(0)),
        }
    }
}

fn load_browser_config_from_disk() -> AppBrowserConfig {
    let Ok(paths) = OperonPaths::resolve_default() else {
        return AppBrowserConfig::default();
    };
    let Ok(raw) = std::fs::read_to_string(paths.app_config_json()) else {
        return AppBrowserConfig::default();
    };
    serde_json::from_str::<AppConfig>(&raw)
        .map(|cfg| cfg.browser)
        .unwrap_or_default()
}

struct Tab {
    label: String,
    page_generation: AtomicUsize,
    picker_generation: AtomicUsize,
    loading: std::sync::atomic::AtomicBool,
    error: Mutex<Option<String>>,
    #[cfg(target_os = "windows")]
    security: Mutex<Option<(String, Value)>>,
    operation: tokio::sync::Mutex<()>,
}

#[derive(Deserialize)]
struct Bounds {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

fn uri(raw: &str) -> Result<Url> {
    let url = Url::parse(raw).map_err(|error| error.to_string())?;
    if matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some_and(|host| {
            !matches!(
                host,
                "tauri.localhost" | "ipc.localhost" | "asset.localhost"
            )
        })
        && url.username().is_empty()
        && url.password().is_none()
    {
        Ok(url)
    } else {
        Err("Only HTTP and HTTPS URLs without credentials are supported.".to_owned())
    }
}

fn browser_url(view: &Webview) -> Result<Url> {
    uri(view.url().map_err(|error| error.to_string())?.as_str())
}

fn tab_id(params: &Value) -> Result<&str> {
    params["tabId"]
        .as_str()
        .filter(|id| {
            id.strip_prefix("rs_tab_").is_some_and(|seq| {
                !seq.is_empty() && seq.len() <= 18 && seq.bytes().all(|b| b.is_ascii_digit())
            })
        })
        .ok_or_else(|| "Invalid browser tab.".to_owned())
}

fn notify(app: &tauri::AppHandle, owner: &str, method: &str, params: Value) {
    let frame = json!({"jsonrpc": "2.0", "method": method, "params": params}).to_string();
    let _ = app.emit_to(EventTarget::webview(owner), "operon:rpc", frame);
    if let Some(bridge) = app.try_state::<crate::daemon::DaemonBridge>() {
        bridge.emit_host_event(method, params);
    }
}

impl Browsers {
    fn next_id(&self) -> usize {
        self.sequence.fetch_add(1, Ordering::Relaxed)
    }

    fn tab(&self, owner: &str, tab: &str) -> Option<Arc<Tab>> {
        self.tabs
            .lock()
            .unwrap()
            .get(&(owner.to_owned(), tab.to_owned()))
            .cloned()
    }

    pub(crate) fn reload_config(&self) {
        let next = load_browser_config_from_disk();
        if let Ok(mut guard) = self.config.lock() {
            *guard = next;
        }
    }

    pub(super) fn browser_config(&self) -> AppBrowserConfig {
        self.config
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }

    /// Cleanup on window destruction prevents stale tabs from surviving a new app window.
    pub(crate) fn close_window(&self, owner: &str) {
        self.panels.forget(owner);
        self.forget_agent_window(owner);
        let mut tabs = self.tabs.lock().unwrap();
        tabs.retain(|(window, tab), _| {
            if window != owner {
                return true;
            }
            downloads::interrupt(self, window, tab);
            false
        });
    }

    fn view(&self, window: &Window, id: &str) -> Result<(Arc<Tab>, Webview)> {
        let tab = self
            .tab(window.label(), id)
            .ok_or_else(|| "Browser tab is closed.".to_owned())?;
        let view = window
            .get_webview(&tab.label)
            .ok_or_else(|| "Browser page is unavailable.".to_owned())?;
        Ok((tab, view))
    }

    async fn open(&self, window: &Window, id: &str, url: Url) -> Result<Value> {
        let key = (window.label().to_owned(), id.to_owned());
        let tab = self
            .tabs
            .lock()
            .unwrap()
            .entry(key.clone())
            .or_insert_with(|| {
                Arc::new(Tab {
                    label: format!("browser-page-{}", self.next_id()),
                    page_generation: AtomicUsize::new(0),
                    picker_generation: AtomicUsize::new(0),
                    loading: std::sync::atomic::AtomicBool::new(false),
                    error: Mutex::new(None),
                    #[cfg(target_os = "windows")]
                    security: Mutex::new(None),
                    operation: tokio::sync::Mutex::new(()),
                })
            })
            .clone();

        // Serialize async creation and navigation for this tab. The webview starts
        // in a zero-area location until the UI sends measured bounds.
        let _guard = tab.operation.lock().await;
        if self
            .tab(window.label(), id)
            .is_none_or(|current| !Arc::ptr_eq(&current, &tab))
        {
            return Err("Browser tab is closed.".to_owned());
        }
        tab.loading.store(true, Ordering::Relaxed);
        *tab.error.lock().unwrap() = None;
        tab.picker_generation.fetch_add(1, Ordering::Relaxed);
        if let Some(view) = window.get_webview(&tab.label) {
            platform::cancel_picker(&view).await;
            view.navigate(url.clone())
                .map_err(|error| error.to_string())?;
        } else {
            #[cfg(not(target_os = "macos"))]
            let browsing_directory = window
                .path()
                .app_data_dir()
                .map_err(|error| error.to_string())?
                .join("browser");
            #[cfg(target_os = "linux")]
            let initial = Url::parse("about:blank").expect("valid blank document");
            #[cfg(not(target_os = "linux"))]
            let initial = url.clone();
            let cfg = self.browser_config();
            let builder = WebviewBuilder::new(&tab.label, WebviewUrl::External(initial))
                .focused(false)
                .initialization_script_for_all_frames(format!(
                    "({})({});",
                    include_str!("scrollbars.js"),
                    json!(include_str!("../../../../ui/src/css/shared/scrollbars.css")),
                ))
                .devtools(cfg.devtools_enabled)
                .disable_drag_drop_handler()
                .on_navigation(|next| next.as_str() == "about:blank" || uri(next.as_str()).is_ok())
                .on_page_load({
                    let tab = tab.clone();
                    move |_, payload| {
                        let started = matches!(payload.event(), PageLoadEvent::Started);
                        tab.loading.store(started, Ordering::Relaxed);
                        if started {
                            *tab.error.lock().unwrap() = None;
                            tab.page_generation.fetch_add(1, Ordering::Relaxed);
                            tab.picker_generation.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                })
                .on_new_window({
                    let app = window.app_handle().clone();
                    let (owner, id) = key.clone();
                    let popup_policy = cfg.popup_policy;
                    move |next, _| {
                        if uri(next.as_str()).is_ok() {
                            match popup_policy {
                                BrowserPopupPolicy::BlockNotify => notify(
                                    &app,
                                    &owner,
                                    "browser.popup",
                                    json!({"tabId": id, "url": next}),
                                ),
                                BrowserPopupPolicy::NewTab => notify(
                                    &app,
                                    &owner,
                                    "browser.popup_open_tab",
                                    json!({"tabId": id, "url": next}),
                                ),
                                BrowserPopupPolicy::External => {
                                    let _ = platform::open_external(
                                        Path::new(next.as_str()).as_os_str(),
                                    );
                                }
                            }
                        }
                        NewWindowResponse::Deny
                    }
                });
            #[cfg(not(target_os = "linux"))]
            let builder = builder.on_download({
                let browsers = self.clone();
                let (owner, id) = key.clone();
                move |view, event| {
                    downloads::handle(&browsers, view.app_handle(), &owner, &id, event)
                }
            });
            #[cfg(target_os = "windows")]
            let builder = if cfg.persistent_profile {
                builder
                    .data_directory(browsing_directory)
                    .profile_identifier(PROFILE)
            } else {
                builder.incognito(true)
            };
            #[cfg(target_os = "macos")]
            let builder = if cfg.persistent_profile && platform::supports_persistent_profile() {
                builder.profile_identifier(PROFILE)
            } else {
                builder.incognito(true)
            };
            #[cfg(target_os = "linux")]
            let builder = if cfg.persistent_profile {
                builder.data_directory(browsing_directory)
            } else {
                builder.incognito(true)
            };
            let result = window.add_child(
                builder,
                PhysicalPosition::new(-2, -2),
                PhysicalSize::new(1, 1),
            );
            let view = match result {
                Ok(view) => view,
                Err(error) => {
                    self.tabs.lock().unwrap().remove(&key);
                    return Err(error.to_string());
                }
            };
            view.hide().map_err(|error| error.to_string())?;
            platform::watch_load_errors(&view, tab.clone()).await?;
            #[cfg(target_os = "windows")]
            platform::watch_security(&view, tab.clone()).await;
            #[cfg(target_os = "linux")]
            {
                platform::watch_downloads(&view, self.clone(), key.0, key.1).await?;
                view.navigate(url.clone())
                    .map_err(|error| error.to_string())?;
            }
        }
        // The address returned here is provisional. Native state supplies the
        // committed URL, title and history as the engine navigates.
        Ok(json!({"url": url, "title": "", "back": false, "forward": false, "loading": true}))
    }

    async fn layout(&self, window: &Window, params: &Value) -> Result<Value> {
        let selected = params["tabId"].as_str();
        let bounds: Option<Bounds> =
            serde_json::from_value(params["bounds"].clone()).map_err(|e| e.to_string())?;
        let area = window.inner_size().map_err(|e| e.to_string())?;
        let entries: Vec<_> = self
            .tabs
            .lock()
            .unwrap()
            .iter()
            .filter(|((owner, _), _)| owner == window.label())
            .map(|((_, id), tab)| (id.clone(), tab.label.clone()))
            .collect();
        for (id, label) in entries {
            if let Some(view) = window.get_webview(&label) {
                if let Some(rect) = bounds.as_ref().filter(|r| {
                    selected == Some(id.as_str())
                        && r.x < area.width
                        && r.y < area.height
                        && r.width > 0
                        && r.height > 0
                }) {
                    view.set_bounds(tauri::Rect {
                        position: PhysicalPosition::new(rect.x as i32, rect.y as i32).into(),
                        size: PhysicalSize::new(
                            rect.width.min(area.width - rect.x),
                            rect.height.min(area.height - rect.y),
                        )
                        .into(),
                    })
                    .map_err(|e| e.to_string())?;
                    view.show().map_err(|e| e.to_string())?;
                } else {
                    view.hide().map_err(|e| e.to_string())?;
                }
            }
        }
        Ok(Value::Null)
    }

    pub(crate) async fn dispatch(
        &self,
        window: &Window,
        method: &str,
        params: &Value,
    ) -> Result<Value> {
        match method {
            "browser.layout" => return self.layout(window, params).await,
            "browser.panel" => return panel::show(&self.panels, window, params),
            "browser.panel_close" => return panel::hide(&self.panels, window),
            "browser.downloads" => return Ok(json!(downloads::list(self, window.label()))),
            "browser.clear_all_data" => return self.clear_all_cookies_and_site_data(window).await,
            "browser.reveal" => {
                let id = params["id"].as_u64().ok_or("Invalid download.")?;
                let path = downloads::list(self, window.label())
                    .into_iter()
                    .find(|entry| {
                        entry.id as u64 == id
                            && entry.status == "completed"
                            && entry.path.as_ref().is_some_and(|path| path.is_file())
                    })
                    .and_then(|entry| entry.path)
                    .ok_or("Download file is unavailable.")?;
                let folder = path.parent().ok_or("Download folder is unavailable.")?;
                platform::open_external(folder.as_os_str())?;
                return Ok(Value::Null);
            }
            _ => {}
        }
        let id = tab_id(params)?;
        if method == "browser.navigate" {
            return self
                .open(
                    window,
                    id,
                    uri(params["url"].as_str().ok_or("Missing URL.")?)?,
                )
                .await;
        }
        if method == "browser.close" {
            let removed = self
                .tabs
                .lock()
                .unwrap()
                .remove(&(window.label().to_owned(), id.to_owned()));
            if let Some(tab) = removed {
                self.forget_agent_tab(window.label(), id);
                let _guard = tab.operation.lock().await;
                tab.picker_generation.fetch_add(1, Ordering::Relaxed);
                if let Some(view) = window.get_webview(&tab.label) {
                    view.close().map_err(|e| e.to_string())?;
                }
                downloads::interrupt(self, window.label(), id);
                notify(
                    window.app_handle(),
                    window.label(),
                    "browser.downloads",
                    Value::Null,
                );
            }
            return Ok(Value::Null);
        }

        let (tab, view) = self.view(window, id)?;
        match method {
            "browser.state" => {
                let mut page = platform::state(&view).await?;
                if let Some(error) = tab.error.lock().unwrap().as_ref() {
                    page["error"] = json!(error);
                }
                if page["url"].as_str().is_some_and(|raw| uri(raw).is_err()) {
                    page["url"] = json!("");
                }
                page["loading"] = Value::Bool(
                    page["loading"]
                        .as_bool()
                        .unwrap_or_else(|| tab.loading.load(Ordering::Relaxed)),
                );
                Ok(page)
            }
            "browser.back" | "browser.forward" | "browser.reload" | "browser.stop" => {
                let _guard = tab.operation.lock().await;
                tab.picker_generation.fetch_add(1, Ordering::Relaxed);
                platform::cancel_picker(&view).await;
                *tab.error.lock().unwrap() = None;
                platform::navigation(&view, method).await?;
                if method == "browser.stop" {
                    tab.loading.store(false, Ordering::Relaxed);
                }
                Ok(Value::Null)
            }
            "browser.site_info" | "browser.clear_site_data" => {
                let current = browser_url(&view)?;
                let requested = uri(params["url"].as_str().ok_or("Missing site address.")?)?;
                if current.origin() != requested.origin() {
                    return Err("The active site changed.".into());
                }
                if method == "browser.clear_site_data" {
                    platform::clear_site_data(&view, &current).await?;
                    if browser_url(&view).is_ok_and(|after| after.origin() == current.origin()) {
                        view.reload().map_err(|error| error.to_string())?;
                    }
                    return Ok(Value::Null);
                }
                let info = platform::site_info(&view, &current).await?;
                #[cfg(target_os = "windows")]
                let mut info = info;
                #[cfg(target_os = "windows")]
                if let Some((origin, detail)) = tab.security.lock().unwrap().as_ref()
                    && origin == &current.origin().ascii_serialization()
                {
                    info["security"] = detail.clone();
                }
                Ok(info)
            }
            "browser.external" => {
                platform::open_external(Path::new(browser_url(&view)?.as_str()).as_os_str())?;
                Ok(Value::Null)
            }
            "browser.screenshot" => {
                let url = browser_url(&view)?;
                let generation = tab.page_generation.load(Ordering::Relaxed);
                let data = platform::capture(&view).await?;
                if tab.page_generation.load(Ordering::Relaxed) != generation
                    || browser_url(&view)? != url
                {
                    return Err("The page changed during capture.".to_owned());
                }
                let size =
                    (data.len() / 4) * 3 - data.bytes().rev().take_while(|b| *b == b'=').count();
                if size == 0 || size > MAX_CAPTURE {
                    return Err("The page is too large to capture.".to_owned());
                }
                Ok(json!({"data": data, "size": size, "url": url}))
            }
            "browser.inspect" => self.inspect(&view, &tab).await,
            "browser.cancel_inspect" => {
                let _guard = tab.operation.lock().await;
                tab.picker_generation.fetch_add(1, Ordering::Relaxed);
                platform::cancel_picker(&view).await;
                Ok(Value::Null)
            }
            "browser.remote_subscribe" => {
                let enabled = params
                    .get("enabled")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                notify(
                    window.app_handle(),
                    window.label(),
                    "browser.remote_subscribe",
                    json!({ "tabId": id, "enabled": enabled }),
                );
                Ok(json!({ "ok": true }))
            }
            "browser.remote_input" => {
                let kind = params.get("kind").and_then(Value::as_str).unwrap_or("");
                match kind {
                    "click" => {
                        let xr = params
                            .get("x_ratio")
                            .and_then(Value::as_f64)
                            .unwrap_or(-1.0)
                            .clamp(0.0, 1.0);
                        let yr = params
                            .get("y_ratio")
                            .and_then(Value::as_f64)
                            .unwrap_or(-1.0)
                            .clamp(0.0, 1.0);
                        let js = format!(
                            "(() => {{ \
                                const x = Math.round({xr} * window.innerWidth); \
                                const y = Math.round({yr} * window.innerHeight); \
                                const el = document.elementFromPoint(x, y); \
                                if (!el) return false; \
                                if (typeof el.focus === 'function') el.focus(); \
                                el.dispatchEvent(new MouseEvent('click', {{ bubbles: true, cancelable: true, clientX: x, clientY: y }})); \
                                return true; \
                            }})()"
                        );
                        platform::eval(&view, &js).await?;
                        Ok(json!({ "ok": true }))
                    }
                    "scroll" => {
                        let delta_y = params
                            .get("delta_y")
                            .and_then(Value::as_f64)
                            .unwrap_or(0.0)
                            .clamp(-4000.0, 4000.0);
                        let js = format!(
                            "(() => {{ window.scrollBy({{ top: {delta_y}, left: 0, behavior: 'auto' }}); return true; }})()"
                        );
                        platform::eval(&view, &js).await?;
                        Ok(json!({ "ok": true }))
                    }
                    "key" => {
                        let key = params.get("key").and_then(Value::as_str).unwrap_or("");
                        if matches!(
                            key,
                            "Enter" | "Escape" | "ArrowDown" | "ArrowUp" | "Tab" | "Backspace"
                        ) {
                            let encoded =
                                serde_json::to_string(key).unwrap_or_else(|_| "\"\"".into());
                            let js = format!(
                                "(() => {{ \
                                    const target = document.activeElement || document.body; \
                                    target.dispatchEvent(new KeyboardEvent('keydown', {{ key: {encoded}, bubbles: true, cancelable: true }})); \
                                    target.dispatchEvent(new KeyboardEvent('keyup', {{ key: {encoded}, bubbles: true }})); \
                                    return true; \
                                }})()"
                            );
                            platform::eval(&view, &js).await?;
                        }
                        Ok(json!({ "ok": true }))
                    }
                    other => Err(format!("Unsupported browser.remote_input kind: '{other}'")),
                }
            }
            _ => Err("Unknown browser action.".to_owned()),
        }
    }

    async fn clear_all_cookies_and_site_data(&self, window: &Window) -> Result<Value> {
        let open_views: Vec<Webview> = self
            .tabs
            .lock()
            .unwrap()
            .iter()
            .filter(|((owner, _), _)| owner == window.label())
            .filter_map(|(_, tab)| window.get_webview(&tab.label))
            .collect();

        if !open_views.is_empty() {
            for view in open_views {
                platform::clear_all_cookies_and_site_data(&view).await?;
                if view
                    .url()
                    .is_ok_and(|u| matches!(u.scheme(), "http" | "https"))
                {
                    let _ = view.reload();
                }
            }
            return Ok(json!({ "ok": true, "scope": "cookies_and_site_data" }));
        }

        // No browser tab is currently open: spin up a transient hidden view on the same profile so
        // clearing cookies & site data works directly from Settings.
        let temp_label = format!("browser-clear-{}", self.next_id());
        let cfg = self.browser_config();
        let builder = WebviewBuilder::new(
            &temp_label,
            WebviewUrl::External(Url::parse("about:blank").expect("valid blank URL")),
        )
        .focused(false)
        .devtools(false)
        .disable_drag_drop_handler();
        #[cfg(not(target_os = "macos"))]
        let browsing_directory = window
            .path()
            .app_data_dir()
            .map_err(|error| error.to_string())?
            .join("browser");
        #[cfg(target_os = "windows")]
        let builder = if cfg.persistent_profile {
            builder
                .data_directory(browsing_directory)
                .profile_identifier(PROFILE)
        } else {
            builder.incognito(true)
        };
        #[cfg(target_os = "macos")]
        let builder = if cfg.persistent_profile && platform::supports_persistent_profile() {
            builder.profile_identifier(PROFILE)
        } else {
            builder.incognito(true)
        };
        #[cfg(target_os = "linux")]
        let builder = if cfg.persistent_profile {
            builder.data_directory(browsing_directory)
        } else {
            builder.incognito(true)
        };
        let view = window
            .add_child(
                builder,
                PhysicalPosition::new(-2, -2),
                PhysicalSize::new(1, 1),
            )
            .map_err(|e| e.to_string())?;
        let _ = view.hide();
        let result = platform::clear_all_cookies_and_site_data(&view).await;
        let _ = view.close();
        result?;
        Ok(json!({ "ok": true, "scope": "cookies_and_site_data" }))
    }

    async fn inspect(&self, view: &Webview, tab: &Tab) -> Result<Value> {
        let (url, generation) = {
            let _guard = tab.operation.lock().await;
            let url = browser_url(view)?;
            let generation = tab.picker_generation.fetch_add(1, Ordering::Relaxed) + 1;
            platform::eval(view, PICKER).await?;
            (url, generation)
        };
        for _ in 0..300 {
            tokio::time::sleep(Duration::from_millis(200)).await;
            if tab.picker_generation.load(Ordering::Relaxed) != generation {
                return Ok(Value::Null);
            }
            if browser_url(view)? != url {
                break;
            }
            let result = platform::eval(view, "globalThis.__operonPicker?.result ?? null").await?;
            if let Some(label) = result["label"].as_str() {
                let _guard = tab.operation.lock().await;
                if tab.picker_generation.load(Ordering::Relaxed) != generation {
                    return Ok(Value::Null);
                }
                platform::cancel_picker(view).await;
                let label: String = label.lines().flat_map(str::chars).take(300).collect();
                return Ok(json!({"url": url, "label": label}));
            }
            if result["cancelled"].as_bool() == Some(true) {
                break;
            }
        }
        let _guard = tab.operation.lock().await;
        if tab.picker_generation.load(Ordering::Relaxed) == generation {
            platform::cancel_picker(view).await;
        }
        Ok(Value::Null)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_pages_accept_local_http_and_query_strings_but_reject_privileged_schemes() {
        for safe in [
            "http://localhost:3000/?a=one&b=two",
            "https://example.org/%20?q=%26",
        ] {
            assert!(uri(safe).is_ok());
        }
        for unsafe_url in [
            "file:///tmp/secret",
            "javascript:alert(1)",
            "tauri://localhost",
            "https://user:secret@example.org",
        ] {
            assert!(uri(unsafe_url).is_err());
        }
    }

    #[test]
    fn only_real_sidebar_ids_are_used_for_browser_commands() {
        assert!(tab_id(&json!({"tabId": "rs_tab_15"})).is_ok());
        assert!(tab_id(&json!({"tabId": "main"})).is_err());
        assert!(tab_id(&json!({"tabId": "rs_tab_1/../main"})).is_err());
    }
}
