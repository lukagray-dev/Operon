//! Desktop / VS Code Chromium CDP backend implementing `operon_rs::tools::browser::BrowserHost`.
//!
//! What this file does:
//! - Discovers an already-running Chromium CDP instance (`OPERON_CDP_URL`, `OPERON_CDP_PORT`,
//!   `<operon_home>/browser-profile/.cdp-port`, or `127.0.0.1:9222`), or lazily launches an
//!   isolated Chromium profile (`<operon_home>/browser-profile`) with an ephemeral debug port.
//! - Uses `tokio-tungstenite` over `127.0.0.1` to run CDP `Target.*`, `Page.*`, and
//!   `Runtime.evaluate` with `operon_rs::tools::browser::dom_script` helpers so Desktop Work
//!   and Chrome Extension share identical `[e1]..[eN]` snapshot and autofill semantics.

use std::collections::HashMap;
use std::env;
use std::fs;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use operon_rs::providers::ProviderHttpClient;
use operon_rs::tools::browser::dom_script::{
    CLEAR_REFS_FN_JS, CLICK_FN_JS, FILL_FN_JS, SCROLL_FN_JS, SNAPSHOT_FN_JS,
};
use operon_rs::tools::browser::{
    BrowserClickRequest, BrowserClickResult, BrowserErrorKind, BrowserFillField,
    BrowserFillFieldOutcome, BrowserFillResult, BrowserFuture, BrowserHost, BrowserHostError,
    BrowserNavigateAction, BrowserNavigateResult, BrowserScrollRequest, BrowserScrollResult,
    BrowserSnapshotElement, BrowserSnapshotRequest, BrowserSnapshotResult, BrowserTabInfo,
    BrowserTabsAction, BrowserTabsResult,
};
use serde_json::{Value, json};
use tokio::sync::Mutex;
use tokio_tungstenite::{connect_async, tungstenite::Message};

const CDP_CONNECT_TIMEOUT: Duration = Duration::from_secs(12);
const CDP_CMD_TIMEOUT: Duration = Duration::from_secs(25);
const DEFAULT_CDP_PORT: u16 = 9222;

#[derive(Debug, Default)]
struct CdpTabRegistry {
    next_tab_id: i64,
    id_to_target: HashMap<i64, String>,
    target_to_id: HashMap<String, i64>,
    active_tab_id: Option<i64>,
}

impl CdpTabRegistry {
    fn sync_targets(&mut self, targets: &[CdpTargetInfo]) -> Vec<BrowserTabInfo> {
        // Drop closed targets cleanly while preserving stable numeric IDs for surviving tabs.
        let live_ids: std::collections::HashSet<&str> =
            targets.iter().map(|t| t.target_id.as_str()).collect();
        self.id_to_target
            .retain(|_, tid| live_ids.contains(tid.as_str()));
        self.target_to_id
            .retain(|tid, _| live_ids.contains(tid.as_str()));

        for t in targets {
            if !self.target_to_id.contains_key(&t.target_id) {
                self.next_tab_id += 1;
                let num_id = self.next_tab_id;
                self.id_to_target.insert(num_id, t.target_id.clone());
                self.target_to_id.insert(t.target_id.clone(), num_id);
            }
        }

        if let Some(active) = self.active_tab_id
            && !self.id_to_target.contains_key(&active)
        {
            self.active_tab_id = None;
        }
        if self.active_tab_id.is_none() {
            self.active_tab_id = targets
                .iter()
                .find(|t| t.url.starts_with("http://") || t.url.starts_with("https://"))
                .or_else(|| targets.first())
                .and_then(|t| self.target_to_id.get(&t.target_id).copied());
        }

        let active_id = self.active_tab_id;
        targets
            .iter()
            .filter_map(|t| {
                let id = *self.target_to_id.get(&t.target_id)?;
                Some(BrowserTabInfo {
                    id,
                    title: t.title.clone(),
                    url: t.url.clone(),
                    active: Some(id) == active_id,
                })
            })
            .collect()
    }

    fn resolve_target(&self, tab_id: Option<i64>) -> Result<(i64, String), BrowserHostError> {
        let resolved_id = tab_id.or(self.active_tab_id).ok_or_else(|| {
            BrowserHostError::new(
                BrowserErrorKind::NoActiveTab,
                "No active browser tab is currently open.",
            )
        })?;
        let target_id = self
            .id_to_target
            .get(&resolved_id)
            .cloned()
            .ok_or_else(|| {
                BrowserHostError::new(
                    BrowserErrorKind::TabNotFound,
                    format!("Browser tab {resolved_id} was not found."),
                )
            })?;
        Ok((resolved_id, target_id))
    }
}

