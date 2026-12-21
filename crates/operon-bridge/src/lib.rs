//! Unified JSON-RPC 2.0 bridge & router for Operon.
//!
//! What this crate does:
//! - Acts as the thin transport and routing layer sitting between the 4 host shells
//!   (Tauri Desktop, Tauri Mobile, VS Code, Chrome) and the `operon-rs` core engine.
//! - Keeps zero direct `~/.operon/` file I/O, LLM wire logic, or global session statics:
//!   per-session `SessionCommand` channels and pending reverse-RPC calls live inside
//!   `BridgeState` keyed by `session_id` / request `id`.
//!
//! How modules connect:
//! - `protocol` & `transport` -> strict JSON-RPC 2.0 envelopes and the `RpcSink` abstraction.
//! - `handlers` -> thin dot-namespaced RPC adapters (`system.*`, `settings.*`, `provider.*`, ...).
//! - `host` -> event streaming (`event_pump`) and reverse-RPC `BrowserHost` bridge (`browser_bridge`).
//! - `remote` -> cross-device WebSocket Remote Control relay client (Mobile) and host (Desktop/VS Code).
//! - `bin/operon` -> headless async daemon binary (`--stdio` & Chrome `--native-messaging`).

pub mod handlers;
pub mod host;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod inbound;
pub mod protocol;
pub mod remote;
pub mod transport;

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use operon_rs::config::schema::HostKind;
use operon_rs::config::{ConfigStore, OperonPaths, OperonWatcher, bootstrap_operon_dir};
use operon_rs::error::{OperonError, Result as EngineResult};
use operon_rs::events::{SessionCommand, StorageChangedEvent};
use operon_rs::providers::{ModelCatalogEntry, ProviderHttpClient};
use operon_rs::session::SessionStore;
use operon_rs::sync::drive::DriveSyncEngine;
use operon_rs::sync::oauth::{
    GoogleAuthManager, GoogleOAuthEndpoints, OAuthBrowserLauncher, TokenStore,
};
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use operon_rs::tools::browser::BrowserHost;
use serde_json::Value;
use tokio::sync::{Mutex, Notify, RwLock, mpsc, oneshot};

#[cfg(not(any(target_os = "android", target_os = "ios")))]
use crate::host::browser_bridge::ReverseRpcBrowserHost;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use crate::host::desktop_cdp::DesktopCdpBrowserHost;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use crate::host::voice::VoiceManager;

use crate::protocol::{
    ERR_INVALID_REQUEST, ERR_PARSE, InboundRpcEnvelope, RpcError, RpcResponse, rpc_id_key,
};
use crate::remote::client::RemoteClientManager;
use crate::remote::protocol::RemoteUiState;
use crate::transport::{BroadcastSink, RpcSink};

/// Map of pending reverse-RPC calls (`rev_<ULID>`) awaiting host replies.
pub type PendingReverseCalls =
    Arc<Mutex<HashMap<String, oneshot::Sender<Result<Value, RpcError>>>>>;

/// Shared per-instance state backing [`RpcRouter`] with zero process-global session statics.
pub struct BridgeState {
    /// Atomic persistence store over `~/.operon/`.
    pub config: ConfigStore,
    /// Atomic session bundle store over `~/.operon/sessions/` & `index.json`.
    pub session_store: SessionStore,
    /// Shared HTTP client wrapper inside `operon-rs` for provider discovery/metadata & SSE.
    pub provider_http: ProviderHttpClient,
    /// Google OAuth 2.0 PKCE coordinator & token refresh manager.
    pub auth: Arc<GoogleAuthManager>,
    /// Google Drive `appDataFolder` bidirectional sync engine.
    pub drive_sync: Arc<DriveSyncEngine>,
    /// Mobile Remote Cockpit WebSocket relay client manager.
    pub remote_client: Arc<RemoteClientManager>,
    /// Per-session inbound command channels keyed by `session_id`.
    pub active_sessions: Arc<RwLock<HashMap<String, mpsc::Sender<SessionCommand>>>>,
    /// Ephemeral follow-up threads with their own cancellation and history.
    pub side_chats: operon_rs::session::side_chat::SideChats,
    /// Pending bridge-initiated reverse-RPC calls (`rev_<ULID>`) awaiting host replies.
    pub pending_reverse_calls: PendingReverseCalls,
    /// In-memory cache of live discovered models per provider ID.
    pub discovered_models_cache: Arc<RwLock<HashMap<String, Vec<ModelCatalogEntry>>>>,
    /// Fan-out outbound notification sink (`primary` + active remote host sinks).
    pub broadcast_sink: Arc<BroadcastSink>,
    /// Signal waking the background `remote::host` connector when auth or settings change.
    remote_wake: Arc<Notify>,
    /// Signal waking `spawn_periodic_drive_sync` when local `notify` filesystem changes settle.
    drive_sync_wake: Arc<Notify>,
    /// Whether this bridge connection is running over Chrome Native Messaging (`--native-messaging`).
    pub native_messaging: AtomicBool,
    /// Whether the parent Desktop host supports reverse-RPC `browser.call` against its built-in WebView browser.
    pub builtin_browser_host: AtomicBool,
    /// Host shell identity advertised over P2P Remote Control (`desktop`, `vscode`, `chrome`, `mobile`).
    host_kind: RwLock<HostKind>,
    /// Latest UI navigation snapshot cached by host/client for instant AnyDesk initial sync.
    cached_ui_state: RwLock<Option<RemoteUiState>>,
    /// Shared Desktop/VS Code Chromium CDP backend (omitted on Mobile).
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pub desktop_cdp: Arc<DesktopCdpBrowserHost>,
    /// Native desktop speech-to-text dictation manager (omitted on Mobile).
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pub voice: VoiceManager,
}

impl std::fmt::Debug for BridgeState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BridgeState")
            .field("config", &self.config)
            .field("session_store", &self.session_store)
            .finish_non_exhaustive()
    }
}

impl BridgeState {
    /// Bootstraps `~/.operon/` (or mobile app-private dir) idempotently and initializes `BridgeState`.
    pub fn init(paths: OperonPaths) -> EngineResult<Arc<Self>> {
        bootstrap_operon_dir(&paths)?;
        let config = ConfigStore::new(paths);
        let provider_http = ProviderHttpClient::new();
        let auth = Arc::new(GoogleAuthManager::with_defaults(
            config.clone(),
            provider_http.clone(),
        ));
        Self::finish_init(config, provider_http, auth)
    }

    /// Initializes `BridgeState` with explicit OAuth `TokenStore` & `OAuthBrowserLauncher`
    /// adapters (used by Android Tauri Keystore/Intent bridges and isolated tests).
    pub fn init_with_oauth(
        paths: OperonPaths,
        token_store: Arc<dyn TokenStore>,
        browser_launcher: Arc<dyn OAuthBrowserLauncher>,
        endpoints: GoogleOAuthEndpoints,
    ) -> EngineResult<Arc<Self>> {
        bootstrap_operon_dir(&paths)?;
        let config = ConfigStore::new(paths);
        let provider_http = ProviderHttpClient::new();
        let auth = Arc::new(GoogleAuthManager::new(
            config.clone(),
            provider_http.clone(),
            token_store,
            browser_launcher,
            endpoints,
        ));
        Self::finish_init(config, provider_http, auth)
    }

    fn finish_init(
        config: ConfigStore,
        provider_http: ProviderHttpClient,
        auth: Arc<GoogleAuthManager>,
    ) -> EngineResult<Arc<Self>> {
        let session_store = SessionStore::new(config.clone());
        let drive_sync = Arc::new(DriveSyncEngine::with_defaults(
            config.clone(),
            Arc::clone(&auth),
            provider_http.clone(),
        ));
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        let desktop_cdp = Arc::new(DesktopCdpBrowserHost::new(
            config.paths().root(),
            provider_http.clone(),
        ));
        Ok(Arc::new(Self {
            config,
            session_store,
            provider_http,
            auth,
            drive_sync,
            remote_client: Arc::new(RemoteClientManager::new()),
            active_sessions: Arc::new(RwLock::new(HashMap::new())),
            side_chats: operon_rs::session::side_chat::SideChats::default(),
            pending_reverse_calls: Arc::new(Mutex::new(HashMap::new())),
            discovered_models_cache: Arc::new(RwLock::new(HashMap::new())),
            broadcast_sink: Arc::new(BroadcastSink::new()),
            remote_wake: Arc::new(Notify::new()),
            drive_sync_wake: Arc::new(Notify::new()),
            native_messaging: AtomicBool::new(false),
            builtin_browser_host: AtomicBool::new(
                std::env::var("OPERON_HOST_CAPABILITY_BUILTIN_BROWSER").as_deref() == Ok("1"),
            ),
            host_kind: RwLock::new(if cfg!(any(target_os = "android", target_os = "ios")) {
                HostKind::Mobile
            } else {
                HostKind::Desktop
            }),
            cached_ui_state: RwLock::new(None),
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            desktop_cdp,
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            voice: VoiceManager::new(),
        }))
    }

