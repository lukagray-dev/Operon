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
pub mod protocol;
pub mod remote;
pub mod transport;

use std::collections::HashMap;
use std::sync::Arc;

use operon_rs::config::{ConfigStore, OperonPaths, OperonWatcher, bootstrap_operon_dir};
use operon_rs::events::{SessionCommand, StorageChangedEvent};
use operon_rs::providers::{ModelCatalogEntry, ProviderHttpClient};
use operon_rs::error::{OperonError, Result as EngineResult};
use serde_json::Value;
use tokio::sync::{Mutex, RwLock, mpsc, oneshot};

use crate::protocol::{
    ERR_INVALID_REQUEST, ERR_PARSE, InboundRpcEnvelope, RpcError, RpcResponse, rpc_id_key,
};

/// Map of pending reverse-RPC calls (`rev_<ULID>`) awaiting host replies.
pub type PendingReverseCalls = Arc<Mutex<HashMap<String, oneshot::Sender<Result<Value, RpcError>>>>>;

/// Shared per-instance state backing [`RpcRouter`] with zero process-global session statics.
#[derive(Debug)]
pub struct BridgeState {
    /// Atomic persistence store over `~/.operon/`.
    pub config: ConfigStore,
    /// Shared HTTP client wrapper inside `operon-rs` for provider discovery/metadata.
    pub provider_http: ProviderHttpClient,
    /// Per-session inbound command channels keyed by `session_id`.
    pub active_sessions: Arc<RwLock<HashMap<String, mpsc::Sender<SessionCommand>>>>,
    /// Pending bridge-initiated reverse-RPC calls (`rev_<ULID>`) awaiting host replies.
    pub pending_reverse_calls: PendingReverseCalls,
    /// In-memory cache of live discovered models per provider ID.
    pub discovered_models_cache: Arc<RwLock<HashMap<String, Vec<ModelCatalogEntry>>>>,
}

impl BridgeState {
    /// Bootstraps `~/.operon/` (or mobile app-private dir) idempotently and initializes `BridgeState`.
    pub fn init(paths: OperonPaths) -> EngineResult<Arc<Self>> {
        bootstrap_operon_dir(&paths)?;
        Ok(Arc::new(Self {
            config: ConfigStore::new(paths),
            provider_http: ProviderHttpClient::new(),
            active_sessions: Arc::new(RwLock::new(HashMap::new())),
            pending_reverse_calls: Arc::new(Mutex::new(HashMap::new())),
            discovered_models_cache: Arc::new(RwLock::new(HashMap::new())),
        }))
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

    /// Starts the debounced `~/.operon/` filesystem watcher over `BridgeState` and pumps
    /// `storage.changed` notifications into `sink`, returning the watcher handle.
    pub fn start_storage_pump(
        &self,
        sink: Arc<dyn crate::transport::RpcSink>,
    ) -> EngineResult<(OperonWatcher, tokio::task::JoinHandle<()>)> {
        let (watcher, rx) = self.state.start_watcher()?;
        let handle = crate::host::event_pump::spawn_storage_event_pump(rx, sink);
        Ok((watcher, handle))
    }

    /// Returns a shared reference to the underlying [`BridgeState`].
    #[must_use]
    pub fn state(&self) -> &Arc<BridgeState> {
        &self.state
    }

    /// Parses and dispatches a raw JSON-RPC 2.0 message asynchronously.
    ///
    /// - Notifications (messages with `method` and no `id`) return `None` per JSON-RPC 2.0.
    /// - Incoming reverse-RPC responses (`result` or `error` with matching `id`, no `method`)
    ///   resolve the pending `oneshot` in `BridgeState.pending_reverse_calls` and return `None`.
    pub async fn handle_json_str(&self, raw: &str) -> Option<String> {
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
                RpcResponse::err(id, RpcError::new(ERR_INVALID_REQUEST, "invalid JSON-RPC version"))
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

        let response = match handlers::dispatch_method(&self.state, &method, env.params).await {
            Ok(result) => RpcResponse::ok(id, result),
            Err(error) => RpcResponse::err(id, error),
        };
        Some(response.to_json_string())
    }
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
        let err_reply = router.handle_json_str("{bad").await.expect("error expected");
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
        assert_eq!(info["result"]["capabilities"]["has_shell"], !cfg!(any(target_os = "android", target_os = "ios")));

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
        assert!(prov_list.iter().all(|p| {
            p["configured"] == false && p["models"].as_array().unwrap().is_empty()
        }));
    }
}
