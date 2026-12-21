//! Reverse-RPC agent automation adapter (`browser.call`) for Desktop's built-in browser.
//!
//! Reuses `operon_rs::tools::browser::dom_script` so `[e1]..[eN]` refs, snapshots,
//! click, fill, and scroll match Chrome MV3 and external Chromium CDP behavior 1:1.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use operon_rs::tools::browser::dom_script::{
    CLICK_FN_JS, FILL_FN_JS, SCROLL_FN_JS, SNAPSHOT_FN_JS,
};
use serde_json::{Value, json};
use tauri::{AppHandle, Manager, Webview, Window};

use super::{Browsers, notify, platform, uri};

/// Error tuple `(rpc_code, message, optional_data)` mapped directly to a JSON-RPC reply.
pub(crate) type AgentCallError = (i32, String, Option<Value>);

const RPC_ERR_SERVER: i32 = -32000;
const NAV_SETTLE_TIMEOUT: Duration = Duration::from_secs(12);
const NAV_POLL_INTERVAL: Duration = Duration::from_millis(120);

/// Tracks stable numeric `i64` agent tab IDs <-> `(window_label, sidebar_tab_id)`.
#[derive(Default)]
pub(super) struct AgentTabRegistry {
    next_id: i64,
    next_sidebar_seq: usize,
    by_agent: HashMap<i64, (String, String)>,
    by_key: HashMap<(String, String), i64>,
    active_by_window: HashMap<String, String>,
}

impl AgentTabRegistry {
    fn register(&mut self, owner: &str, tab_id: &str) -> i64 {
        let key = (owner.to_owned(), tab_id.to_owned());
        if let Some(&existing) = self.by_key.get(&key) {
            return existing;
        }
        self.next_id += 1;
        let id = self.next_id;
        self.by_key.insert(key.clone(), id);
        self.by_agent.insert(id, key);
        id
    }

    fn resolve_key(&self, id: i64) -> Option<(String, String)> {
        self.by_agent.get(&id).cloned()
    }

    fn forget_tab(&mut self, owner: &str, tab_id: &str) {
        let key = (owner.to_owned(), tab_id.to_owned());
        if let Some(id) = self.by_key.remove(&key) {
            self.by_agent.remove(&id);
        }
        if self.active_by_window.get(owner).map(String::as_str) == Some(tab_id) {
            self.active_by_window.remove(owner);
        }
    }

    fn forget_window(&mut self, owner: &str) {
        self.by_key.retain(|(w, _), _| w != owner);
        self.by_agent.retain(|_, (w, _)| w != owner);
        self.active_by_window.remove(owner);
    }

    fn allocate_sidebar_tab_id(&mut self, browsers: &Browsers, owner: &str) -> String {
        loop {
            self.next_sidebar_seq += 1;
            // Prefix high sequence numbers so agent-opened tabs never collide with UI `rs_tab_1..`.
            let candidate = format!("rs_tab_9000{}", self.next_sidebar_seq);
            let exists = browsers
                .tabs
                .lock()
                .unwrap()
                .contains_key(&(owner.to_owned(), candidate.clone()));
            if !exists {
                return candidate;
            }
        }
    }
}

fn agent_err(kind: &str, message: impl Into<String>) -> AgentCallError {
    (
        RPC_ERR_SERVER,
        message.into(),
        Some(json!({ "kind": kind })),
    )
}

fn call_dom_expr(fn_js: &str, args: &[Value]) -> String {
    let serialized: Vec<String> = args
        .iter()
        .map(|arg| serde_json::to_string(arg).unwrap_or_else(|_| "null".to_string()))
        .collect();
    format!("({fn_js})({})", serialized.join(", "))
}

fn primary_window(app: &AppHandle) -> Result<Window, AgentCallError> {
    let windows = app.windows();
    if let Some(win) = windows.get("main") {
        return Ok(win.clone());
    }
    windows
        .values()
        .next()
        .cloned()
        .ok_or_else(|| agent_err("unavailable", "No active Operon Desktop window is open."))
}

