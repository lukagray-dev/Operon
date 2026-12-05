//! Unified JSON-RPC 2.0 bridge & router for Operon.
//!
//! What this crate does:
//! - Acts as the thin transport and routing layer sitting between the 4 host shells
//!   (Tauri Desktop, Tauri Mobile, VS Code, Chrome) and the `operon-rs` core engine.
//! - Keeps zero direct `~/.operon/` file I/O, LLM wire logic, or global session statics:
//!   per-session `SessionCommand` channels and pending reverse-RPC calls will live
//!   inside `BridgeState` keyed by `session_id` / request `id`.
//!
//! How modules connect:
//! - `protocol` & `transport` -> strict JSON-RPC 2.0 envelopes and the `RpcSink` abstraction.
//! - `handlers` -> thin dot-namespaced RPC adapters (`session.*`, `settings.*`, `provider.*`, `sync.*`, `approval.*`).
//! - `host` -> event streaming (`event_pump`) and reverse-RPC `BrowserHost` bridge (`browser_bridge`).
//! - `remote` -> cross-device WebSocket Remote Control relay client (Mobile) and host (Desktop/VS Code).
//! - `bin/operon` -> headless daemon binary (`--stdio` & Chrome `--native-messaging`).
//!
//! Note: Keeps the synchronous `RpcRouter::handle_json_str` envelope dispatcher wired up
//! across Mobile IPC and the `operon` stdio/native-messaging daemon while full async
//! `operon-rs` handlers and streaming notifications are implemented.

pub mod handlers;
pub mod host;
pub mod protocol;
pub mod remote;
pub mod transport;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Minimal JSON-RPC 2.0 request envelope.
#[derive(Debug, Deserialize)]
struct RawRpcRequest {
    jsonrpc: String,
    #[serde(default)]
    id: Option<Value>,
    method: String,
    #[serde(default)]
    #[allow(dead_code)]
    params: Value,
}

/// Minimal JSON-RPC 2.0 response envelope.
#[derive(Debug, Serialize)]
struct RawRpcResponse {
    jsonrpc: &'static str,
    id: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<RawRpcError>,
}

#[derive(Debug, Serialize)]
struct RawRpcError {
    code: i32,
    message: String,
}

/// Central JSON-RPC 2.0 router shared by Mobile IPC and the `operon` daemon.
#[derive(Debug, Default, Clone)]
pub struct RpcRouter;

impl RpcRouter {
    /// Creates a new `RpcRouter` instance.
    #[must_use]
    pub fn new() -> Self {
        Self
    }

    /// Parses and dispatches a raw JSON-RPC 2.0 request string.
    /// Notifications (requests without `id`) return `None` per JSON-RPC 2.0.
    pub fn handle_json_str(&self, raw: &str) -> Option<String> {
        let req: RawRpcRequest = match serde_json::from_str(raw) {
            Ok(parsed) => parsed,
            Err(err) => {
                return serde_json::to_string(&RawRpcResponse {
                    jsonrpc: "2.0",
                    id: Value::Null,
                    result: None,
                    error: Some(RawRpcError {
                        code: -32700,
                        message: format!("invalid JSON payload: {err}"),
                    }),
                })
                .ok();
            }
        };

        let id = req.id?;

        if req.jsonrpc != "2.0" || req.method.trim().is_empty() {
            return serde_json::to_string(&RawRpcResponse {
                jsonrpc: "2.0",
                id,
                result: None,
                error: Some(RawRpcError {
                    code: -32600,
                    message: "invalid JSON-RPC 2.0 request".to_string(),
                }),
            })
            .ok();
        }

        // Dispatch table is intentionally empty until actual RPC methods are built.
        let _ = json!({});
        serde_json::to_string(&RawRpcResponse {
            jsonrpc: "2.0",
            id,
            result: None,
            error: Some(RawRpcError {
                code: -32601,
                message: format!("method not found: {}", req.method),
            }),
        })
        .ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn router_validates_envelope_and_returns_method_not_found() {
        let router = RpcRouter::new();
        let reply = router
            .handle_json_str(r#"{"jsonrpc":"2.0","id":1,"method":"test.ping","params":{}}"#)
            .expect("response expected");
        let parsed: Value = serde_json::from_str(&reply).expect("valid json");
        assert_eq!(parsed["jsonrpc"], "2.0");
        assert_eq!(parsed["id"], 1);
        assert_eq!(parsed["error"]["code"], -32601);
    }

    #[test]
    fn router_rejects_malformed_json_and_ignores_notifications() {
        let router = RpcRouter::new();
        let err_reply = router.handle_json_str("{bad").expect("error expected");
        let parsed: Value = serde_json::from_str(&err_reply).expect("valid json");
        assert_eq!(parsed["error"]["code"], -32700);

        assert!(
            router
                .handle_json_str(r#"{"jsonrpc":"2.0","method":"notify.only"}"#)
                .is_none()
        );
    }
}
