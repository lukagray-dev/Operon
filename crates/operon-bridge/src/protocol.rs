//! Strict JSON-RPC 2.0 wire types and error code definitions.
//!
//! What this file does:
//! - Defines `RpcRequest`, `RpcResponse` (always emitting `"jsonrpc": "2.0"`),
//!   `RpcNotification` (no `id` -> server-pushed events), `ReverseRpcRequest`
//!   (server-to-client calls like `browser.call`), and `RpcError`.
//! - Defines standard JSON-RPC error codes (`-32700`..`-32603`) plus Operon domain
//!   codes (`-32001`..`-32004`).
//!
//! How it connects:
//! - Used by `transport`, `handlers`, `host`, `remote`, and `bin/operon`.
//! - Mirrors TypeScript contracts in `apps/ui/src/ts/shared/types.ts`.

use operon_rs::error::OperonError;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Standard JSON-RPC 2.0 Parse error.
pub const ERR_PARSE: i32 = -32700;
/// Standard JSON-RPC 2.0 Invalid Request.
pub const ERR_INVALID_REQUEST: i32 = -32600;
/// Standard JSON-RPC 2.0 Method not found.
pub const ERR_METHOD_NOT_FOUND: i32 = -32601;
/// Standard JSON-RPC 2.0 Invalid params.
pub const ERR_INVALID_PARAMS: i32 = -32602;
/// Standard JSON-RPC 2.0 Internal error.
pub const ERR_INTERNAL: i32 = -32603;

/// Operon domain error: hard policy denial or protected resource.
pub const ERR_PERMISSION_DENIED: i32 = -32001;
/// Operon domain error: Google OAuth sign-in or token refresh required.
pub const ERR_AUTH_REQUIRED: i32 = -32002;
/// Operon domain error: missing BYOK key or upstream LLM provider failure.
pub const ERR_PROVIDER: i32 = -32003;
/// Operon domain error: paired Desktop/VS Code device unreachable on relay.
pub const ERR_REMOTE_OFFLINE: i32 = -32004;

/// Inbound JSON-RPC 2.0 message envelope (request, notification, or reverse-RPC reply).
#[derive(Debug, Clone, Deserialize)]
pub struct InboundRpcEnvelope {
    /// Protocol version string (must equal `"2.0"`).
    pub jsonrpc: String,
    /// Correlation ID (`None` for unsolicited notifications).
    #[serde(default)]
    pub id: Option<Value>,
    /// Method name (`None` when this message is a reverse-RPC response).
    #[serde(default)]
    pub method: Option<String>,
    /// Method parameters object.
    #[serde(default)]
    pub params: Value,
    /// Result payload when receiving a reverse-RPC response.
    #[serde(default)]
    pub result: Option<Value>,
    /// Error payload when receiving a reverse-RPC response.
    #[serde(default)]
    pub error: Option<RpcError>,
}

/// Typed outbound JSON-RPC 2.0 request envelope.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpcRequest {
    /// Protocol version (`"2.0"`).
    pub jsonrpc: &'static str,
    /// Correlation ID.
    pub id: Value,
    /// Dot-namespaced method name.
    pub method: String,
    /// JSON parameter payload.
    pub params: Value,
}

/// Standard JSON-RPC 2.0 error payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RpcError {
    /// Numeric error code.
    pub code: i32,
    /// Human-readable error message.
    pub message: String,
    /// Optional structured diagnostic payload.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl RpcError {
    /// Constructs an [`RpcError`] without extra `data`.
    #[must_use]
    pub fn new(code: i32, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
        }
    }

    /// Maps an [`OperonError`] into an [`RpcError`] using its canonical error code.
    #[must_use]
    pub fn from_operon(err: &OperonError) -> Self {
        Self::new(err.rpc_code(), err.to_string())
    }
}

/// Outbound JSON-RPC 2.0 response envelope correlated by `id`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpcResponse {
    /// Protocol version (`"2.0"`).
    pub jsonrpc: &'static str,
    /// Matching request `id`.
    pub id: Value,
    /// Result value (`Some` XOR `error` is `Some`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    /// Error payload (`Some` XOR `result` is `Some`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<RpcError>,
}

impl RpcResponse {
    /// Builds a success JSON-RPC 2.0 response.
    #[must_use]
    pub fn ok(id: Value, result: Value) -> Self {
        Self {
            jsonrpc: "2.0",
            id,
            result: Some(result),
            error: None,
        }
    }

    /// Builds an error JSON-RPC 2.0 response.
    #[must_use]
    pub fn err(id: Value, error: RpcError) -> Self {
        Self {
            jsonrpc: "2.0",
            id,
            result: None,
            error: Some(error),
        }
    }

    /// Serializes this response into a single compact JSON string.
    #[must_use]
    pub fn to_json_string(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| {
            r#"{"jsonrpc":"2.0","id":null,"error":{"code":-32603,"message":"failed to serialize JSON-RPC response"}}"#
                .to_string()
        })
    }
}

/// Unsolicited JSON-RPC 2.0 push notification (never carries an `id`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpcNotification {
    /// Protocol version (`"2.0"`).
    pub jsonrpc: &'static str,
    /// Notification method name (`session.event`, `storage.changed`).
    pub method: String,
    /// Typed notification parameters.
    pub params: Value,
}

impl RpcNotification {
    /// Constructs a JSON-RPC 2.0 notification.
    #[must_use]
    pub fn new(method: impl Into<String>, params: Value) -> Self {
        Self {
            jsonrpc: "2.0",
            method: method.into(),
            params,
        }
    }
}

/// Bridge-initiated reverse-RPC request (e.g., `browser.call` -> Chrome `background.js`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReverseRpcRequest {
    /// Protocol version (`"2.0"`).
    pub jsonrpc: &'static str,
    /// Unique `rev_<ULID>` correlation ID.
    pub id: String,
    /// Reverse method name (e.g., `"browser.call"`).
    pub method: String,
    /// JSON parameter payload.
    pub params: Value,
}

impl ReverseRpcRequest {
    /// Constructs a JSON-RPC 2.0 reverse-RPC request.
    #[must_use]
    pub fn new(id: impl Into<String>, method: impl Into<String>, params: Value) -> Self {
        Self {
            jsonrpc: "2.0",
            id: id.into(),
            method: method.into(),
            params,
        }
    }
}

/// Extracts a stable string lookup key for correlating `id`-tagged JSON-RPC messages.
#[must_use]
pub fn rpc_id_key(id: &Value) -> Option<String> {
    match id {
        Value::String(s) => Some(format!("s:{s}")),
        Value::Number(n) => Some(format!("n:{n}")),
        _ => None,
    }
}