async fn wait_for_settled_page(view: &Webview, tab: &Arc<super::Tab>) {
    let deadline = tokio::time::Instant::now() + NAV_SETTLE_TIMEOUT;
    tokio::time::sleep(Duration::from_millis(150)).await;
    while tokio::time::Instant::now() < deadline {
        if !tab.loading.load(std::sync::atomic::Ordering::Relaxed) {
            break;
        }
        tokio::time::sleep(NAV_POLL_INTERVAL).await;
    }
    // Give SPAs one brief frame to commit document.title / DOM refs.
    let _ = platform::state(view).await;
}

impl Browsers {
    pub(super) fn forget_agent_tab(&self, owner: &str, tab_id: &str) {
        self.agent_tabs.lock().unwrap().forget_tab(owner, tab_id);
    }

    pub(super) fn forget_agent_window(&self, owner: &str) {
        self.agent_tabs.lock().unwrap().forget_window(owner);
    }

    /// Dispatches a bridge-initiated `browser.call` request against Desktop's built-in browser.
    pub(crate) async fn handle_agent_call(
        &self,
        app: &AppHandle,
        params: &Value,
    ) -> Result<Value, AgentCallError> {
        let tool = params
            .get("tool")
            .and_then(Value::as_str)
            .ok_or_else(|| agent_err("host_error", "Missing browser.call tool name."))?;
        let args = params.get("args").unwrap_or(&Value::Null);
        let window = primary_window(app)?;

        match tool {
            "active_tab_summary" => self.agent_active_tab_summary(&window).await,
            "browser_tabs" => self.agent_tabs(&window, args).await,
            "browser_navigate" => self.agent_navigate(&window, args).await,
            "browser_snapshot" => self.agent_snapshot(&window, args).await,
            "browser_click" => self.agent_click(&window, args).await,
            "browser_fill" => self.agent_fill(&window, args).await,
            "browser_scroll" => self.agent_scroll(&window, args).await,
            other => Err(agent_err(
                "host_error",
                format!("Unsupported built-in browser tool: {other}"),
            )),
        }
    }

    fn list_window_tabs(&self, owner: &str) -> Vec<(String, Arc<super::Tab>)> {
        let mut entries: Vec<(String, Arc<super::Tab>)> = self
            .tabs
            .lock()
            .unwrap()
            .iter()
            .filter(|((w, _), _)| w == owner)
            .map(|((_, id), tab)| (id.clone(), Arc::clone(tab)))
            .collect();
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        entries
    }

    async fn build_tab_infos(&self, window: &Window) -> Vec<Value> {
        let owner = window.label().to_owned();
        let entries = self.list_window_tabs(&owner);
        let active_id = self
            .agent_tabs
            .lock()
            .unwrap()
            .active_by_window
            .get(&owner)
            .cloned()
            .or_else(|| entries.first().map(|(id, _)| id.clone()));

        let mut infos = Vec::with_capacity(entries.len());
        for (sidebar_id, tab) in entries {
            let agent_id = self
                .agent_tabs
                .lock()
                .unwrap()
                .register(&owner, &sidebar_id);
            let (title, url) = match window.get_webview(&tab.label) {
                Some(view) => match platform::state(&view).await {
                    Ok(state) => (
                        state["title"].as_str().unwrap_or("").to_string(),
                        state["url"].as_str().unwrap_or("").to_string(),
                    ),
                    Err(_) => (String::new(), String::new()),
                },
                None => (String::new(), String::new()),
            };
            infos.push(json!({
                "id": agent_id,
                "title": if title.is_empty() { url.clone() } else { title },
                "url": url,
                "active": active_id.as_deref() == Some(sidebar_id.as_str()),
            }));
        }
        infos
    }

    async fn resolve_target_tab(
        &self,
        window: &Window,
        requested_tab_id: Option<i64>,
    ) -> Result<(i64, String, Arc<super::Tab>, Webview), AgentCallError> {
        let owner = window.label().to_owned();
        let sidebar_id = if let Some(agent_id) = requested_tab_id {
            let (tab_owner, tab_id) = self
                .agent_tabs
                .lock()
                .unwrap()
                .resolve_key(agent_id)
                .ok_or_else(|| {
                    agent_err(
                        "unavailable",
                        format!("Built-in browser tab {agent_id} is closed or unknown."),
                    )
                })?;
            if tab_owner != owner {
                return Err(agent_err(
                    "unavailable",
                    format!("Built-in browser tab {agent_id} belongs to another window."),
                ));
            }
            tab_id
        } else {
            let entries = self.list_window_tabs(&owner);
            self.agent_tabs
                .lock()
                .unwrap()
                .active_by_window
                .get(&owner)
                .filter(|id| entries.iter().any(|(existing, _)| existing == *id))
                .cloned()
                .or_else(|| entries.first().map(|(id, _)| id.clone()))
                .ok_or_else(|| {
                    agent_err(
                        "unavailable",
                        "No built-in browser tab is open. Call browser_tabs with action='open' first.",
                    )
                })?
        };

        let (tab, view) = self
            .view(window, &sidebar_id)
            .map_err(|err| agent_err("unavailable", err))?;
        let agent_id = self
            .agent_tabs
            .lock()
            .unwrap()
            .register(&owner, &sidebar_id);
        Ok((agent_id, sidebar_id, tab, view))
    }

