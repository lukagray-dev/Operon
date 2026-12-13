//! Google OAuth 2.0 PKCE and Drive `appDataFolder` sync RPC handlers (`auth.*`, `sync.*`).
//!
//! What this file does:
//! - Handles `auth.status`, `auth.signin`, `auth.signout`, and `sync.now`.
//! - Emits `storage.changed` when sign-in/out mutates `profile.json` or when `sync.now`
//!   updates local `~/.operon/` files, and wakes `remote::host` on auth state transitions.

use operon_rs::events::{StorageChangedEvent, StorageScope};
use operon_rs::sync::oauth::OAuthClientOverride;
use serde::Deserialize;
use serde_json::Value;

use crate::BridgeState;
use crate::host::event_pump::emit_storage_changed;
use crate::protocol::{ERR_INVALID_PARAMS, ERR_METHOD_NOT_FOUND, RpcError};

#[derive(Debug, Default, Deserialize)]
struct AuthSignInParams {
    #[serde(default)]
    client_id: Option<String>,
    #[serde(default)]
    client_secret: Option<String>,
}

/// Dispatches `auth.*` and `sync.*` JSON-RPC methods against `operon-rs`.
pub async fn handle(
    state: &BridgeState,
    method: &str,
    params: Value,
) -> Result<Value, RpcError> {
    match method {
        "auth.status" => {
            let status = state
                .auth
                .status()
                .await
                .map_err(|e| RpcError::from_operon(&e))?;
            serde_json::to_value(status)
                .map_err(|e| RpcError::new(-32603, format!("failed to serialize AuthStatus: {e}")))
        }

        "auth.signin" => {
            let req: AuthSignInParams = serde_json::from_value(params).map_err(|err| {
                RpcError::new(
                    ERR_INVALID_PARAMS,
                    format!("invalid params for auth.signin: {err}"),
                )
            })?;
            let override_cfg = if req.client_id.is_some() || req.client_secret.is_some() {
                Some(OAuthClientOverride {
                    client_id: req.client_id,
                    client_secret: req.client_secret,
                })
            } else {
                None
            };

            let status = state
                .auth
                .sign_in(override_cfg)
                .await
                .map_err(|e| RpcError::from_operon(&e))?;

            if let Some(sink) = state.sink() {
                let _ = emit_storage_changed(
                    sink.as_ref(),
                    &StorageChangedEvent {
                        paths: vec!["~/.operon/config/profile.json".to_string()],
                        scopes: vec![StorageScope::Config],
                    },
                )
                .await;
            }

            // Trigger an immediate best-effort initial sync & wake the remote host loop.
            let sync_engine = state.drive_sync.clone();
            let wake = state.remote_wake_notify().clone();
            tokio::spawn(async move {
                wake.notify_waiters();
                let _ = sync_engine.sync_if_enabled().await;
            });

            serde_json::to_value(status)
                .map_err(|e| RpcError::new(-32603, format!("failed to serialize AuthStatus: {e}")))
        }

        "auth.signout" => {
            state.remote_client.disconnect().await;
            let status = state
                .auth
                .sign_out()
                .await
                .map_err(|e| RpcError::from_operon(&e))?;
            state.remote_wake_notify().notify_waiters();

            if let Some(sink) = state.sink() {
                let _ = emit_storage_changed(
                    sink.as_ref(),
                    &StorageChangedEvent {
                        paths: vec!["~/.operon/config/profile.json".to_string()],
                        scopes: vec![StorageScope::Config],
                    },
                )
                .await;
            }

            serde_json::to_value(status)
                .map_err(|e| RpcError::new(-32603, format!("failed to serialize AuthStatus: {e}")))
        }

        "sync.now" => {
            let result = state
                .drive_sync
                .sync_now()
                .await
                .map_err(|e| RpcError::from_operon(&e))?;

            if (result.downloaded > 0 || result.deleted > 0 || result.conflicts > 0)
                && let Some(sink) = state.sink()
            {
                let _ = emit_storage_changed(
                    sink.as_ref(),
                    &StorageChangedEvent {
                        paths: vec!["~/.operon/index.json".to_string()],
                        scopes: vec![
                            StorageScope::Index,
                            StorageScope::Config,
                            StorageScope::Memory,
                            StorageScope::Session,
                        ],
                    },
                )
                .await;
            }

            serde_json::to_value(result).map_err(|e| {
                RpcError::new(-32603, format!("failed to serialize SyncNowResult: {e}"))
            })
        }

        _ => Err(RpcError::new(
            ERR_METHOD_NOT_FOUND,
            format!("method not found: {method}"),
        )),
    }
}

/// Emits a lightweight non-blocking background Drive sync after turns complete.
pub fn spawn_post_turn_sync(state: &BridgeState) {
    let engine = state.drive_sync.clone();
    tokio::spawn(async move {
        let _ = engine.sync_if_enabled().await;
    });
}