    /// Registers the active outbound [`RpcSink`] used by streaming `session.event` pumps.
    pub fn set_sink(&self, sink: Arc<dyn RpcSink>) {
        self.broadcast_sink.set_primary(sink);
    }

    /// Returns a cloned handle to the fan-out [`RpcSink`], if any primary or remote sink is active.
    #[must_use]
    pub fn sink(&self) -> Option<Arc<dyn RpcSink>> {
        if self.broadcast_sink.has_any_sink() {
            Some(Arc::clone(&self.broadcast_sink) as Arc<dyn RpcSink>)
        } else {
            None
        }
    }

    /// Updates the host shell identity (`desktop`, `vscode`, `chrome`, `mobile`).
    pub fn set_host_kind(&self, kind: HostKind) {
        if let Ok(mut guard) = self.host_kind.try_write() {
            *guard = kind;
        }
    }

    /// Returns the active host shell identity.
    #[must_use]
    pub fn host_kind(&self) -> HostKind {
        self.host_kind
            .try_read()
            .map_or(HostKind::Desktop, |g| *g)
    }

    /// Caches the latest [`RemoteUiState`] snapshot for instant initial Mobile mirroring.
    pub async fn set_cached_ui_state(&self, state: RemoteUiState) {
        *self.cached_ui_state.write().await = Some(state);
    }

    /// Returns the most recently cached [`RemoteUiState`], if any.
    pub async fn get_cached_ui_state(&self) -> Option<RemoteUiState> {
        self.cached_ui_state.read().await.clone()
    }

    /// Returns the [`Notify`] handle used to wake the background `remote::host` loop.
    #[must_use]
    pub fn remote_wake_notify(&self) -> &Arc<Notify> {
        &self.remote_wake
    }

    /// Wakes the background Drive sync loop for a debounced real-time sync pass.
    pub fn request_drive_sync(&self) {
        self.drive_sync_wake.notify_one();
    }

    /// Returns the [`Notify`] handle woken by `notify` watcher events and local edits.
    #[must_use]
    pub fn drive_sync_wake_notify(&self) -> &Arc<Notify> {
        &self.drive_sync_wake
    }

    /// Marks whether this bridge instance is serving Chrome Native Messaging.
    pub fn set_native_messaging(&self, enabled: bool) {
        self.native_messaging.store(enabled, Ordering::SeqCst);
    }

    /// Returns `true` when running over Chrome Native Messaging (`--native-messaging`).
    #[must_use]
    pub fn is_native_messaging(&self) -> bool {
        self.native_messaging.load(Ordering::SeqCst)
    }

    /// Marks whether the parent host supports `browser.call` reverse-RPC on its built-in browser.
    pub fn set_builtin_browser_host(&self, enabled: bool) {
        self.builtin_browser_host.store(enabled, Ordering::SeqCst);
    }

    /// Selects the [`BrowserHost`] backend for a session based on host surface, host capability,
    /// and `config.browser.agent_browser_target`.
    ///
    /// - Chrome (`--native-messaging` or `host == "chrome"`): `ReverseRpcBrowserHost` when `Builtin`
    ///   (or when running over native messaging), else `DesktopCdpBrowserHost`.
    /// - Desktop (`host == "desktop"`): `ReverseRpcBrowserHost` when `Builtin` and the parent
    ///   Desktop shell advertises `OPERON_HOST_CAPABILITY_BUILTIN_BROWSER=1` with an active sink;
    ///   otherwise `DesktopCdpBrowserHost`.
    /// - VS Code (`host == "vscode"`): always `DesktopCdpBrowserHost`, because VS Code's
    ///   `simpleBrowser.show` exposes no DOM automation API.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    #[must_use]
    pub fn browser_host_for_session_with_target(
        &self,
        session_host: Option<HostKind>,
        target: operon_rs::config::schema::AgentBrowserTarget,
    ) -> Option<Arc<dyn BrowserHost>> {
        use operon_rs::config::schema::AgentBrowserTarget;

        if self.is_native_messaging() || session_host == Some(HostKind::Chrome) {
            if target == AgentBrowserTarget::External && !self.is_native_messaging() {
                return Some(Arc::clone(&self.desktop_cdp) as Arc<dyn BrowserHost>);
            }
            if let Some(sink) = self.sink() {
                return Some(Arc::new(ReverseRpcBrowserHost::new(
                    Arc::clone(&self.pending_reverse_calls),
                    sink,
                )));
            }
            if self.is_native_messaging() {
                return None;
            }
        }

        if session_host == Some(HostKind::VsCode) {
            return Some(Arc::clone(&self.desktop_cdp) as Arc<dyn BrowserHost>);
        }

        if target == AgentBrowserTarget::Builtin
            && self.builtin_browser_host.load(Ordering::SeqCst)
            && let Some(sink) = self.sink()
        {
            return Some(Arc::new(ReverseRpcBrowserHost::new(
                Arc::clone(&self.pending_reverse_calls),
                sink,
            )));
        }

        Some(Arc::clone(&self.desktop_cdp) as Arc<dyn BrowserHost>)
    }

    /// Convenience wrapper defaulting to `AgentBrowserTarget::Builtin`.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    #[must_use]
    pub fn browser_host_for_session(
        &self,
        session_host: Option<HostKind>,
    ) -> Option<Arc<dyn BrowserHost>> {
        self.browser_host_for_session_with_target(
            session_host,
            operon_rs::config::schema::AgentBrowserTarget::Builtin,
        )
    }

    /// Sends a host-shell reverse-RPC call (`host.rpc`) strictly to the local primary transport
    /// (Tauri Desktop, VS Code extension host, or Chrome MV3 worker) and awaits its correlated reply.
    pub async fn forward_to_host_shell(
        &self,
        method: &str,
        params: Value,
        timeout: std::time::Duration,
    ) -> Result<Value, RpcError> {
        let Some(primary) = self.broadcast_sink.primary() else {
            return Err(RpcError::new(
                crate::protocol::ERR_INTERNAL,
                format!("Host shell is unavailable for '{method}'"),
            ));
        };
        let rev_id = format!("rev_{}", ulid::Ulid::new());
        let rev_key = crate::protocol::rpc_id_key(&serde_json::Value::String(rev_id.clone()))
            .unwrap_or_else(|| format!("s:{rev_id}"));
        let (tx, rx) = oneshot::channel();
        self.pending_reverse_calls
            .lock()
            .await
            .insert(rev_key.clone(), tx);

        let frame = serde_json::json!({
            "jsonrpc": "2.0",
            "id": rev_id,
            "method": "host.rpc",
            "params": {
                "method": method,
                "params": params,
            },
        })
        .to_string();

        if let Err(err) = primary.send_frame(&frame).await {
            self.pending_reverse_calls.lock().await.remove(&rev_key);
            return Err(RpcError::new(
                crate::protocol::ERR_INTERNAL,
                format!("Failed sending host.rpc '{method}': {err}"),
            ));
        }

        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(outcome)) => outcome,
            Ok(Err(_)) => Err(RpcError::new(
                crate::protocol::ERR_INTERNAL,
                format!("Host shell closed before replying to '{method}'"),
            )),
            Err(_) => {
                self.pending_reverse_calls.lock().await.remove(&rev_key);
                Err(RpcError::new(
                    crate::protocol::ERR_INTERNAL,
                    format!("Timed out waiting for host shell '{method}'"),
                ))
            }
        }
    }

    /// Starts the 150ms debounced filesystem watcher over `paths` and returns the
    /// watcher handle alongside the receiver consumed by `host::event_pump`.
    pub fn start_watcher(
        &self,
    ) -> EngineResult<(OperonWatcher, mpsc::Receiver<StorageChangedEvent>)> {
        let (tx, rx) = mpsc::channel(64);
        let watcher = OperonWatcher::spawn(self.config.paths(), tx)?;
        Ok((watcher, rx))
    }
}

