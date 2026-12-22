//! Thin JSON-RPC 2.0 method handlers bridging frontend requests to `operon-rs`.
//!
//! What this module does:
//! - Routes dot-namespaced methods (`system.*`, `settings.*`, `provider.*`, and upcoming
//!   `session.*`, `approval.*`, `sync.*`, `remote.*`).
//! - Deserializes typed request params, invokes `operon-rs`, and maps `OperonError`
//!   into structured JSON-RPC errors without embedding domain or storage logic here.
//!
//! How it connects:
//! - Invoked concurrently (`tokio::spawn`) by `RpcRouter` in `lib.rs` and `bin/operon.rs`.
//! - Calls into `operon_rs` and reads/updates per-session handles in `BridgeState`.

pub mod approval;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod cron;
pub mod provider;
pub mod remote;
pub mod session;
pub mod settings;
mod side_chat;
pub mod sync;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod viewer;
pub mod voice;

use serde_json::{Value, json};

use crate::BridgeState;
use crate::protocol::{ERR_METHOD_NOT_FOUND, RpcError};

/// Dispatches a validated JSON-RPC 2.0 method invocation to the owning handler module.
pub async fn dispatch_method(
    state: &BridgeState,
    method: &str,
    params: Value,
) -> Result<Value, RpcError> {
    match method {
        "system.ping" => Ok(json!({
            "ok": true,
            "version": env!("CARGO_PKG_VERSION"),
        })),

        "system.info" => {
            #[cfg(any(target_os = "android", target_os = "ios"))]
            let capabilities = json!({
                "has_shell": false,
                "has_browser": false,
                "has_connectors": false,
                "has_remote": true,
            });
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            let capabilities = json!({
                "has_shell": true,
                "has_browser": true,
                "has_connectors": true,
                "has_remote": true,
            });

            Ok(json!({
                "version": env!("CARGO_PKG_VERSION"),
                "os": std::env::consts::OS,
                "operon_home": state.config.paths().root().display().to_string(),
                "capabilities": capabilities,
            }))
        }

        m if m.starts_with("settings.")
            || matches!(
                m,
                "mcp.test"
                    | "mcp.list"
                    | "mcp.browse"
                    | "mcp.marketplace"
                    | "mcp.signin"
                    | "mcp.install_npm"
                    | "mcp.install_marketplace"
                    | "mcp.discover_skills"
                    | "mcp.import_archive"
                    | "mcp.icon"
            ) =>
        {
            settings::handle(state, m, params).await
        }

        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        m if m.starts_with("cron.") => cron::handle(state, m, params).await,

        m if m.starts_with("provider.") => provider::handle(state, m, params).await,

        m if m.starts_with("side_chat.") => side_chat::handle(state, m, params).await,

        // The remote relay only permits selected namespaces. File viewing stays local.
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        m if m.starts_with("viewer.") => viewer::handle(state, m, params).await,

        m if m.starts_with("session.") || m.starts_with("workspace.") => {
            session::handle(state, m, params).await
        }

        m if m == "ask.respond" || m == "approval.respond" => {
            approval::handle(state, m, params).await
        }

        m if m.starts_with("auth.") || m.starts_with("sync.") => {
            sync::handle(state, m, params).await
        }

        m if m.starts_with("remote.") => remote::handle(state, m, params).await,

        m if m.starts_with("voice.") => voice::handle(state, m, params).await,

        _ => Err(RpcError::new(
            ERR_METHOD_NOT_FOUND,
            format!("method not found: {method}"),
        )),
    }
}
