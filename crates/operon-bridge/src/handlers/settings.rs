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

        "mcp.install_npm" | "mcp.import_archive" => {
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            {
                let installed = if method == "mcp.install_npm" {
                    #[derive(Deserialize)]
                    struct PackageParams {
                        name: String,
                        identifier: String,
                        version: String,
                        registry_url: Option<String>,
                    }
                    let req: PackageParams = parse_params(method, params)?;
                    let registry_url =
                        resolve_registry_url(&state.config, req.registry_url.as_deref()).await?;
                    operon_rs::mcp::install::install_npm(
                        &state.config,
                        state.provider_http.client(),
                        &registry_url,
                        &req.name,
                        &req.identifier,
                        &req.version,
                    )
                    .await
                } else {
                    #[derive(Deserialize)]
                    struct ArchiveParams {
                        data: String,
                    }
                    let req: ArchiveParams = parse_params(method, params)?;
                    operon_rs::mcp::install::import_archive(&state.config, req.data).await
                }
                .map_err(|err| RpcError::from_operon(&err))?;
                return Ok(json!(installed));
            }
            #[cfg(any(target_os = "android", target_os = "ios"))]
            Err(RpcError::new(
                ERR_INVALID_PARAMS,
                "Install this MCP server from the desktop host.",
            ))
        }
        "mcp.discover_skills" => {
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            {
                #[derive(Deserialize)]
                struct DiscoverSkillsParams {
                    server_id: String,
                }
                let req: DiscoverSkillsParams = parse_params(method, params)?;
                let (mcp, count) = operon_rs::mcp::skills_remote::sync_connector_skills(
                    &state.config,
                    state.provider_http.client(),
                    &req.server_id,
                )
                .await
                .map_err(|err| RpcError::from_operon(&err))?;
                return Ok(json!({ "ok": true, "mcp": mcp, "count": count }));
            }
            #[cfg(any(target_os = "android", target_os = "ios"))]
            Err(RpcError::new(
                ERR_INVALID_PARAMS,
                "Discover connector skills from the desktop host.",
            ))
        }
        "mcp.install_marketplace" => {
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            {
                #[derive(Deserialize)]
                struct InstallMarketplaceParams {
                    source: String,
                    #[serde(rename = "ref")]
                    git_ref: Option<String>,
                    name: String,
                    url: Option<String>,
                }
                let req: InstallMarketplaceParams = parse_params(method, params)?;
                let installed = operon_rs::mcp::marketplace::install_plugin(
                    &state.config,
                    &req.source,
                    req.git_ref.as_deref(),
                    &req.name,
                    req.url.as_deref(),
                )
                .await
                .map_err(|err| RpcError::from_operon(&err))?;
                return Ok(json!(installed));
            }
            #[cfg(any(target_os = "android", target_os = "ios"))]
            Err(RpcError::new(
                ERR_INVALID_PARAMS,
                "Install marketplace plugins from the desktop host.",
            ))
        }
        "mcp.marketplace" => {
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            {
                #[derive(Deserialize)]
                struct MarketplaceParams {
                    source: String,
                    #[serde(rename = "ref")]
                    git_ref: Option<String>,
                    plugin: Option<MarketplacePlugin>,
                }
                #[derive(Deserialize)]
                struct MarketplacePlugin {
                    name: String,
                    url: String,
                }
                let req: MarketplaceParams = parse_params(method, params)?;
                let page = if let Some(plugin) = req.plugin {
                    operon_rs::mcp::marketplace::resolve(
                        &state.config,
                        &req.source,
                        req.git_ref.as_deref(),
                        &plugin.name,
                        &plugin.url,
                    )
                    .await
                } else {
                    operon_rs::mcp::marketplace::browse(
                        &state.config,
                        &req.source,
                        req.git_ref.as_deref(),
                    )
                    .await
                }
                .map_err(|err| RpcError::from_operon(&err))?;
                return Ok(json!(page));
            }
            #[cfg(any(target_os = "android", target_os = "ios"))]
            Err(RpcError::new(
                ERR_INVALID_PARAMS,
                "Browse Git and local marketplaces from a desktop host.",
            ))
        }
        "mcp.icon" => {
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            {
                #[derive(Deserialize)]
                struct IconParams {
                    url: String,
                }
                let req: IconParams = parse_params(method, params)?;
                Ok(json!({ "data": operon_rs::mcp::icons::fetch(&req.url).await }))
            }
            #[cfg(any(target_os = "android", target_os = "ios"))]
            Ok(json!({ "data": null }))
        }
        "mcp.browse" => {
            #[derive(Deserialize)]
            struct BrowseParams {
                #[serde(default)]
                search: String,
                cursor: Option<String>,
                registry_url: Option<String>,
            }
            let req: BrowseParams = parse_params(method, params)?;
            let registry_url =
                resolve_registry_url(&state.config, req.registry_url.as_deref()).await?;
            let page = operon_rs::mcp::catalog::browse(
                state.provider_http.client(),
                &registry_url,
                &req.search,
                req.cursor.as_deref(),
            )
            .await
            .map_err(|err| RpcError::from_operon(&err))?;
            Ok(json!(page))
        }
        "mcp.list" => {
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            {
                let config = state.session_store.config();
                if config
                    .load_permissions()
                    .await
                    .map_err(|e| RpcError::from_operon(&e))?
                    .tools_enabled
                {
                    let servers = operon_rs::tools::session_tools::mcp::list_mcp::catalog(config)
                        .await
                        .map_err(|e| RpcError::from_operon(&e))?;
                    return Ok(json!({ "servers": servers }));
                }
            }
            Ok(json!({ "servers": [] }))
        }
        "mcp.signin" => {
            let req: McpTestParams = parse_params(method, params)?;
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            {
                operon_rs::mcp::oauth::sign_in(&state.config, req.server_id.trim())
                    .await
                    .map_err(|message| RpcError::new(ERR_INVALID_PARAMS, message))?;
                return Ok(json!({ "ok": true }));
            }
            #[cfg(any(target_os = "android", target_os = "ios"))]
            Err(RpcError::new(
                ERR_INVALID_PARAMS,
                format!(
                    "Sign in to '{}' from the desktop host running Work.",
                    req.server_id
                ),
            ))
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
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            return Ok(
                match operon_rs::mcp::registry::test_connection(&state.config, server_id).await {
                    Ok(tools) => {
                        let permissions = state
                            .config
                            .load_permissions()
                            .await
                            .map_err(|err| RpcError::from_operon(&err))?;
                        json!({
                            "ok": true,
                            "server_id": server_id,
                            "message": format!("Connected to {server_id}. Discovered {} tool(s).", tools.len()),
                            "tools": tools,
                            "permissions": permissions
                        })
                    }
                    Err(message) => json!({
                        "ok": false, "server_id": server_id,
                        "requires_sign_in": message == operon_rs::mcp::oauth::SIGN_IN_REQUIRED,
                        "message": message, "tools": []
                    }),
                },
            );
            #[cfg(any(target_os = "android", target_os = "ios"))]
            Ok(json!({
                "ok": false,
                "server_id": server_id,
                "message": "Test this connector from the host running Work.",
                "tools": []
            }))
        }

        _ => Err(RpcError::new(-32601, format!("method not found: {method}"))),
    }
}

