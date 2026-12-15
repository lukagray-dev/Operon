//! Configuration, permissions, memory, MCP/connectors, and cron RPC handlers (`settings.*`).
//!
//! What this file does:
//! - Exposes typed read/write RPC endpoints over `operon_rs::config` and
//!   `operon_rs::tools::memory` (`settings.get`, `settings.save_app`,
//!   `settings.save_profile`, `settings.save_permissions`, `settings.save_mcp`,
//!   `settings.save_cron`, `settings.memory_*`, `mcp.test`).
//!
//! How it connects:
//! - Delegates all atomic JSON/Markdown I/O and cross-OS path preservation to `operon-rs`.

use operon_rs::config::schema::{
    AppConfig, CronConfig, McpConfig, PermissionsConfig, ProfileConfig,
};
use operon_rs::tools::memory::{
    delete_memory_file, list_memory_files, read_memory_file, write_memory_file,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::BridgeState;
use crate::protocol::{ERR_INVALID_PARAMS, RpcError};

#[derive(Debug, Deserialize)]
struct SaveAppParams {
    app: AppConfig,
}

#[derive(Debug, Deserialize)]
struct SaveProfileParams {
    profile: ProfileConfig,
}

#[derive(Debug, Deserialize)]
struct SavePermissionsParams {
    permissions: PermissionsConfig,
}

#[derive(Debug, Deserialize)]
struct SaveMcpParams {
    mcp: McpConfig,
}

#[derive(Debug, Deserialize)]
struct SaveCronParams {
    cron: CronConfig,
}

#[derive(Debug, Deserialize)]
struct MemoryReadParams {
    filename: String,
}

#[derive(Debug, Deserialize)]
struct MemoryWriteParams {
    filename: String,
    content: String,
}

#[derive(Debug, Deserialize)]
struct MemoryDeleteParams {
    filename: String,
}

#[derive(Debug, Deserialize)]
struct McpTestParams {
    server_id: String,
}

/// Dispatches `settings.*` and `mcp.test` JSON-RPC methods against `operon-rs`.
pub async fn handle(state: &BridgeState, method: &str, params: Value) -> Result<Value, RpcError> {
    match method {
        "settings.get" => {
            let bundle = state
                .config
                .load_all_settings()
                .await
                .map_err(|e| RpcError::from_operon(&e))?;
            serde_json::to_value(bundle).map_err(|e| {
                RpcError::new(-32603, format!("failed to serialize SettingsBundle: {e}"))
            })
        }

        "settings.save_app" => {
            let req: SaveAppParams = parse_params(method, params)?;
            let app = state
                .config
                .save_app(req.app)
                .await
                .map_err(|e| RpcError::from_operon(&e))?;
            state.remote_wake_notify().notify_waiters();
            Ok(json!({ "ok": true, "app": app }))
        }

        "settings.save_profile" => {
            let req: SaveProfileParams = parse_params(method, params)?;
            let prev = state.config.load_profile_raw().await.ok();
            let profile_redacted = state
                .config
                .save_profile(req.profile)
                .await
                .map_err(|e| RpcError::from_operon(&e))?;
            let next_raw = state.config.load_profile_raw().await.ok();

            // Invalidate cached live models for any provider whose credentials, URL, or enabled state changed.
            let mut cache = state.discovered_models_cache.write().await;
            if let Some(next) = next_raw {
                for (id, entry) in &next.providers {
                    let changed = match prev.as_ref().and_then(|p| p.providers.get(id)) {
                        Some(old) => {
                            old.enabled != entry.enabled
                                || old.base_url != entry.base_url
                                || old.api_key != entry.api_key
                        }
                        None => true,
                    };
                    if changed || !entry.enabled {
                        cache.remove(id);
                    }
                }
            } else {
                cache.clear();
            }

            Ok(json!({ "ok": true, "profile_redacted": profile_redacted }))
        }

        "settings.save_permissions" => {
            let req: SavePermissionsParams = parse_params(method, params)?;
            let permissions = state
                .config
                .save_permissions(req.permissions)
                .await
                .map_err(|e| RpcError::from_operon(&e))?;
            Ok(json!({ "ok": true, "permissions": permissions }))
        }

        "settings.save_mcp" => {
            let req: SaveMcpParams = parse_params(method, params)?;
            let mcp = state
                .config
                .save_mcp(req.mcp)
                .await
                .map_err(|e| RpcError::from_operon(&e))?;
            Ok(json!({ "ok": true, "mcp": mcp }))
        }

        "settings.save_cron" => {
            let req: SaveCronParams = parse_params(method, params)?;
            let cron = state
                .config
                .save_cron(req.cron)
                .await
                .map_err(|e| RpcError::from_operon(&e))?;
            Ok(json!({ "ok": true, "cron": cron }))
        }

        "settings.memory_list" => {
            let files = list_memory_files(state.config.paths())
                .await
                .map_err(|e| RpcError::from_operon(&e))?;
            Ok(json!({ "files": files }))
        }

        "settings.memory_read" => {
            let req: MemoryReadParams = parse_params(method, params)?;
            let content =
                read_memory_file(state.config.paths(), state.config.locks(), &req.filename)
                    .await
                    .map_err(|e| RpcError::from_operon(&e))?;
            serde_json::to_value(content)
                .map_err(|e| RpcError::new(-32603, format!("failed to serialize memory file: {e}")))
        }

        "settings.memory_write" => {
            let req: MemoryWriteParams = parse_params(method, params)?;
            let file = write_memory_file(
                state.config.paths(),
                state.config.locks(),
                &req.filename,
                req.content,
            )
            .await
            .map_err(|e| RpcError::from_operon(&e))?;
            Ok(json!({ "ok": true, "file": file }))
        }

        "settings.memory_delete" => {
            let req: MemoryDeleteParams = parse_params(method, params)?;
            delete_memory_file(state.config.paths(), state.config.locks(), &req.filename)
                .await
                .map_err(|e| RpcError::from_operon(&e))?;
            Ok(json!({ "ok": true }))
        }

        "mcp.test" => {
            let req: McpTestParams = parse_params(method, params)?;
            let server_id = req.server_id.trim();
            if server_id.is_empty() {
                return Err(RpcError::new(
                    ERR_INVALID_PARAMS,
                    "mcp.test requires a non-empty server_id",
                ));
            }
            let mcp = state
                .config
                .load_mcp()
                .await
                .map_err(|e| RpcError::from_operon(&e))?;
            if !mcp.servers.contains_key(server_id) {
                return Err(RpcError::new(
                    ERR_INVALID_PARAMS,
                    format!("mcp.test unknown server_id: '{server_id}'"),
                ));
            }
            Ok(json!({
                "ok": false,
                "message": "MCP client transport and tools/list probing activate in Phase 8.",
                "tools": []
            }))
        }

        _ => Err(RpcError::new(-32601, format!("method not found: {method}"))),
    }
}

fn parse_params<T: for<'de> Deserialize<'de>>(method: &str, params: Value) -> Result<T, RpcError> {
    serde_json::from_value(params).map_err(|err| {
        RpcError::new(
            ERR_INVALID_PARAMS,
            format!("invalid params for {method}: {err}"),
        )
    })
}
