//! Reverse-RPC implementation of `operon_rs::tools::browser::BrowserHost` and
//! host-mode factory selecting between Chrome Native Messaging reverse-RPC and
//! Desktop Chromium CDP.
//!
//! What this file does:
//! - `ReverseRpcBrowserHost`: generates a `rev_<ULID>` request ID, registers a
//!   `oneshot::Sender` inside `BridgeState::pending_reverse_calls`, transmits
//!   `{"jsonrpc":"2.0","id":"rev_...","method":"browser.call","params":...}` over
//!   `RpcSink`, and resolves when the Chrome extension replies.
//! - `map_rpc_error_to_browser_error`: translates structured reverse-RPC errors
//!   (such as `data.kind == "stale_ref"`) into `BrowserHostError`.

use std::sync::Arc;
use std::time::Duration;

use operon_rs::tools::browser::{
    BrowserClickRequest, BrowserClickResult, BrowserErrorKind, BrowserFillField,
    BrowserFillResult, BrowserFuture, BrowserHost, BrowserHostError, BrowserNavigateAction,
    BrowserNavigateResult, BrowserScrollRequest, BrowserScrollResult, BrowserSnapshotRequest,
    BrowserSnapshotResult, BrowserTabInfo, BrowserTabsAction, BrowserTabsResult,
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::sync::oneshot;
use ulid::Ulid;

use crate::PendingReverseCalls;
use crate::protocol::{ReverseRpcRequest, RpcError, rpc_id_key};
use crate::transport::{RpcSink, send_json};

/// Default timeout awaiting a `browser.call` reverse-RPC reply from Chrome.
const REVERSE_BROWSER_TIMEOUT: Duration = Duration::from_secs(30);

/// Shorter timeout for non-blocking per-turn `active_tab_summary` prompt checks.
const ACTIVE_TAB_PROBE_TIMEOUT: Duration = Duration::from_secs(2);

/// Implements `operon_rs::tools::browser::BrowserHost` over multiplexed JSON-RPC 2.0
/// reverse calls (`browser.call` -> `rev_<ULID>`).
#[derive(Clone)]
pub struct ReverseRpcBrowserHost {
    pending: PendingReverseCalls,
    sink: Arc<dyn RpcSink>,
}

impl std::fmt::Debug for ReverseRpcBrowserHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReverseRpcBrowserHost").finish_non_exhaustive()
    }
}

impl ReverseRpcBrowserHost {
    /// Creates a new reverse-RPC browser adapter sharing `pending` and `sink`.
    #[must_use]
    pub fn new(pending: PendingReverseCalls, sink: Arc<dyn RpcSink>) -> Self {
        Self { pending, sink }
    }

    async fn call_browser<R: DeserializeOwned>(
        &self,
        tool: &str,
        args: Value,
        timeout: Duration,
    ) -> Result<R, BrowserHostError> {
        let rev_id = format!("rev_{}", Ulid::new());
        let id_key = rpc_id_key(&Value::String(rev_id.clone()))
            .ok_or_else(|| BrowserHostError::new(BrowserErrorKind::HostError, "invalid rev id"))?;

        let (tx, rx) = oneshot::channel();
        {
            let mut guard = self.pending.lock().await;
            guard.insert(id_key.clone(), tx);
        }

        let req = ReverseRpcRequest::new(
            rev_id,
            "browser.call",
            json!({
                "tool": tool,
                "args": args,
            }),
        );

        if let Err(err) = send_json(self.sink.as_ref(), &req).await {
            self.pending.lock().await.remove(&id_key);
            return Err(BrowserHostError::new(
                BrowserErrorKind::Unavailable,
                format!("Failed to dispatch reverse browser.call ({tool}): {err}"),
            ));
        }

        let outcome = match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(res)) => res,
            Ok(Err(_)) => {
                return Err(BrowserHostError::new(
                    BrowserErrorKind::Unavailable,
                    format!("Browser host closed before replying to {tool}."),
                ));
            }
            Err(_) => {
                self.pending.lock().await.remove(&id_key);
                return Err(BrowserHostError::new(
                    BrowserErrorKind::Timeout,
                    format!("Timed out waiting for Chrome host reply to {tool}."),
                ));
            }
        };

        match outcome {
            Ok(val) => serde_json::from_value(val).map_err(|err| {
                BrowserHostError::new(
                    BrowserErrorKind::HostError,
                    format!("Invalid reverse-RPC result payload for {tool}: {err}"),
                )
            }),
            Err(rpc_err) => Err(map_rpc_error_to_browser_error(&rpc_err)),
        }
    }
}