async fn resolve_registry_url(
    store: &operon_rs::config::ConfigStore,
    requested: Option<&str>,
) -> Result<String, RpcError> {
    use operon_rs::config::schema::mcp::{
        DEFAULT_REGISTRY_URL, McpMarketplaceKind, OFFICIAL_REGISTRY_URL,
    };
    let candidate = requested
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(DEFAULT_REGISTRY_URL);
    if candidate == DEFAULT_REGISTRY_URL || candidate == OFFICIAL_REGISTRY_URL {
        return Ok(candidate.to_owned());
    }
    let mcp = store
        .load_mcp()
        .await
        .map_err(|err| RpcError::from_operon(&err))?;
    let allowed = mcp.marketplaces.iter().any(|entry| {
        entry.source.trim() == candidate
            && entry.kind != Some(McpMarketplaceKind::Git)
    });
    if !allowed {
        return Err(RpcError::new(
            ERR_INVALID_PARAMS,
            "Save this MCP Registry source before browsing or installing from it.",
        ));
    }
    operon_rs::mcp::catalog::validate_registry_url(candidate)
        .map(|url| url.to_string())
        .map_err(|err| RpcError::from_operon(&err))
}

fn parse_params<T: for<'de> Deserialize<'de>>(method: &str, params: Value) -> Result<T, RpcError> {
    serde_json::from_value(params).map_err(|err| {
        RpcError::new(
            ERR_INVALID_PARAMS,
            format!("invalid params for {method}: {err}"),
        )
    })
}