    async fn agent_active_tab_summary(&self, window: &Window) -> Result<Value, AgentCallError> {
        let tabs = self.build_tab_infos(window).await;
        let active = tabs
            .into_iter()
            .find(|t| t["active"].as_bool() == Some(true));
        Ok(active.unwrap_or(Value::Null))
    }

    async fn agent_tabs(&self, window: &Window, args: &Value) -> Result<Value, AgentCallError> {
        let owner = window.label().to_owned();
        let action = args.get("action").and_then(Value::as_str).unwrap_or("list");

        let mut note: Option<String> = None;
        let mut active_agent_id: Option<i64> = None;

        match action {
            "list" => {}
            "open" => {
                let raw_url = args
                    .get("url")
                    .and_then(Value::as_str)
                    .ok_or_else(|| agent_err("host_error", "Missing url for browser_tabs open."))?;
                let parsed = uri(raw_url).map_err(|e| agent_err("invalid_url", e))?;
                let sidebar_id = self
                    .agent_tabs
                    .lock()
                    .unwrap()
                    .allocate_sidebar_tab_id(self, &owner);
                self.open(window, &sidebar_id, parsed.clone())
                    .await
                    .map_err(|e| agent_err("host_error", e))?;
                let agent_id = self
                    .agent_tabs
                    .lock()
                    .unwrap()
                    .register(&owner, &sidebar_id);
                self.agent_tabs
                    .lock()
                    .unwrap()
                    .active_by_window
                    .insert(owner.clone(), sidebar_id.clone());
                if !self.browser_config().headless_browser {
                    notify(
                        window.app_handle(),
                        &owner,
                        "browser.agent_open_tab",
                        json!({ "tabId": sidebar_id, "url": parsed.as_str() }),
                    );
                }
                if let Ok((tab, view)) = self.view(window, &sidebar_id) {
                    wait_for_settled_page(&view, &tab).await;
                }
                active_agent_id = Some(agent_id);
                note = Some("opened".to_string());
            }
            "switch" => {
                let target_id = args.get("tab_id").and_then(Value::as_i64).ok_or_else(|| {
                    agent_err("host_error", "Missing tab_id for browser_tabs switch.")
                })?;
                let (_, sidebar_id, _, _) =
                    self.resolve_target_tab(window, Some(target_id)).await?;
                self.agent_tabs
                    .lock()
                    .unwrap()
                    .active_by_window
                    .insert(owner.clone(), sidebar_id.clone());
                if !self.browser_config().headless_browser {
                    notify(
                        window.app_handle(),
                        &owner,
                        "browser.agent_focus_tab",
                        json!({ "tabId": sidebar_id }),
                    );
                }
                active_agent_id = Some(target_id);
                note = Some("switched".to_string());
            }
            "close" => {
                let target_id = args.get("tab_id").and_then(Value::as_i64).ok_or_else(|| {
                    agent_err("host_error", "Missing tab_id for browser_tabs close.")
                })?;
                let (_, sidebar_id, tab, _) =
                    self.resolve_target_tab(window, Some(target_id)).await?;
                self.tabs
                    .lock()
                    .unwrap()
                    .remove(&(owner.clone(), sidebar_id.clone()));
                self.forget_agent_tab(&owner, &sidebar_id);
                if let Some(view) = window.get_webview(&tab.label) {
                    let _ = view.close();
                }
                if !self.browser_config().headless_browser {
                    notify(
                        window.app_handle(),
                        &owner,
                        "browser.agent_close_tab",
                        json!({ "tabId": sidebar_id }),
                    );
                }
                note = Some("closed".to_string());
            }
            other => {
                return Err(agent_err(
                    "host_error",
                    format!("Unsupported browser_tabs action: {other}"),
                ));
            }
        }

        let tabs = self.build_tab_infos(window).await;
        if active_agent_id.is_none() {
            active_agent_id = tabs
                .iter()
                .find(|t| t["active"].as_bool() == Some(true))
                .and_then(|t| t["id"].as_i64());
        }
        Ok(json!({
            "tabs": tabs,
            "active_tab_id": active_agent_id,
            "note": note,
        }))
    }