impl BrowserHost for ReverseRpcBrowserHost {
    fn tabs(
        &self,
        action: BrowserTabsAction,
    ) -> BrowserFuture<'_, Result<BrowserTabsResult, BrowserHostError>> {
        Box::pin(async move {
            let args = serde_json::to_value(action).map_err(|e| {
                BrowserHostError::new(BrowserErrorKind::HostError, e.to_string())
            })?;
            self.call_browser("browser_tabs", args, REVERSE_BROWSER_TIMEOUT)
                .await
        })
    }

    fn navigate(
        &self,
        tab_id: Option<i64>,
        action: BrowserNavigateAction,
    ) -> BrowserFuture<'_, Result<BrowserNavigateResult, BrowserHostError>> {
        Box::pin(async move {
            let mut args = serde_json::to_value(action).map_err(|e| {
                BrowserHostError::new(BrowserErrorKind::HostError, e.to_string())
            })?;
            if let Some(id) = tab_id
                && let Some(obj) = args.as_object_mut()
            {
                obj.insert("tab_id".into(), json!(id));
            }
            self.call_browser("browser_navigate", args, REVERSE_BROWSER_TIMEOUT)
                .await
        })
    }

    fn snapshot(
        &self,
        req: BrowserSnapshotRequest,
    ) -> BrowserFuture<'_, Result<BrowserSnapshotResult, BrowserHostError>> {
        Box::pin(async move {
            let args = serde_json::to_value(req).map_err(|e| {
                BrowserHostError::new(BrowserErrorKind::HostError, e.to_string())
            })?;
            self.call_browser("browser_snapshot", args, REVERSE_BROWSER_TIMEOUT)
                .await
        })
    }

    fn click(
        &self,
        req: BrowserClickRequest,
    ) -> BrowserFuture<'_, Result<BrowserClickResult, BrowserHostError>> {
        Box::pin(async move {
            let args = serde_json::to_value(req).map_err(|e| {
                BrowserHostError::new(BrowserErrorKind::HostError, e.to_string())
            })?;
            self.call_browser("browser_click", args, REVERSE_BROWSER_TIMEOUT)
                .await
        })
    }

    fn fill(
        &self,
        tab_id: Option<i64>,
        fields: Vec<BrowserFillField>,
    ) -> BrowserFuture<'_, Result<BrowserFillResult, BrowserHostError>> {
        Box::pin(async move {
            self.call_browser(
                "browser_fill",
                json!({ "tab_id": tab_id, "fields": fields }),
                REVERSE_BROWSER_TIMEOUT,
            )
            .await
        })
    }

    fn scroll(
        &self,
        req: BrowserScrollRequest,
    ) -> BrowserFuture<'_, Result<BrowserScrollResult, BrowserHostError>> {
        Box::pin(async move {
            let args = serde_json::to_value(req).map_err(|e| {
                BrowserHostError::new(BrowserErrorKind::HostError, e.to_string())
            })?;
            self.call_browser("browser_scroll", args, REVERSE_BROWSER_TIMEOUT)
                .await
        })
    }

    fn active_tab_summary(&self) -> BrowserFuture<'_, Option<BrowserTabInfo>> {
        Box::pin(async move {
            self.call_browser::<Option<BrowserTabInfo>>(
                "active_tab_summary",
                json!({}),
                ACTIVE_TAB_PROBE_TIMEOUT,
            )
            .await
            .ok()
            .flatten()
        })
    }
}

/// Maps a JSON-RPC `RpcError` returned by `background.js` into a typed [`BrowserHostError`].
#[must_use]
pub fn map_rpc_error_to_browser_error(err: &RpcError) -> BrowserHostError {
    let kind_str = err
        .data
        .as_ref()
        .and_then(|d| d.get("kind"))
        .and_then(Value::as_str)
        .unwrap_or("");

    let kind = match kind_str {
        "invalid_url" => BrowserErrorKind::InvalidUrl,
        "stale_ref" => BrowserErrorKind::StaleElementRef,
        "tab_not_found" => BrowserErrorKind::TabNotFound,
        "no_active_tab" => BrowserErrorKind::NoActiveTab,
        "unavailable" => BrowserErrorKind::Unavailable,
        "timeout" => BrowserErrorKind::Timeout,
        _ => BrowserErrorKind::HostError,
    };

    let mut out = BrowserHostError::new(kind, err.message.clone());
    if let Some(ctx) = err
        .data
        .as_ref()
        .and_then(|d| d.get("context"))
        .and_then(Value::as_str)
    {
        out = out.with_context(ctx);
    }
    if let Some(hint) = err
        .data
        .as_ref()
        .and_then(|d| d.get("hint"))
        .and_then(Value::as_str)
    {
        out = out.with_hint(hint);
    }
    out
}