#[derive(Debug, Clone)]
struct CdpTargetInfo {
    target_id: String,
    title: String,
    url: String,
}

/// Chromium CDP adapter for Desktop and VS Code Work mode (`BrowserHost`).
pub struct DesktopCdpBrowserHost {
    profile_dir: PathBuf,
    http: ProviderHttpClient,
    registry: Arc<Mutex<CdpTabRegistry>>,
    launch_lock: Arc<Mutex<()>>,
    headless: AtomicBool,
}

impl std::fmt::Debug for DesktopCdpBrowserHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DesktopCdpBrowserHost")
            .field("profile_dir", &self.profile_dir)
            .finish_non_exhaustive()
    }
}

impl DesktopCdpBrowserHost {
    /// Creates a CDP browser host storing managed Chromium state under `operon_home/browser-profile`.
    #[must_use]
    pub fn new(operon_home: &Path, http: ProviderHttpClient) -> Self {
        Self {
            profile_dir: operon_home.join("browser-profile"),
            http,
            registry: Arc::new(Mutex::new(CdpTabRegistry::default())),
            launch_lock: Arc::new(Mutex::new(())),
            headless: AtomicBool::new(false),
        }
    }

    /// Configures whether newly launched Chromium CDP processes pass `--headless=new`.
    pub fn set_headless(&self, headless: bool) {
        self.headless.store(headless, Ordering::SeqCst);
    }

    fn port_file(&self) -> PathBuf {
        self.profile_dir.join(".cdp-port")
    }

    async fn try_discover_ws_url(&self) -> Option<String> {
        let mut candidates: Vec<String> = Vec::new();
        if let Ok(explicit_url) = env::var("OPERON_CDP_URL") {
            let trimmed = explicit_url.trim().trim_end_matches('/').to_string();
            if !trimmed.is_empty() {
                if trimmed.starts_with("ws://") || trimmed.starts_with("wss://") {
                    return Some(trimmed);
                }
                candidates.push(trimmed);
            }
        }
        if let Ok(port_str) = env::var("OPERON_CDP_PORT")
            && let Ok(port) = port_str.trim().parse::<u16>()
        {
            candidates.push(format!("http://127.0.0.1:{port}"));
        }
        if let Ok(saved) = fs::read_to_string(self.port_file())
            && let Ok(port) = saved.trim().parse::<u16>()
        {
            candidates.push(format!("http://127.0.0.1:{port}"));
        }
        candidates.push(format!("http://127.0.0.1:{DEFAULT_CDP_PORT}"));

        for base in candidates {
            if let Some(ws) = fetch_cdp_ws_url(self.http.client(), &base).await {
                return Some(ws);
            }
        }
        None
    }

    async fn ensure_cdp_ws_url(&self, allow_launch: bool) -> Result<String, BrowserHostError> {
        if let Some(ws) = self.try_discover_ws_url().await {
            return Ok(ws);
        }
        if !allow_launch {
            return Err(BrowserHostError::new(
                BrowserErrorKind::Unavailable,
                "No active Chromium CDP session is running.",
            ));
        }

        let _guard = self.launch_lock.lock().await;
        if let Some(ws) = self.try_discover_ws_url().await {
            return Ok(ws);
        }

        let browser_bin = find_chromium_executable().ok_or_else(|| {
            BrowserHostError::new(
                BrowserErrorKind::Unavailable,
                "Could not locate Chrome, Edge, or Chromium executable on this machine.",
            )
            .with_hint("Install Chrome/Edge or launch Chromium with --remote-debugging-port=9222.")
        })?;

        let port = allocate_free_port().map_err(|err| {
            BrowserHostError::new(
                BrowserErrorKind::Unavailable,
                format!("Failed to allocate local CDP port: {err}"),
            )
        })?;

        fs::create_dir_all(&self.profile_dir).map_err(|err| {
            BrowserHostError::new(
                BrowserErrorKind::Unavailable,
                format!("Failed to create browser profile dir: {err}"),
            )
        })?;
        let _ = fs::write(self.port_file(), port.to_string());

        let mut cmd = Command::new(&browser_bin);
        cmd.arg(format!("--user-data-dir={}", self.profile_dir.display()))
            .arg(format!("--remote-debugging-port={port}"))
            .arg("--no-first-run")
            .arg("--no-default-browser-check");
        if self.headless.load(Ordering::SeqCst) {
            cmd.arg("--headless=new");
        }
        cmd.arg("about:blank")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| {
                BrowserHostError::new(
                    BrowserErrorKind::Unavailable,
                    format!(
                        "Failed to launch Chromium ({}): {err}",
                        browser_bin.display()
                    ),
                )
            })?;