    async fn agent_navigate(&self, window: &Window, args: &Value) -> Result<Value, AgentCallError> {
        let tab_id_arg = args.get("tab_id").and_then(Value::as_i64);
        let action = args.get("action").and_then(Value::as_str).unwrap_or("goto");

        if action == "goto" {
            let raw_url = args
                .get("url")
                .and_then(Value::as_str)
                .ok_or_else(|| agent_err("host_error", "Missing url for browser_navigate goto."))?;
            let parsed = uri(raw_url).map_err(|e| agent_err("invalid_url", e))?;
            let owner = window.label().to_owned();
            let (agent_id, sidebar_id, tab, view) =
                match self.resolve_target_tab(window, tab_id_arg).await {
                    Ok(found) => found,
                    Err(_) if tab_id_arg.is_none() => {
                        let sidebar_id = self
                            .agent_tabs
                            .lock()
                            .unwrap()
                            .allocate_sidebar_tab_id(self, &owner);
                        self.open(window, &sidebar_id, parsed.clone())
                            .await
                            .map_err(|e| agent_err("host_error", e))?;
                        let agent_id = self
                            .agent_tabs
                            .lock()
                            .unwrap()
                            .register(&owner, &sidebar_id);
                        self.agent_tabs
                            .lock()
                            .unwrap()
                            .active_by_window
                            .insert(owner.clone(), sidebar_id.clone());
                        if !self.browser_config().headless_browser {
                            notify(
                                window.app_handle(),
                                &owner,
                                "browser.agent_open_tab",
                                json!({ "tabId": sidebar_id, "url": parsed.as_str() }),
                            );
                        }
                        let (tab, view) = self
                            .view(window, &sidebar_id)
                            .map_err(|e| agent_err("host_error", e))?;
                        wait_for_settled_page(&view, &tab).await;
                        let state = platform::state(&view)
                            .await
                            .unwrap_or_else(|_| json!({ "url": parsed.as_str(), "title": "" }));
                        return Ok(json!({
                            "tab_id": agent_id,
                            "title": state["title"].as_str().unwrap_or(""),
                            "url": state["url"].as_str().unwrap_or(parsed.as_str()),
                            "status": "loaded",
                        }));
                    }
                    Err(err) => return Err(err),
                };
            self.open(window, &sidebar_id, parsed.clone())
                .await
                .map_err(|e| agent_err("host_error", e))?;
            if !self.browser_config().headless_browser {
                notify(
                    window.app_handle(),
                    &owner,
                    "browser.agent_focus_tab",
                    json!({ "tabId": sidebar_id }),
                );
            }
            wait_for_settled_page(&view, &tab).await;
            let state = platform::state(&view)
                .await
                .unwrap_or_else(|_| json!({ "url": parsed.as_str(), "title": "" }));
            return Ok(json!({
                "tab_id": agent_id,
                "title": state["title"].as_str().unwrap_or(""),
                "url": state["url"].as_str().unwrap_or(parsed.as_str()),
                "status": "loaded",
            }));
        }

        let (agent_id, _, tab, view) = self.resolve_target_tab(window, tab_id_arg).await?;
        let method = match action {
            "back" => "browser.back",
            "forward" => "browser.forward",
            "reload" => "browser.reload",
            other => {
                return Err(agent_err(
                    "host_error",
                    format!("Unsupported browser_navigate action: {other}"),
                ));
            }
        };
        platform::navigation(&view, method)
            .await
            .map_err(|e| agent_err("host_error", e))?;
        wait_for_settled_page(&view, &tab).await;
        let state = platform::state(&view)
            .await
            .map_err(|e| agent_err("host_error", e))?;
        Ok(json!({
            "tab_id": agent_id,
            "title": state["title"].as_str().unwrap_or(""),
            "url": state["url"].as_str().unwrap_or(""),
            "status": "loaded",
        }))
    }