/// Central async JSON-RPC 2.0 router shared by Mobile IPC and the `operon` daemon.
#[derive(Debug, Clone)]
pub struct RpcRouter {
    state: Arc<BridgeState>,
}

impl RpcRouter {
    /// Creates an [`RpcRouter`] backed by the provided [`BridgeState`].
    #[must_use]
    pub fn new(state: Arc<BridgeState>) -> Self {
        Self { state }
    }

    /// Resolves default `~/.operon/` paths, bootstraps storage, and builds a ready [`RpcRouter`].
    pub fn with_default_paths() -> EngineResult<Self> {
        let paths = OperonPaths::resolve_default()?;
        Ok(Self::new(BridgeState::init(paths)?))
    }

    /// Builds an [`RpcRouter`] rooted at an explicit `paths` directory (Mobile & tests).
    pub fn with_paths(paths: OperonPaths) -> EngineResult<Self> {
        Ok(Self::new(BridgeState::init(paths)?))
    }

    /// Builds an [`RpcRouter`] rooted at an explicit filesystem data directory path.
    pub fn with_data_dir(root: impl Into<std::path::PathBuf>) -> EngineResult<Self> {
        Self::with_paths(OperonPaths::from_root(root))
    }

    /// Registers an outbound [`RpcSink`] on the shared [`BridgeState`] so active
    /// `session.send` turns can push `session.event` notifications asynchronously.
    pub fn set_sink(&self, sink: Arc<dyn crate::transport::RpcSink>) {
        self.state.set_sink(sink);
    }

    /// Starts the debounced `~/.operon/` filesystem watcher over `BridgeState` and pumps
    /// `storage.changed` notifications (plus real-time Drive sync wakeups) into `sink`.
    pub fn start_storage_pump(
        &self,
        sink: Arc<dyn crate::transport::RpcSink>,
    ) -> EngineResult<(OperonWatcher, tokio::task::JoinHandle<()>)> {
        self.state.set_sink(Arc::clone(&sink));
        let (watcher, rx) = self.state.start_watcher()?;
        let handle = crate::host::event_pump::spawn_storage_event_pump_with_sync(
            rx,
            sink,
            Arc::clone(&self.state),
        );
        Ok((watcher, handle))
    }

    /// Returns a shared reference to the underlying [`BridgeState`].
    #[must_use]
    pub fn state(&self) -> &Arc<BridgeState> {
        &self.state
    }

    /// Parses and dispatches a raw JSON-RPC 2.0 message asynchronously.
    ///
    /// When Mobile Remote Cockpit is connected to a remote Desktop / VS Code host,
    /// Work-mode requests (`session.*`, `workspace.*`, `approval.respond`, `ask.respond`)
    /// are forwarded transparently over WebSocket to the paired host.
    pub async fn handle_json_str(&self, raw: &str) -> Option<String> {
        self.dispatch_json_str(raw, true).await
    }

    /// Parses and dispatches a raw JSON-RPC 2.0 message strictly against the local
    /// engine (never proxying back out via `remote::client`), used by `remote::host`.
    pub async fn handle_local_json_str(&self, raw: &str) -> Option<String> {
        self.dispatch_json_str(raw, false).await
    }

    async fn dispatch_json_str(&self, raw: &str, allow_remote_proxy: bool) -> Option<String> {
        let env: InboundRpcEnvelope = match serde_json::from_str(raw) {
            Ok(parsed) => parsed,
            Err(err) => {
                return Some(
                    RpcResponse::err(
                        Value::Null,
                        RpcError::new(ERR_PARSE, format!("invalid JSON payload: {err}")),
                    )
                    .to_json_string(),
                );
            }
        };

        if env.jsonrpc != "2.0" {
            let id = env.id?;
            return Some(
                RpcResponse::err(
                    id,
                    RpcError::new(ERR_INVALID_REQUEST, "invalid JSON-RPC version"),
                )
                .to_json_string(),
            );
        }

        // Reverse-RPC response from host (`result` or `error` without `method`).
        if env.method.is_none() && (env.result.is_some() || env.error.is_some()) {
            if let Some(id_val) = env.id
                && let Some(key) = rpc_id_key(&id_val)
                && let Some(tx) = self.state.pending_reverse_calls.lock().await.remove(&key)
            {
                let outcome = match env.error {
                    Some(rpc_err) => Err(rpc_err),
                    None => Ok(env.result.unwrap_or(Value::Null)),
                };
                let _ = tx.send(outcome);
            }
            return None;
        }

        // Notifications without `id` never produce a JSON-RPC response frame.
        // `host.event` notifications emitted by the parent host shell (e.g. `terminal.output`,
        // `terminal.exit`, `browser.agent_open_tab`) fan out strictly to attached remote peers
        // without echoing back into the host's own primary sink.
        if env.id.is_none()
            && env.method.as_deref() == Some("host.event")
            && let Some(ev_method) = env.params.get("method").and_then(Value::as_str)
        {
            let ev_params = env.params.get("params").cloned().unwrap_or(Value::Null);
            let notif = serde_json::json!({
                "jsonrpc": "2.0",
                "method": ev_method,
                "params": ev_params,
            })
            .to_string();
            self.state.broadcast_sink.send_to_remotes_only(&notif).await;
            return None;
        }
        let id = env.id?;

        let method = match env.method {
            Some(m) if !m.trim().is_empty() => m,
            _ => {
                return Some(
                    RpcResponse::err(
                        id,
                        RpcError::new(ERR_INVALID_REQUEST, "invalid JSON-RPC 2.0 request"),
                    )
                    .to_json_string(),
                );
            }
        };

        if allow_remote_proxy
            && self
                .state
                .remote_client
                .should_proxy_to_remote(&method, &env.params)
                .await
        {
            return Some(
                match self.state.remote_client.forward_rpc(raw).await {
                    Ok(reply) => reply,
                    Err(err) => RpcResponse::err(id, err).to_json_string(),
                },
            );
        }

        let response = match handlers::dispatch_method(&self.state, &method, env.params).await {
            Ok(result) => RpcResponse::ok(id, result),
            Err(error) => RpcResponse::err(id, error),
        };
        Some(response.to_json_string())
    }
}

const DRIVE_WATCHER_DEBOUNCE: std::time::Duration = std::time::Duration::from_millis(750);
const DRIVE_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_secs(30);

async fn run_background_drive_sync_once(state: &BridgeState) {
    if let Ok(Some(result)) = state.drive_sync.sync_if_enabled().await
        && (result.downloaded > 0 || result.deleted > 0 || result.conflicts > 0)
        && let Some(sink) = state.sink()
    {
        let _ = crate::host::event_pump::emit_drive_sync_storage_changed(sink.as_ref()).await;
    }
}

/// Spawns the real-time + periodic background Google Drive `appDataFolder` sync loop.
///
/// - Reacts immediately (with a `750ms` coalescing debounce) whenever the local `notify`
///   watcher (`OperonWatcher`) detects edits under `~/.operon/`.
/// - Polls Drive `appDataFolder` every `30s` to pull changes uploaded by other devices,
///   emitting `storage.changed` so open sidebars and sessions refresh automatically.
#[must_use]
pub fn spawn_periodic_drive_sync(state: Arc<BridgeState>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        // Initial boot sync after brief delay so startup remains instant.
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        run_background_drive_sync_once(&state).await;

        let mut interval = tokio::time::interval(DRIVE_POLL_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        interval.tick().await;

        let wake = state.drive_sync_wake_notify().clone();
        loop {
            tokio::select! {
                () = wake.notified() => {
                    // Coalesce rapid local writes (e.g. session create + index.json update).
                    let debounce = tokio::time::sleep(DRIVE_WATCHER_DEBOUNCE);
                    tokio::pin!(debounce);
                    loop {
                        tokio::select! {
                            () = &mut debounce => break,
                            () = wake.notified() => {
                                debounce.as_mut().reset(tokio::time::Instant::now() + DRIVE_WATCHER_DEBOUNCE);
                            }
                        }
                    }
                    run_background_drive_sync_once(&state).await;
                }
                _ = interval.tick() => {
                    run_background_drive_sync_once(&state).await;
                }
            }
        }
    })
}