        let base = format!("http://127.0.0.1:{port}");
        let deadline = tokio::time::Instant::now() + CDP_CONNECT_TIMEOUT;
        while tokio::time::Instant::now() < deadline {
            if let Some(ws) = fetch_cdp_ws_url(self.http.client(), &base).await {
                return Ok(ws);
            }
            tokio::time::sleep(Duration::from_millis(150)).await;
        }

        Err(BrowserHostError::new(
            BrowserErrorKind::Timeout,
            "Timed out waiting for launched Chromium CDP endpoint to accept connections.",
        ))
    }

    async fn connect_and_sync(
        &self,
        allow_launch: bool,
    ) -> Result<(CdpConnection, Vec<BrowserTabInfo>), BrowserHostError> {
        let ws_url = self.ensure_cdp_ws_url(allow_launch).await?;
        let mut conn = CdpConnection::connect(&ws_url).await?;
        let targets = conn.list_page_targets().await?;
        let tabs = self.registry.lock().await.sync_targets(&targets);
        Ok((conn, tabs))
    }
}

impl BrowserHost for DesktopCdpBrowserHost {
    fn tabs(
        &self,
        action: BrowserTabsAction,
    ) -> BrowserFuture<'_, Result<BrowserTabsResult, BrowserHostError>> {
        Box::pin(async move {
            let (mut conn, mut tabs) = self.connect_and_sync(true).await?;
            match action {
                BrowserTabsAction::List => {
                    let active_tab_id = self.registry.lock().await.active_tab_id;
                    Ok(BrowserTabsResult {
                        tabs,
                        active_tab_id,
                        note: None,
                    })
                }
                BrowserTabsAction::Switch { tab_id } => {
                    let target_id = {
                        let mut reg = self.registry.lock().await;
                        let (id, tid) = reg.resolve_target(Some(tab_id))?;
                        reg.active_tab_id = Some(id);
                        tid
                    };
                    conn.send_cmd(
                        "Target.activateTarget",
                        None,
                        json!({ "targetId": target_id }),
                    )
                    .await?;
                    let targets = conn.list_page_targets().await?;
                    tabs = self.registry.lock().await.sync_targets(&targets);
                    Ok(BrowserTabsResult {
                        tabs,
                        active_tab_id: Some(tab_id),
                        note: Some(format!("Switched to tab {tab_id}.")),
                    })
                }
                BrowserTabsAction::Open { url } => {
                    let res = conn
                        .send_cmd("Target.createTarget", None, json!({ "url": url }))
                        .await?;
                    let new_target_id = res
                        .get("targetId")
                        .and_then(Value::as_str)
                        .ok_or_else(|| {
                            BrowserHostError::new(
                                BrowserErrorKind::HostError,
                                "CDP Target.createTarget omitted targetId",
                            )
                        })?
                        .to_string();
                    tokio::time::sleep(Duration::from_millis(450)).await;
                    let targets = conn.list_page_targets().await?;
                    let (tabs_after, active_id) = {
                        let mut reg = self.registry.lock().await;
                        let synced = reg.sync_targets(&targets);
                        let created_id = reg.target_to_id.get(&new_target_id).copied();
                        if let Some(id) = created_id {
                            reg.active_tab_id = Some(id);
                        }
                        (
                            synced
                                .into_iter()
                                .map(|mut t| {
                                    t.active = Some(t.id) == reg.active_tab_id;
                                    t
                                })
                                .collect(),
                            reg.active_tab_id,
                        )
                    };
                    Ok(BrowserTabsResult {
                        tabs: tabs_after,
                        active_tab_id: active_id,
                        note: Some(format!("Opened {url}.")),
                    })
                }
                BrowserTabsAction::Close { tab_id } => {
                    let target_id = self.registry.lock().await.resolve_target(Some(tab_id))?.1;
                    conn.send_cmd("Target.closeTarget", None, json!({ "targetId": target_id }))
                        .await?;
                    tokio::time::sleep(Duration::from_millis(120)).await;
                    let targets = conn.list_page_targets().await?;
                    let mut reg = self.registry.lock().await;
                    let synced = reg.sync_targets(&targets);
                    let active_tab_id = reg.active_tab_id;
                    Ok(BrowserTabsResult {
                        tabs: synced,
                        active_tab_id,
                        note: Some(format!("Closed tab {tab_id}.")),
                    })
                }
            }
        })
    }

    fn navigate(
        &self,
        tab_id: Option<i64>,
        action: BrowserNavigateAction,
    ) -> BrowserFuture<'_, Result<BrowserNavigateResult, BrowserHostError>> {
        Box::pin(async move {
            let (mut conn, _) = self.connect_and_sync(true).await?;
            let (resolved_id, target_id) = self.registry.lock().await.resolve_target(tab_id)?;
            let session_id = conn.attach_to_target(&target_id).await?;
            let _ = conn
                .send_cmd("Page.enable", Some(&session_id), json!({}))
                .await;

            match action {
                BrowserNavigateAction::Goto { url } => {
                    conn.send_cmd("Page.navigate", Some(&session_id), json!({ "url": url }))
                        .await?;
                }
                BrowserNavigateAction::Back | BrowserNavigateAction::Forward => {
                    let hist = conn
                        .send_cmd("Page.getNavigationHistory", Some(&session_id), json!({}))
                        .await?;
                    let cur_idx = hist
                        .get("currentIndex")
                        .and_then(Value::as_i64)
                        .unwrap_or(0);
                    let target_idx = if matches!(action, BrowserNavigateAction::Back) {
                        cur_idx - 1
                    } else {
                        cur_idx + 1
                    };
                    if let Some(entry_id) = hist
                        .get("entries")
                        .and_then(Value::as_array)
                        .and_then(|arr| usize::try_from(target_idx).ok().and_then(|i| arr.get(i)))
                        .and_then(|e| e.get("id"))
                        .and_then(Value::as_i64)
                    {
                        conn.send_cmd(
                            "Page.navigateToHistoryEntry",
                            Some(&session_id),
                            json!({ "entryId": entry_id }),
                        )
                        .await?;
                    }
                }
                BrowserNavigateAction::Reload => {
                    conn.send_cmd("Page.reload", Some(&session_id), json!({}))
                        .await?;
                }
            }

            tokio::time::sleep(Duration::from_millis(600)).await;
            let meta = conn
                .eval_value(&session_id, &format!("({CLEAR_REFS_FN_JS})()"))
                .await
                .unwrap_or_else(|_| json!({}));
            let _ = conn
                .send_cmd(
                    "Target.detachFromTarget",
                    None,
                    json!({ "sessionId": session_id }),
                )
                .await;

            Ok(BrowserNavigateResult {
                tab_id: resolved_id,
                title: meta
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                url: meta
                    .get("url")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                status: "loaded (refs cleared; call browser_snapshot to inspect elements)"
                    .to_string(),
            })
        })
    }

    fn snapshot(
        &self,
        req: BrowserSnapshotRequest,
    ) -> BrowserFuture<'_, Result<BrowserSnapshotResult, BrowserHostError>> {
        Box::pin(async move {
            let (mut conn, _) = self.connect_and_sync(true).await?;
            let (resolved_id, target_id) = self.registry.lock().await.resolve_target(req.tab_id)?;
            let session_id = conn.attach_to_target(&target_id).await?;

            let expr = format!("({SNAPSHOT_FN_JS})({})", req.max_chars);
            let snap_val = conn.eval_value(&session_id, &expr).await?;

            let screenshot_base64 = if req.include_screenshot {
                conn.send_cmd(
                    "Page.captureScreenshot",
                    Some(&session_id),
                    json!({ "format": "png" }),
                )
                .await
                .ok()
                .and_then(|v| v.get("data").and_then(Value::as_str).map(str::to_string))
            } else {
                None
            };

            let _ = conn
                .send_cmd(
                    "Target.detachFromTarget",
                    None,
                    json!({ "sessionId": session_id }),
                )
                .await;

            let elements: Vec<BrowserSnapshotElement> = snap_val
                .get("elements")
                .cloned()
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or_default();

            Ok(BrowserSnapshotResult {
                tab_id: resolved_id,
                title: snap_val
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                url: snap_val
                    .get("url")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                elements,
                page_text: snap_val
                    .get("page_text")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                truncated: snap_val
                    .get("truncated")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                screenshot_mime_type: screenshot_base64.as_ref().map(|_| "image/png".to_string()),
                screenshot_base64,
            })
        })
    }

    fn click(
        &self,
        req: BrowserClickRequest,
    ) -> BrowserFuture<'_, Result<BrowserClickResult, BrowserHostError>> {
        Box::pin(async move {
            let (mut conn, _) = self.connect_and_sync(false).await?;
            let (resolved_id, target_id) = self.registry.lock().await.resolve_target(req.tab_id)?;
            let session_id = conn.attach_to_target(&target_id).await?;

            let ref_json = serde_json::to_string(&req.r#ref).unwrap_or_else(|_| "\"\"".into());
            let expr = format!("({CLICK_FN_JS})({ref_json}, {})", req.press_enter);
            let out = conn.eval_value(&session_id, &expr).await?;
            let _ = conn
                .send_cmd(
                    "Target.detachFromTarget",
                    None,
                    json!({ "sessionId": session_id }),
                )
                .await;

            if !out.get("ok").and_then(Value::as_bool).unwrap_or(false) {
                let msg = out
                    .get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("Element ref is stale.")
                    .to_string();
                let kind = if out.get("stale").and_then(Value::as_bool).unwrap_or(false) {
                    BrowserErrorKind::StaleElementRef
                } else {
                    BrowserErrorKind::HostError
                };
                return Err(BrowserHostError::new(kind, msg));
            }

            Ok(BrowserClickResult {
                tab_id: resolved_id,
                r#ref: req.r#ref,
                role: out
                    .get("role")
                    .and_then(Value::as_str)
                    .unwrap_or("element")
                    .to_string(),
                label: out
                    .get("label")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                current_url: out
                    .get("current_url")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            })
        })
    }

    fn fill(
        &self,
        tab_id: Option<i64>,
        fields: Vec<BrowserFillField>,
    ) -> BrowserFuture<'_, Result<BrowserFillResult, BrowserHostError>> {
        Box::pin(async move {
            let (mut conn, _) = self.connect_and_sync(false).await?;
            let (resolved_id, target_id) = self.registry.lock().await.resolve_target(tab_id)?;
            let session_id = conn.attach_to_target(&target_id).await?;

            let fields_json = serde_json::to_string(&fields)
                .map_err(|e| BrowserHostError::new(BrowserErrorKind::HostError, e.to_string()))?;
            let expr = format!("({FILL_FN_JS})({fields_json})");
            let out = conn.eval_value(&session_id, &expr).await?;
            let _ = conn
                .send_cmd(
                    "Target.detachFromTarget",
                    None,
                    json!({ "sessionId": session_id }),
                )
                .await;

            let outcomes: Vec<BrowserFillFieldOutcome> =
                serde_json::from_value(out).map_err(|err| {
                    BrowserHostError::new(
                        BrowserErrorKind::HostError,
                        format!("Invalid fill outcome payload from CDP: {err}"),
                    )
                })?;

            Ok(BrowserFillResult {
                tab_id: resolved_id,
                outcomes,
            })
        })
    }

    fn scroll(
        &self,
        req: BrowserScrollRequest,
    ) -> BrowserFuture<'_, Result<BrowserScrollResult, BrowserHostError>> {
        Box::pin(async move {
            let (mut conn, _) = self.connect_and_sync(false).await?;
            let (resolved_id, target_id) = self.registry.lock().await.resolve_target(req.tab_id)?;
            let session_id = conn.attach_to_target(&target_id).await?;

            let dir_json =
                serde_json::to_string(req.direction.as_str()).unwrap_or_else(|_| "\"down\"".into());
            let ref_json = serde_json::to_string(&req.r#ref).unwrap_or_else(|_| "null".into());
            let expr = format!("({SCROLL_FN_JS})({dir_json}, {ref_json})");
            let out = conn.eval_value(&session_id, &expr).await?;
            let _ = conn
                .send_cmd(
                    "Target.detachFromTarget",
                    None,
                    json!({ "sessionId": session_id }),
                )
                .await;

            if !out.get("ok").and_then(Value::as_bool).unwrap_or(false) {
                let msg = out
                    .get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("Scroll container ref is stale.")
                    .to_string();
                let kind = if out.get("stale").and_then(Value::as_bool).unwrap_or(false) {
                    BrowserErrorKind::StaleElementRef
                } else {
                    BrowserErrorKind::HostError
                };
                return Err(BrowserHostError::new(kind, msg));
            }

            Ok(BrowserScrollResult {
                tab_id: resolved_id,
                direction: req.direction,
                y_offset: out.get("y_offset").and_then(Value::as_i64).unwrap_or(0),
                scroll_height: out
                    .get("scroll_height")
                    .and_then(Value::as_i64)
                    .unwrap_or(0),
            })
        })
    }

    fn active_tab_summary(&self) -> BrowserFuture<'_, Option<BrowserTabInfo>> {
        Box::pin(async move {
            // Never launch a browser window just for prompt summary; only inspect if already open.
            let Ok((_, tabs)) = self.connect_and_sync(false).await else {
                return None;
            };
            tabs.into_iter().find(|t| t.active)
        })
    }
}