    async fn agent_snapshot(&self, window: &Window, args: &Value) -> Result<Value, AgentCallError> {
        let tab_id_arg = args.get("tab_id").and_then(Value::as_i64);
        let max_chars = args
            .get("max_chars")
            .and_then(Value::as_u64)
            .unwrap_or(12_000)
            .clamp(1_000, 50_000);
        let (agent_id, _, _, view) = self.resolve_target_tab(window, tab_id_arg).await?;
        let expr = call_dom_expr(SNAPSHOT_FN_JS, &[json!(max_chars)]);
        let mut out = platform::eval(&view, &expr)
            .await
            .map_err(|e| agent_err("host_error", e))?;
        if !out.is_object() {
            return Err(agent_err(
                "host_error",
                "Built-in browser returned an invalid snapshot payload.",
            ));
        }
        out["tab_id"] = json!(agent_id);
        Ok(out)
    }

    async fn agent_click(&self, window: &Window, args: &Value) -> Result<Value, AgentCallError> {
        let tab_id_arg = args.get("tab_id").and_then(Value::as_i64);
        let ref_id = args
            .get("ref")
            .and_then(Value::as_str)
            .ok_or_else(|| agent_err("host_error", "Missing ref for browser_click."))?;
        let press_enter = args
            .get("press_enter")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let (agent_id, _, _, view) = self.resolve_target_tab(window, tab_id_arg).await?;
        let expr = call_dom_expr(CLICK_FN_JS, &[json!(ref_id), json!(press_enter)]);
        let out = platform::eval(&view, &expr)
            .await
            .map_err(|e| agent_err("host_error", e))?;
        if out.get("error").is_some() {
            let kind = out["error"]["kind"].as_str().unwrap_or("stale_ref");
            let msg = out["error"]["message"]
                .as_str()
                .unwrap_or("Element ref is stale. Call browser_snapshot again.");
            return Err(agent_err(kind, msg));
        }
        let mut result = out;
        result["tab_id"] = json!(agent_id);
        Ok(result)
    }

    async fn agent_fill(&self, window: &Window, args: &Value) -> Result<Value, AgentCallError> {
        let tab_id_arg = args.get("tab_id").and_then(Value::as_i64);
        let fields = args
            .get("fields")
            .filter(|f| f.is_array())
            .ok_or_else(|| agent_err("host_error", "Missing fields array for browser_fill."))?;
        let (agent_id, _, _, view) = self.resolve_target_tab(window, tab_id_arg).await?;
        let expr = call_dom_expr(FILL_FN_JS, std::slice::from_ref(fields));
        let out = platform::eval(&view, &expr)
            .await
            .map_err(|e| agent_err("host_error", e))?;
        if out.get("error").is_some() {
            let kind = out["error"]["kind"].as_str().unwrap_or("stale_ref");
            let msg = out["error"]["message"]
                .as_str()
                .unwrap_or("Element ref is stale. Call browser_snapshot again.");
            return Err(agent_err(kind, msg));
        }
        let mut result = out;
        result["tab_id"] = json!(agent_id);
        Ok(result)
    }

    async fn agent_scroll(&self, window: &Window, args: &Value) -> Result<Value, AgentCallError> {
        let tab_id_arg = args.get("tab_id").and_then(Value::as_i64);
        let direction = args
            .get("direction")
            .and_then(Value::as_str)
            .unwrap_or("down");
        let ref_opt = args.get("ref").cloned().unwrap_or(Value::Null);
        let (agent_id, _, _, view) = self.resolve_target_tab(window, tab_id_arg).await?;
        let expr = call_dom_expr(SCROLL_FN_JS, &[json!(direction), ref_opt]);
        let out = platform::eval(&view, &expr)
            .await
            .map_err(|e| agent_err("host_error", e))?;
        if out.get("error").is_some() {
            let kind = out["error"]["kind"].as_str().unwrap_or("stale_ref");
            let msg = out["error"]["message"]
                .as_str()
                .unwrap_or("Scroll target ref is stale. Call browser_snapshot again.");
            return Err(agent_err(kind, msg));
        }
        let mut result = out;
        result["tab_id"] = json!(agent_id);
        Ok(result)
    }
}