/// Converts an `OperonError` into a string message when initializing bridge state.
#[must_use]
pub fn format_init_error(err: &OperonError) -> String {
    err.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use ulid::Ulid;

    struct TempRoot(PathBuf);
    impl TempRoot {
        fn new(label: &str) -> Self {
            Self(std::env::temp_dir().join(format!("operon-bridge-{label}-{}", Ulid::new())))
        }
    }
    impl Drop for TempRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[tokio::test]
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    async fn viewer_routes_only_access_the_named_sessions_project() {
        let tmp = TempRoot::new("viewer");
        let router = RpcRouter::with_paths(OperonPaths::from_root(&tmp.0)).unwrap();
        let workspace = tmp.0.join("project");
        fs::create_dir_all(&workspace).unwrap();
        fs::write(workspace.join("file.txt"), "current file").unwrap();
        fs::write(tmp.0.join("outside.txt"), "outside").unwrap();

        // Exercise the real JSON transport so a handler rename or accidentally
        // exposed remote namespace fails here, before reaching a webview.
        async fn call(router: &RpcRouter, method: &str, params: Value) -> Value {
            let request = serde_json::json!({
                "jsonrpc":"2.0", "id":1, "method":method, "params":params
            });
            let frame = router.handle_json_str(&request.to_string()).await.unwrap();
            serde_json::from_str(&frame).unwrap()
        }
        let created = call(
            &router,
            "session.create",
            serde_json::json!({"mode": "work", "workspace_dir": workspace}),
        )
        .await;
        let id = created["result"]["session"]["id"].as_str().unwrap();
        let params = |path: &str| serde_json::json!({"session_id": id, "path": path, "workspace_dir": tmp.0});
        let tree = call(&router, "viewer.list_directory", params("")).await;
        assert_eq!(tree["result"]["entries"][0]["path"], "file.txt");
        let file = call(&router, "viewer.read_file", params("file.txt")).await;
        assert_eq!(file["result"]["text"], "current file");
        let denied = call(&router, "viewer.read_file", params("../outside.txt")).await;
        assert_eq!(denied["error"]["code"], -32001);
        let save = |path: &str, text: &str| {
            serde_json::json!({
                "session_id": id, "path": path, "text": text, "revision": file["result"]["revision"]
            })
        };
        let saved = call(&router, "viewer.save_file", save("file.txt", "saved\r\n")).await;
        assert!(saved["result"]["revision"].is_string());
        let stale = call(&router, "viewer.save_file", save("file.txt", "stale")).await;
        assert!(stale["error"].is_object());
        let escaped = call(
            &router,
            "viewer.save_file",
            save("../outside.txt", "escaped"),
        )
        .await;
        assert_eq!(escaped["error"]["code"], -32001);
        assert_eq!(
            fs::read_to_string(workspace.join("file.txt")).unwrap(),
            "saved\r\n"
        );
        assert_eq!(
            fs::read_to_string(tmp.0.join("outside.txt")).unwrap(),
            "outside"
        );
        let missing = call(&router, "viewer.agent_diff", params("file.txt")).await;
        assert!(missing["result"]["notice"].is_string());
        let attachment = call(
            &router,
            "viewer.media",
            serde_json::json!({"session_id": id, "media_id": "med_other"}),
        )
        .await;
        assert!(attachment["error"].is_object());
        for method in [
            "viewer.list_directory",
            "viewer.read_file",
            "viewer.save_file",
            "viewer.git_changes",
            "viewer.git_diff",
            "viewer.git_commit",
            "viewer.agent_changes",
            "viewer.agent_diff",
            "viewer.media",
        ] {
            assert!(crate::remote::host::is_allowed_remote_method(method));
        }
        for blocked in [
            "window.close",
            "window.exit",
            "updater.restart",
            "shell.open_settings",
            "shell.pick_directory",
        ] {
            assert!(!crate::remote::host::is_allowed_remote_method(blocked));
        }
    }

    #[tokio::test]
    async fn router_validates_envelope_and_returns_method_not_found() {
        let tmp = TempRoot::new("notfound");
        let router = RpcRouter::with_paths(OperonPaths::from_root(&tmp.0)).expect("router");
        let reply = router
            .handle_json_str(r#"{"jsonrpc":"2.0","id":1,"method":"test.ping","params":{}}"#)
            .await
            .expect("response expected");
        let parsed: Value = serde_json::from_str(&reply).expect("valid json");
        assert_eq!(parsed["jsonrpc"], "2.0");
        assert_eq!(parsed["id"], 1);
        assert_eq!(parsed["error"]["code"], -32601);
    }

    #[tokio::test]
    async fn router_rejects_malformed_json_and_ignores_notifications() {
        let tmp = TempRoot::new("malformed");
        let router = RpcRouter::with_paths(OperonPaths::from_root(&tmp.0)).expect("router");
        let err_reply = router
            .handle_json_str("{bad")
            .await
            .expect("error expected");
        let parsed: Value = serde_json::from_str(&err_reply).expect("valid json");
        assert_eq!(parsed["error"]["code"], -32700);

        assert!(
            router
                .handle_json_str(r#"{"jsonrpc":"2.0","method":"notify.only"}"#)
                .await
                .is_none()
        );
    }

    #[tokio::test]
    async fn router_handles_system_settings_memory_and_provider_list() {
        let tmp = TempRoot::new("settings");
        let router = RpcRouter::with_paths(OperonPaths::from_root(&tmp.0)).expect("router");

        let ping: Value = serde_json::from_str(
            &router
                .handle_json_str(r#"{"jsonrpc":"2.0","id":1,"method":"system.ping","params":{}}"#)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(ping["result"]["ok"], true);

        let info: Value = serde_json::from_str(
            &router
                .handle_json_str(r#"{"jsonrpc":"2.0","id":2,"method":"system.info","params":{}}"#)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            info["result"]["capabilities"]["has_shell"],
            !cfg!(any(target_os = "android", target_os = "ios"))
        );

        let settings: Value = serde_json::from_str(
            &router
                .handle_json_str(r#"{"jsonrpc":"2.0","id":3,"method":"settings.get","params":{}}"#)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(settings["result"]["app"]["version"], 1);
        assert_eq!(
            settings["result"]["permissions"]["allowed_directories"][0],
            "~/.operon/workspace"
        );

        let mem_del: Value = serde_json::from_str(
            &router
                .handle_json_str(
                    r#"{"jsonrpc":"2.0","id":4,"method":"settings.memory_delete","params":{"filename":"SOUL.md"}}"#,
                )
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(mem_del["error"]["code"], -32001);

        let providers: Value = serde_json::from_str(
            &router
                .handle_json_str(r#"{"jsonrpc":"2.0","id":5,"method":"provider.list","params":{}}"#)
                .await
                .unwrap(),
        )
        .unwrap();
        let prov_list = providers["result"]["providers"].as_array().unwrap();
        assert_eq!(prov_list.len(), 13);
        assert!(
            prov_list.iter().all(|p| {
                p["configured"] == false && p["models"].as_array().unwrap().is_empty()
            })
        );

        let voice_stop: Value = serde_json::from_str(
            &router
                .handle_json_str(r#"{"jsonrpc":"2.0","id":6,"method":"voice.stop","params":{}}"#)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(voice_stop["result"]["stopped"], false);
    }

    #[tokio::test]
    async fn router_drives_session_create_send_stream_feedback_fork_rollback_and_delete() {
        use crate::transport::LineSink;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let tmp = TempRoot::new("session-e2e");
        let router = RpcRouter::with_paths(OperonPaths::from_root(&tmp.0)).expect("router");
        let (writer, mut reader) = tokio::io::duplex(64 * 1024);
        let sink: Arc<dyn RpcSink> = Arc::new(LineSink::new(writer));
        router.set_sink(sink);

        // Start a mock OpenAI-compatible HTTP/SSE server (`GET /models/*` -> 404 fallback, `POST /chat/completions` -> SSE).
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut raw = Vec::new();
                    let mut buf = [0_u8; 4096];
                    let mut header_end = None;
                    let mut content_len = 0_usize;

                    loop {
                        let n = sock.read(&mut buf).await.unwrap_or(0);
                        if n == 0 {
                            break;
                        }
                        raw.extend_from_slice(&buf[..n]);
                        if header_end.is_none()
                            && let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n")
                        {
                            let hend = pos + 4;
                            header_end = Some(hend);
                            let head_str = String::from_utf8_lossy(&raw[..hend]);
                            for line in head_str.lines() {
                                if let Some((k, v)) = line.split_once(':')
                                    && k.trim().eq_ignore_ascii_case("content-length")
                                {
                                    content_len = v.trim().parse().unwrap_or(0);
                                }
                            }
                        }
                        if let Some(hend) = header_end
                            && raw.len() >= hend + content_len
                        {
                            break;
                        }
                    }

                    let req_head = String::from_utf8_lossy(&raw);
                    if req_head.starts_with("GET ") {
                        let _ = sock
                            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}")
                            .await;
                        return;
                    }
                    let body = concat!(
                        "data: {\"choices\":[{\"delta\":{\"content\":\"Bridge reply\"}}]}\n\n",
                        "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":250,\"completion_tokens\":8}}\n\n",
                        "data: [DONE]\n\n"
                    );
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });

        // Configure OpenAI provider in profile.json via settings.save_profile.
        let settings: Value = serde_json::from_str(
            &router
                .handle_json_str(r#"{"jsonrpc":"2.0","id":1,"method":"settings.get","params":{}}"#)
                .await
                .unwrap(),
        )
        .unwrap();
        let mut profile = settings["result"]["profile_redacted"].clone();
        profile["providers"]["openai"]["api_key"] = serde_json::json!("sk-bridge-test");
        profile["providers"]["openai"]["base_url"] = serde_json::json!(format!("http://{addr}/v1"));
        profile["providers"]["openai"]["enabled"] = serde_json::json!(true);
        profile["defaults"]["work_provider"] = serde_json::json!("openai");
        profile["defaults"]["work_model"] = serde_json::json!("gpt-4o");

        let save_req = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "settings.save_profile",
            "params": { "profile": profile }
        });
        let _ = router.handle_json_str(&save_req.to_string()).await.unwrap();

        // Create session.
        let create_resp: Value = serde_json::from_str(
            &router
                .handle_json_str(
                    r#"{"jsonrpc":"2.0","id":3,"method":"session.create","params":{"mode":"work","host":"vscode"}}"#,
                )
                .await
                .unwrap(),
        )
        .unwrap();
        let session_id = create_resp["result"]["session"]["id"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(session_id.starts_with("wrk_"));

        // Send turn & verify `{ accepted: true }`.
        let send_req = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "session.send",
            "params": {
                "session_id": session_id,
                "text": "Hello bridge",
                "attachments": [
                    {"filename":"keep.txt","mime_type":"text/plain","size_bytes":4,"data_base64":"a2VlcA=="},
                    {"filename":"discard.txt","mime_type":"text/plain","size_bytes":4,"data_base64":"ZHJvcA=="}
                ],
                "provider": "openai",
                "model": "gpt-4o"
            }
        });
        let send_resp: Value =
            serde_json::from_str(&router.handle_json_str(&send_req.to_string()).await.unwrap())
                .unwrap();
        assert_eq!(send_resp["result"]["accepted"], true);

        // Read streamed `session.event` frames until `Done`.
        let mut stream_buf = Vec::new();
        let mut tmp_chunk = [0_u8; 4096];
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            assert!(
                !remaining.is_zero(),
                "timed out waiting for Done notification"
            );
            let n = tokio::time::timeout(remaining, reader.read(&mut tmp_chunk))
                .await
                .unwrap()
                .unwrap();
            if n == 0 {
                break;
            }
            stream_buf.extend_from_slice(&tmp_chunk[..n]);
            let s = String::from_utf8_lossy(&stream_buf);
            if s.contains(r#""type":"Done""#) {
                break;
            }
        }
        let streamed_text = String::from_utf8(stream_buf).unwrap();
        assert!(streamed_text.contains(r#""method":"session.event""#));
        assert!(streamed_text.contains(r#""Bridge reply""#));

        // Load bundle via `session.get`, test `session.feedback`, `session.fork`, `session.rollback`, `session.delete`.
        let get_resp: Value = serde_json::from_str(
            &router
                .handle_json_str(
                    &serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": 5,
                        "method": "session.get",
                        "params": { "session_id": session_id }
                    })
                    .to_string(),
                )
                .await
                .unwrap(),
        )
        .unwrap();
        let msgs = get_resp["result"]["session"]["messages"]
            .as_array()
            .unwrap();
        assert_eq!(msgs.len(), 3);
        let asst_id = msgs[2]["id"].as_str().unwrap();

        let fb_resp: Value = serde_json::from_str(
            &router
                .handle_json_str(
                    &serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": 6,
                        "method": "session.feedback",
                        "params": { "session_id": session_id, "message_id": asst_id, "feedback": "like" }
                    })
                    .to_string(),
                )
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(fb_resp["result"]["feedback"], "like");

        let fork_resp: Value = serde_json::from_str(
            &router
                .handle_json_str(
                    &serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": 7,
                        "method": "session.fork",
                        "params": { "session_id": session_id, "message_id": asst_id }
                    })
                    .to_string(),
                )
                .await
                .unwrap(),
        )
        .unwrap();
        let forked_id = fork_resp["result"]["session"]["id"].as_str().unwrap();
        assert!(
            fork_resp["result"]["session"]["title"]
                .as_str()
                .unwrap()
                .ends_with("(Fork)")
        );

        // Exercise the actual bridge and disk sidecars. An invalid retention
        // request must leave the old prompt and both original files available.
        let call = async |method: &str, params: Value| -> Value {
            let request =
                serde_json::json!({"jsonrpc":"2.0","id":10,"method":method,"params":params});
            serde_json::from_str(&router.handle_json_str(&request.to_string()).await.unwrap())
                .unwrap()
        };
        let wait_idle = async || {
            tokio::time::timeout(std::time::Duration::from_secs(10), async {
                while router
                    .state()
                    .active_sessions
                    .read()
                    .await
                    .contains_key(&session_id)
                {
                    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                }
            })
            .await
            .expect("turn did not finish");
        };
        let prompt_id = msgs[1]["id"].as_str().unwrap();
        let kept = msgs[1]["content"][1]["media_id"].as_str().unwrap();
        let discarded = msgs[1]["content"][2]["media_id"].as_str().unwrap();
        let media_params =
            |media_id: &str| serde_json::json!({"session_id":session_id,"media_id":media_id});
        let edit = |retained: &str| {
            serde_json::json!({
                "session_id":session_id,
                "text":"Edited prompt",
                "edit":{"message_id":prompt_id,"retained_media_ids":[retained]},
                "attachments":[{"filename":"new.txt","mime_type":"text/plain","size_bytes":3,"data_base64":"bmV3"}]
            })
        };

        wait_idle().await;
        assert_eq!(
            call("session.send", edit("med_unknown")).await["result"]["accepted"],
            true
        );
        wait_idle().await;
        let before_edit = call("session.get", serde_json::json!({"session_id":session_id})).await;
        assert_eq!(
            before_edit["result"]["session"]["messages"][1]["id"],
            prompt_id
        );
        assert_eq!(
            call("session.media_read", media_params(discarded)).await["result"]["data_base64"],
            "ZHJvcA=="
        );

        assert_eq!(
            call("session.send", edit(kept)).await["result"]["accepted"],
            true
        );
        wait_idle().await;
        let edited = call("session.get", serde_json::json!({"session_id":session_id})).await;
        let prompt = &edited["result"]["session"]["messages"][1];
        let replacement_id = prompt["id"].as_str().unwrap();
        assert_ne!(replacement_id, prompt_id);
        assert_eq!(prompt["content"][1]["media_id"], kept);
        assert_eq!(prompt["content"][2]["filename"], "new.txt");
        assert_eq!(
            call("session.media_read", media_params(kept)).await["result"]["data_base64"],
            "a2VlcA=="
        );
        assert!(call("session.media_read", media_params(discarded)).await["error"].is_object());
        assert_eq!(
            call("session.media_delete", media_params(kept)).await["result"]["ok"],
            true
        );
        assert_eq!(
            call("session.media_delete", media_params(kept)).await["result"]["ok"],
            true
        );
        assert!(call("session.media_read", media_params(kept)).await["error"].is_object());
        assert_eq!(
            call(
                "session.media_read",
                serde_json::json!({"session_id":forked_id,"media_id":kept})
            )
            .await["result"]["data_base64"],
            "a2VlcA=="
        );

        let rb_resp: Value = serde_json::from_str(
            &router
                .handle_json_str(
                    &serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": 8,
                        "method": "session.rollback",
                        "params": { "session_id": session_id, "message_id": replacement_id, "inclusive": false }
                    })
                    .to_string(),
                )
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            rb_resp["result"]["session"]["messages"]
                .as_array()
                .unwrap()
                .len(),
            0
        );

        let del_resp: Value = serde_json::from_str(
            &router
                .handle_json_str(
                    &serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": 9,
                        "method": "session.delete",
                        "params": { "session_id": forked_id }
                    })
                    .to_string(),
                )
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(del_resp["result"]["ok"], true);
    }

    #[tokio::test]
    async fn router_drives_research_session_ask_question_and_ask_respond() {
        use crate::transport::LineSink;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let tmp = TempRoot::new("research-ask");
        let router = RpcRouter::with_paths(OperonPaths::from_root(&tmp.0)).expect("router");
        let (writer, mut reader) = tokio::io::duplex(64 * 1024);
        let sink: Arc<dyn RpcSink> = Arc::new(LineSink::new(writer));
        router.set_sink(sink);

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let turn_seq = Arc::new(AtomicUsize::new(0));
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let seq = Arc::clone(&turn_seq);
                tokio::spawn(async move {
                    let mut raw = Vec::new();
                    let mut tmp = [0_u8; 4096];
                    let mut header_end = None;
                    let mut content_len = 0_usize;

                    loop {
                        let n = sock.read(&mut tmp).await.unwrap_or(0);
                        if n == 0 {
                            break;
                        }
                        raw.extend_from_slice(&tmp[..n]);
                        if header_end.is_none()
                            && let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n")
                        {
                            let hend = pos + 4;
                            header_end = Some(hend);
                            let head_str = String::from_utf8_lossy(&raw[..hend]);
                            for line in head_str.lines() {
                                if let Some((k, v)) = line.split_once(':')
                                    && k.trim().eq_ignore_ascii_case("content-length")
                                {
                                    content_len = v.trim().parse().unwrap_or(0);
                                }
                            }
                        }
                        if let Some(hend) = header_end
                            && raw.len() >= hend + content_len
                        {
                            break;
                        }
                    }

                    let req_head = String::from_utf8_lossy(&raw);
                    if req_head.starts_with("GET ") {
                        let _ = sock
                            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}")
                            .await;
                        return;
                    }
                    let idx = seq.fetch_add(1, Ordering::SeqCst);
                    let body = if idx == 0 {
                        concat!(
                            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_ask_bridge\",\"type\":\"function\",\"function\":{\"name\":\"ask_question\",\"arguments\":\"{\\\"question\\\":\\\"Which scope?\\\",\\\"options\\\":[\\\"Summary\\\",\\\"Deep\\\"]}\"}}]}}]}\n\n",
                            "data: [DONE]\n\n"
                        )
                    } else {
                        concat!(
                            "data: {\"choices\":[{\"delta\":{\"content\":\"Deep dive complete.\"}}]}\n\n",
                            "data: [DONE]\n\n"
                        )
                    };
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });

        let settings: Value = serde_json::from_str(
            &router
                .handle_json_str(r#"{"jsonrpc":"2.0","id":1,"method":"settings.get","params":{}}"#)
                .await
                .unwrap(),
        )
        .unwrap();
        let mut profile = settings["result"]["profile_redacted"].clone();
        profile["providers"]["openai"]["api_key"] = serde_json::json!("sk-research-test");
        profile["providers"]["openai"]["base_url"] = serde_json::json!(format!("http://{addr}/v1"));
        profile["providers"]["openai"]["enabled"] = serde_json::json!(true);
        profile["defaults"]["research_provider"] = serde_json::json!("openai");
        profile["defaults"]["research_model"] = serde_json::json!("gpt-4o");

        let _ = router
            .handle_json_str(
                &serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "settings.save_profile",
                    "params": { "profile": profile }
                })
                .to_string(),
            )
            .await
            .unwrap();

        let create_resp: Value = serde_json::from_str(
            &router
                .handle_json_str(
                    r#"{"jsonrpc":"2.0","id":3,"method":"session.create","params":{"mode":"research","host":"mobile"}}"#,
                )
                .await
                .unwrap(),
        )
        .unwrap();
        let session_id = create_resp["result"]["session"]["id"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(session_id.starts_with("res_"));

        let send_resp: Value = serde_json::from_str(
            &router
                .handle_json_str(
                    &serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": 4,
                        "method": "session.send",
                        "params": {
                            "session_id": session_id,
                            "text": "Research Operon IPC",
                            "provider": "openai",
                            "model": "gpt-4o"
                        }
                    })
                    .to_string(),
                )
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(send_resp["result"]["accepted"], true);

        // Read notifications until `AskQuestion`, respond via `ask.respond`, then wait for `Done`.
        let mut line_buf = String::new();
        let mut tmp_chunk = [0_u8; 4096];
        let mut answered_ask = false;
        let mut saw_done = false;
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);

        while !saw_done {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            assert!(
                !remaining.is_zero(),
                "timed out waiting for AskQuestion/Done"
            );
            let n = tokio::time::timeout(remaining, reader.read(&mut tmp_chunk))
                .await
                .unwrap()
                .unwrap();
            assert!(n > 0, "stream closed unexpectedly");
            line_buf.push_str(&String::from_utf8_lossy(&tmp_chunk[..n]));

            while let Some(pos) = line_buf.find('\n') {
                let line = line_buf[..pos].trim().to_string();
                line_buf.drain(..=pos);
                if line.is_empty() {
                    continue;
                }
                let notif: Value = serde_json::from_str(&line).unwrap();
                let ev = &notif["params"]["event"];
                if ev["type"] == "AskQuestion" && !answered_ask {
                    answered_ask = true;
                    let req_id = ev["request_id"].as_str().unwrap().to_string();
                    let ask_reply: Value = serde_json::from_str(
                        &router
                            .handle_json_str(
                                &serde_json::json!({
                                    "jsonrpc": "2.0",
                                    "id": 5,
                                    "method": "ask.respond",
                                    "params": {
                                        "session_id": session_id,
                                        "request_id": req_id,
                                        "answer": "Deep"
                                    }
                                })
                                .to_string(),
                            )
                            .await
                            .unwrap(),
                    )
                    .unwrap();
                    assert_eq!(ask_reply["result"]["ok"], true);
                } else if ev["type"] == "Done" {
                    saw_done = true;
                }
            }
        }

        assert!(answered_ask);
        let get_resp: Value = serde_json::from_str(
            &router
                .handle_json_str(
                    &serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": 6,
                        "method": "session.get",
                        "params": { "session_id": session_id }
                    })
                    .to_string(),
                )
                .await
                .unwrap(),
        )
        .unwrap();
        let msgs = get_resp["result"]["session"]["messages"]
            .as_array()
            .unwrap();
        assert_eq!(msgs.len(), 5); // ts + user + asst(ask) + tool(answer) + asst(final)
    }

    #[tokio::test]
    async fn router_drives_work_session_oob_and_approval_respond() {
        use crate::transport::LineSink;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let tmp = TempRoot::new("work-approval");
        let ext_dir = tmp.0.join("ext_proj");
        fs::create_dir_all(&ext_dir).unwrap();
        fs::write(ext_dir.join("hello.txt"), "hello world\n").unwrap();

        let router = RpcRouter::with_paths(OperonPaths::from_root(tmp.0.join("dot-operon")))
            .expect("router");
        let (writer, mut reader) = tokio::io::duplex(64 * 1024);
        let sink: Arc<dyn RpcSink> = Arc::new(LineSink::new(writer));
        router.set_sink(sink);

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let turn_seq = Arc::new(AtomicUsize::new(0));
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let seq = Arc::clone(&turn_seq);
                tokio::spawn(async move {
                    let mut raw = Vec::new();
                    let mut buf = [0_u8; 4096];
                    let mut header_end = None;
                    let mut content_len = 0_usize;

                    loop {
                        let n = sock.read(&mut buf).await.unwrap_or(0);
                        if n == 0 {
                            break;
                        }
                        raw.extend_from_slice(&buf[..n]);
                        if header_end.is_none()
                            && let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n")
                        {
                            let hend = pos + 4;
                            header_end = Some(hend);
                            let head_str = String::from_utf8_lossy(&raw[..hend]);
                            for line in head_str.lines() {
                                if let Some((k, v)) = line.split_once(':')
                                    && k.trim().eq_ignore_ascii_case("content-length")
                                {
                                    content_len = v.trim().parse().unwrap_or(0);
                                }
                            }
                        }
                        if let Some(hend) = header_end
                            && raw.len() >= hend + content_len
                        {
                            break;
                        }
                    }

                    let req_head = String::from_utf8_lossy(&raw);
                    if req_head.starts_with("GET ") {
                        let _ = sock
                            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}")
                            .await;
                        return;
                    }
                    let idx = seq.fetch_add(1, Ordering::SeqCst);
                    let body = if idx == 0 {
                        concat!(
                            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_rf_bridge\",\"type\":\"function\",\"function\":{\"name\":\"read_file\",\"arguments\":\"{\\\"path\\\":\\\"hello.txt\\\"}\"}}]}}]}\n\n",
                            "data: [DONE]\n\n"
                        )
                    } else {
                        concat!(
                            "data: {\"choices\":[{\"delta\":{\"content\":\"Read hello.txt cleanly.\"}}]}\n\n",
                            "data: [DONE]\n\n"
                        )
                    };
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });

        let settings: Value = serde_json::from_str(
            &router
                .handle_json_str(r#"{"jsonrpc":"2.0","id":1,"method":"settings.get","params":{}}"#)
                .await
                .unwrap(),
        )
        .unwrap();
        let mut profile = settings["result"]["profile_redacted"].clone();
        profile["providers"]["openai"]["api_key"] = serde_json::json!("sk-work-bridge");
        profile["providers"]["openai"]["base_url"] = serde_json::json!(format!("http://{addr}/v1"));
        profile["providers"]["openai"]["enabled"] = serde_json::json!(true);
        profile["defaults"]["work_provider"] = serde_json::json!("openai");
        profile["defaults"]["work_model"] = serde_json::json!("gpt-4o");

        let _ = router
            .handle_json_str(
                &serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "settings.save_profile",
                    "params": { "profile": profile }
                })
                .to_string(),
            )
            .await
            .unwrap();

        let create_resp: Value = serde_json::from_str(
            &router
                .handle_json_str(
                    &serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": 3,
                        "method": "session.create",
                        "params": {
                            "mode": "work",
                            "host": "desktop",
                            "workspace_dir": ext_dir.to_string_lossy()
                        }
                    })
                    .to_string(),
                )
                .await
                .unwrap(),
        )
        .unwrap();
        let session_id = create_resp["result"]["session"]["id"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(session_id.starts_with("wrk_"));

        let send_resp: Value = serde_json::from_str(
            &router
                .handle_json_str(
                    &serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": 4,
                        "method": "session.send",
                        "params": {
                            "session_id": session_id,
                            "text": "Read hello.txt",
                            "provider": "openai",
                            "model": "gpt-4o",
                            "auto_approve": false
                        }
                    })
                    .to_string(),
                )
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(send_resp["result"]["accepted"], true);

        let mut line_buf = String::new();
        let mut tmp_chunk = [0_u8; 4096];
        let mut handled_oob = false;
        let mut handled_ask_perm = false;
        let mut saw_done = false;
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);

        while !saw_done {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            assert!(!remaining.is_zero(), "timed out waiting for approval/Done");
            let n = tokio::time::timeout(remaining, reader.read(&mut tmp_chunk))
                .await
                .unwrap()
                .unwrap();
            assert!(n > 0);
            line_buf.push_str(&String::from_utf8_lossy(&tmp_chunk[..n]));

            while let Some(pos) = line_buf.find('\n') {
                let line = line_buf[..pos].trim().to_string();
                line_buf.drain(..=pos);
                if line.is_empty() {
                    continue;
                }
                let notif: Value = serde_json::from_str(&line).unwrap();
                let ev = &notif["params"]["event"];
                if ev["type"] == "OutOfBoundsDirPrompt" && !handled_oob {
                    handled_oob = true;
                    let req_id = ev["request_id"].as_str().unwrap().to_string();
                    let reply: Value = serde_json::from_str(
                        &router
                            .handle_json_str(
                                &serde_json::json!({
                                    "jsonrpc": "2.0",
                                    "id": 5,
                                    "method": "approval.respond",
                                    "params": {
                                        "session_id": session_id,
                                        "request_id": req_id,
                                        "decision": "allow_and_add"
                                    }
                                })
                                .to_string(),
                            )
                            .await
                            .unwrap(),
                    )
                    .unwrap();
                    assert_eq!(reply["result"]["ok"], true);
                } else if ev["type"] == "ApprovalRequired" && !handled_ask_perm {
                    handled_ask_perm = true;
                    let req_id = ev["request_id"].as_str().unwrap().to_string();
                    let reply: Value = serde_json::from_str(
                        &router
                            .handle_json_str(
                                &serde_json::json!({
                                    "jsonrpc": "2.0",
                                    "id": 6,
                                    "method": "approval.respond",
                                    "params": {
                                        "session_id": session_id,
                                        "request_id": req_id,
                                        "decision": "allow"
                                    }
                                })
                                .to_string(),
                            )
                            .await
                            .unwrap(),
                    )
                    .unwrap();
                    assert_eq!(reply["result"]["ok"], true);
                } else if ev["type"] == "Done" {
                    saw_done = true;
                }
            }
        }

        assert!(handled_oob);
        assert!(handled_ask_perm);
    }

    #[tokio::test]
    async fn router_drives_chrome_reverse_rpc_browser_snapshot_and_fill() {
        use crate::transport::LineSink;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let tmp = TempRoot::new("chrome-rev-rpc");
        let router = RpcRouter::with_paths(OperonPaths::from_root(tmp.0.join("dot-operon")))
            .expect("router");
        let (writer, mut reader) = tokio::io::duplex(64 * 1024);
        let sink: Arc<dyn RpcSink> = Arc::new(LineSink::new(writer));
        router.set_sink(sink);

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let turn_seq = Arc::new(AtomicUsize::new(0));
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let seq = Arc::clone(&turn_seq);
                tokio::spawn(async move {
                    let mut raw = Vec::new();
                    let mut buf = [0_u8; 4096];
                    let mut header_end = None;
                    let mut content_len = 0_usize;
                    loop {
                        let n = sock.read(&mut buf).await.unwrap_or(0);
                        if n == 0 {
                            break;
                        }
                        raw.extend_from_slice(&buf[..n]);
                        if header_end.is_none()
                            && let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n")
                        {
                            let hend = pos + 4;
                            header_end = Some(hend);
                            for line in String::from_utf8_lossy(&raw[..hend]).lines() {
                                if let Some((k, v)) = line.split_once(':')
                                    && k.trim().eq_ignore_ascii_case("content-length")
                                {
                                    content_len = v.trim().parse().unwrap_or(0);
                                }
                            }
                        }
                        if let Some(hend) = header_end
                            && raw.len() >= hend + content_len
                        {
                            break;
                        }
                    }
                    let req_head = String::from_utf8_lossy(&raw);
                    if req_head.starts_with("GET ") {
                        let _ = sock
                            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}")
                            .await;
                        return;
                    }
                    let idx = seq.fetch_add(1, Ordering::SeqCst);
                    let body = if idx == 0 {
                        concat!(
                            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_snap\",\"type\":\"function\",\"function\":{\"name\":\"browser_snapshot\",\"arguments\":\"{}\"}}]}}]}\n\n",
                            "data: [DONE]\n\n"
                        )
                    } else {
                        concat!(
                            "data: {\"choices\":[{\"delta\":{\"content\":\"Inspected active Chrome tab cleanly.\"}}]}\n\n",
                            "data: [DONE]\n\n"
                        )
                    };
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });

        let settings: Value = serde_json::from_str(
            &router
                .handle_json_str(r#"{"jsonrpc":"2.0","id":1,"method":"settings.get","params":{}}"#)
                .await
                .unwrap(),
        )
        .unwrap();
        let mut profile = settings["result"]["profile_redacted"].clone();
        profile["providers"]["openai"]["api_key"] = serde_json::json!("sk-chrome-test");
        profile["providers"]["openai"]["base_url"] = serde_json::json!(format!("http://{addr}/v1"));
        profile["providers"]["openai"]["enabled"] = serde_json::json!(true);
        profile["defaults"]["work_provider"] = serde_json::json!("openai");
        profile["defaults"]["work_model"] = serde_json::json!("gpt-4o");

        let _ = router
            .handle_json_str(
                &serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "settings.save_profile",
                    "params": { "profile": profile }
                })
                .to_string(),
            )
            .await
            .unwrap();

        let create_resp: Value = serde_json::from_str(
            &router
                .handle_json_str(
                    r#"{"jsonrpc":"2.0","id":3,"method":"session.create","params":{"mode":"work","host":"chrome"}}"#,
                )
                .await
                .unwrap(),
        )
        .unwrap();
        let session_id = create_resp["result"]["session"]["id"]
            .as_str()
            .unwrap()
            .to_string();

        let send_resp: Value = serde_json::from_str(
            &router
                .handle_json_str(
                    &serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": 4,
                        "method": "session.send",
                        "params": {
                            "session_id": session_id,
                            "text": "Snapshot active tab",
                            "provider": "openai",
                            "model": "gpt-4o",
                            "auto_approve": true
                        }
                    })
                    .to_string(),
                )
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(send_resp["result"]["accepted"], true);

        let mut line_buf = String::new();
        let mut tmp_chunk = [0_u8; 4096];
        let mut saw_browser_call = false;
        let mut saw_done = false;
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);

        while !saw_done {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            assert!(
                !remaining.is_zero(),
                "timed out waiting for reverse-RPC / Done"
            );
            let n = tokio::time::timeout(remaining, reader.read(&mut tmp_chunk))
                .await
                .unwrap()
                .unwrap();
            assert!(n > 0);
            line_buf.push_str(&String::from_utf8_lossy(&tmp_chunk[..n]));

            while let Some(pos) = line_buf.find('\n') {
                let line = line_buf[..pos].trim().to_string();
                line_buf.drain(..=pos);
                if line.is_empty() {
                    continue;
                }
                let msg: Value = serde_json::from_str(&line).unwrap();
                if msg.get("method").and_then(Value::as_str) == Some("browser.call") {
                    let rev_id = msg["id"].as_str().unwrap().to_string();
                    assert!(rev_id.starts_with("rev_"));
                    let tool = msg["params"]["tool"].as_str().unwrap();
                    let result_payload = if tool == "active_tab_summary" {
                        serde_json::json!({
                            "id": 104,
                            "title": "Chrome Form",
                            "url": "https://example.com/form",
                            "active": true
                        })
                    } else {
                        saw_browser_call = true;
                        assert_eq!(tool, "browser_snapshot");
                        serde_json::json!({
                            "tab_id": 104,
                            "title": "Chrome Form",
                            "url": "https://example.com/form",
                            "elements": [{
                                "ref": "e1",
                                "role": "textbox",
                                "name": "Email",
                                "value": "",
                                "checked": null,
                                "required": true,
                                "disabled": false,
                                "options": []
                            }],
                            "page_text": "Sign up",
                            "truncated": false
                        })
                    };
                    let reply_frame = serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": rev_id,
                        "result": result_payload
                    });
                    assert!(
                        router
                            .handle_json_str(&reply_frame.to_string())
                            .await
                            .is_none()
                    );
                } else if msg.get("method").and_then(Value::as_str) == Some("session.event")
                    && msg["params"]["event"]["type"] == "Done"
                {
                    saw_done = true;
                }
            }
        }

        assert!(saw_browser_call);
        let get_resp: Value = serde_json::from_str(
            &router
                .handle_json_str(
                    &serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": 5,
                        "method": "session.get",
                        "params": { "session_id": session_id }
                    })
                    .to_string(),
                )
                .await
                .unwrap(),
        )
        .unwrap();
        let serialized = serde_json::to_string(&get_resp).unwrap();
        assert!(serialized.contains("Chrome Form"));
        assert!(serialized.contains("[e1] textbox"));
    }

    #[tokio::test]
    async fn storage_event_pump_with_sync_wakes_drive_sync_and_emits_notification() {
        use crate::host::event_pump::spawn_storage_event_pump_with_sync;
        use crate::transport::CallbackSink;
        use operon_rs::events::{StorageChangedEvent, StorageScope};

        let tmp = TempRoot::new("pump-sync");
        let router = RpcRouter::with_paths(OperonPaths::from_root(&tmp.0)).expect("router");
        let frames = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let frames_cap = Arc::clone(&frames);
        let sink: Arc<dyn RpcSink> = Arc::new(CallbackSink::new(move |frame: &str| {
            frames_cap.lock().unwrap().push(frame.to_string());
            Ok(())
        }));

        let (tx, rx) = mpsc::channel(4);
        let pump = spawn_storage_event_pump_with_sync(rx, sink, Arc::clone(router.state()));
        let wake = router.state().drive_sync_wake_notify().clone();
        let waiter = tokio::spawn(async move {
            tokio::time::timeout(std::time::Duration::from_secs(2), wake.notified()).await
        });
        tokio::task::yield_now().await;

        tx.send(StorageChangedEvent {
            paths: vec!["~/.operon/sessions/work/wrk_1/wrk_1.json".to_string()],
            scopes: vec![StorageScope::Session],
        })
        .await
        .unwrap();

        assert!(
            waiter.await.unwrap().is_ok(),
            "local watcher event should immediately wake Drive sync"
        );
        drop(tx);
        let _ = pump.await;
        let emitted = frames.lock().unwrap();
        assert!(
            emitted
                .iter()
                .any(|f| f.contains("\"method\":\"storage.changed\"")),
            "expected storage.changed notification frame on sink"
        );
    }

    #[tokio::test]
    async fn router_allows_workspace_directory_and_auto_allows_vscode_sessions() {
        let tmp = TempRoot::new("ws-allow");
        let router = RpcRouter::with_paths(OperonPaths::from_root(&tmp.0)).expect("router");
        let proj_a = tmp.0.join("proj-a");
        let proj_b = tmp.0.join("proj-b");
        std::fs::create_dir_all(&proj_a).unwrap();
        std::fs::create_dir_all(&proj_b).unwrap();

        let allow_resp: Value = serde_json::from_str(
            &router
                .handle_json_str(
                    &serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": 1,
                        "method": "workspace.allow_directory",
                        "params": { "workspace_dir": proj_a.to_string_lossy() }
                    })
                    .to_string(),
                )
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(allow_resp["result"]["ok"], true);
        let canon_a = operon_rs::policy::canonicalize_with_ancestor(&proj_a)
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert!(
            allow_resp["result"]["allowed_directories"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v.as_str() == Some(canon_a.as_str()))
        );

        let vs_create: Value = serde_json::from_str(
            &router
                .handle_json_str(
                    &serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": 2,
                        "method": "session.create",
                        "params": {
                            "mode": "work",
                            "host": "vscode",
                            "workspace_dir": proj_b.to_string_lossy()
                        }
                    })
                    .to_string(),
                )
                .await
                .unwrap(),
        )
        .unwrap();
        assert!(vs_create["result"]["session"]["id"].as_str().is_some());

        let settings: Value = serde_json::from_str(
            &router
                .handle_json_str(r#"{"jsonrpc":"2.0","id":3,"method":"settings.get","params":{}}"#)
                .await
                .unwrap(),
        )
        .unwrap();
        let canon_b = operon_rs::policy::canonicalize_with_ancestor(&proj_b)
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert!(
            settings["result"]["permissions"]["allowed_directories"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v.as_str() == Some(canon_b.as_str()))
        );
    }
}