struct CdpConnection {
    ws: tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
    next_id: u64,
}

impl CdpConnection {
    async fn connect(ws_url: &str) -> Result<Self, BrowserHostError> {
        let (ws, _) = tokio::time::timeout(CDP_CONNECT_TIMEOUT, connect_async(ws_url))
            .await
            .map_err(|_| {
                BrowserHostError::new(
                    BrowserErrorKind::Timeout,
                    "Timed out connecting to Chromium CDP WebSocket.",
                )
            })?
            .map_err(|err| {
                BrowserHostError::new(
                    BrowserErrorKind::Unavailable,
                    format!("Failed to connect to Chromium CDP WebSocket ({ws_url}): {err}"),
                )
            })?;
        Ok(Self { ws, next_id: 1 })
    }

    async fn send_cmd(
        &mut self,
        method: &str,
        session_id: Option<&str>,
        params: Value,
    ) -> Result<Value, BrowserHostError> {
        let id = self.next_id;
        self.next_id += 1;

        let mut payload = json!({
            "id": id,
            "method": method,
            "params": params,
        });
        if let Some(sid) = session_id
            && let Some(obj) = payload.as_object_mut()
        {
            obj.insert("sessionId".into(), json!(sid));
        }

        self.ws
            .send(Message::Text(payload.to_string().into()))
            .await
            .map_err(|err| {
                BrowserHostError::new(
                    BrowserErrorKind::Unavailable,
                    format!("CDP send error ({method}): {err}"),
                )
            })?;

        let deadline = tokio::time::Instant::now() + CDP_CMD_TIMEOUT;
        while tokio::time::Instant::now() < deadline {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            let frame = tokio::time::timeout(remaining, self.ws.next())
                .await
                .map_err(|_| {
                    BrowserHostError::new(
                        BrowserErrorKind::Timeout,
                        format!("CDP command '{method}' timed out."),
                    )
                })?;

            let Some(msg_res) = frame else {
                return Err(BrowserHostError::new(
                    BrowserErrorKind::Unavailable,
                    "CDP WebSocket closed unexpectedly.",
                ));
            };
            let msg = msg_res.map_err(|err| {
                BrowserHostError::new(
                    BrowserErrorKind::Unavailable,
                    format!("CDP read error: {err}"),
                )
            })?;

            if let Message::Text(txt) = msg
                && let Ok(parsed) = serde_json::from_str::<Value>(&txt)
                && parsed.get("id").and_then(Value::as_u64) == Some(id)
            {
                if let Some(err_obj) = parsed.get("error") {
                    let message = err_obj
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown CDP error");
                    return Err(BrowserHostError::new(
                        BrowserErrorKind::HostError,
                        format!("CDP {method}: {message}"),
                    ));
                }
                return Ok(parsed.get("result").cloned().unwrap_or(Value::Null));
            }
        }

        Err(BrowserHostError::new(
            BrowserErrorKind::Timeout,
            format!("CDP command '{method}' timed out."),
        ))
    }

    async fn list_page_targets(&mut self) -> Result<Vec<CdpTargetInfo>, BrowserHostError> {
        let res = self.send_cmd("Target.getTargets", None, json!({})).await?;
        let arr = res
            .get("targetInfos")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        Ok(arr
            .into_iter()
            .filter_map(|item| {
                let kind = item.get("type").and_then(Value::as_str)?;
                if kind != "page" {
                    return None;
                }
                let url = item
                    .get("url")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                if url.starts_with("devtools://") {
                    return None;
                }
                let target_id = item.get("targetId").and_then(Value::as_str)?.to_string();
                let title = item
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                Some(CdpTargetInfo {
                    target_id,
                    title,
                    url,
                })
            })
            .collect())
    }

    async fn attach_to_target(&mut self, target_id: &str) -> Result<String, BrowserHostError> {
        let res = self
            .send_cmd(
                "Target.attachToTarget",
                None,
                json!({ "targetId": target_id, "flatten": true }),
            )
            .await?;
        res.get("sessionId")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| {
                BrowserHostError::new(
                    BrowserErrorKind::HostError,
                    "CDP Target.attachToTarget omitted sessionId",
                )
            })
    }

    async fn eval_value(
        &mut self,
        session_id: &str,
        expression: &str,
    ) -> Result<Value, BrowserHostError> {
        let res = self
            .send_cmd(
                "Runtime.evaluate",
                Some(session_id),
                json!({
                    "expression": expression,
                    "returnByValue": true,
                    "awaitPromise": true
                }),
            )
            .await?;

        if let Some(exc) = res.get("exceptionDetails") {
            let desc = exc
                .get("exception")
                .and_then(|e| e.get("description"))
                .and_then(Value::as_str)
                .or_else(|| exc.get("text").and_then(Value::as_str))
                .unwrap_or("JavaScript execution failed");
            return Err(BrowserHostError::new(
                BrowserErrorKind::HostError,
                format!("Browser script error: {desc}"),
            ));
        }

        Ok(res
            .get("result")
            .and_then(|r| r.get("value"))
            .cloned()
            .unwrap_or(Value::Null))
    }
}

async fn fetch_cdp_ws_url(client: &reqwest::Client, base_http: &str) -> Option<String> {
    let url = format!("{}/json/version", base_http.trim_end_matches('/'));
    let resp = client
        .get(&url)
        .timeout(Duration::from_millis(750))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let json_val: Value = resp.json().await.ok()?;
    json_val
        .get("webSocketDebuggerUrl")
        .and_then(Value::as_str)
        .map(str::to_string)
}

fn allocate_free_port() -> std::io::Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    Ok(listener.local_addr()?.port())
}

fn find_chromium_executable() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let mut candidates = Vec::new();
        for env_key in ["ProgramFiles", "ProgramFiles(x86)", "LocalAppData"] {
            if let Ok(root) = env::var(env_key) {
                let p = PathBuf::from(root);
                candidates.push(p.join("Google\\Chrome\\Application\\chrome.exe"));
                candidates.push(p.join("Microsoft\\Edge\\Application\\msedge.exe"));
                candidates.push(p.join("BraveSoftware\\Brave-Browser\\Application\\brave.exe"));
            }
        }
        candidates.into_iter().find(|p| p.is_file())
    }

    #[cfg(target_os = "macos")]
    {
        let candidates = [
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
            "/Applications/Chromium.app/Contents/MacOS/Chromium",
        ];
        candidates
            .into_iter()
            .map(PathBuf::from)
            .find(|p| p.is_file())
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let candidates = [
            "/usr/bin/google-chrome",
            "/usr/bin/google-chrome-stable",
            "/usr/bin/chromium",
            "/usr/bin/chromium-browser",
            "/usr/bin/microsoft-edge",
        ];
        candidates
            .into_iter()
            .map(PathBuf::from)
            .find(|p| p.is_file())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_registry_assigns_stable_numeric_ids_and_tracks_active_tab() {
        let mut reg = CdpTabRegistry::default();
        let initial = vec![
            CdpTargetInfo {
                target_id: "t_alpha".into(),
                title: "Docs".into(),
                url: "https://docs.rs".into(),
            },
            CdpTargetInfo {
                target_id: "t_beta".into(),
                title: "GitHub".into(),
                url: "https://github.com".into(),
            },
        ];
        let tabs = reg.sync_targets(&initial);
        assert_eq!(tabs.len(), 2);
        assert_eq!(tabs[0].id, 1);
        assert!(tabs[0].active);
        assert_eq!(tabs[1].id, 2);

        // Close alpha; beta retains numeric ID 2 and becomes active.
        let updated = reg.sync_targets(&initial[1..]);
        assert_eq!(updated.len(), 1);
        assert_eq!(updated[0].id, 2);
        assert!(updated[0].active);
    }
}
