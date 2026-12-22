//! Read the shared catalog and run the discovery tool.

use std::time::Duration;

use serde_json::Value;
use tokio::task::JoinSet;

use crate::config::{ConfigStore, schema::McpServerConfig};

use super::ServerEntry;
use crate::mcp::client::{Client, connect};

/// Discover descriptions with initialization only. Slow or offline connectors
/// remain selectable by ID and never hold up the full catalog indefinitely.
pub async fn catalog(store: &ConfigStore) -> crate::error::Result<Vec<ServerEntry>> {
    let config = store.load_mcp().await?;
    let descriptions = store.mcp_descriptions();
    let uncached = if let Ok(mut entries) = descriptions.0.lock() {
        entries.retain(|id, (server, _)| config.servers.get(id) == Some(server));
        config
            .servers
            .iter()
            .filter(|(id, server)| {
                server.enabled
                    && server.transport != crate::config::schema::McpTransport::Skills
                    && !entries.contains_key(*id)
            })
            .map(|(id, server)| (id.clone(), server.clone()))
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    let probes = async {
        let mut running = JoinSet::new();
        for (id, server) in uncached {
            if running.len() == 8 {
                running.join_next().await;
            }
            let store = store.clone();
            running.spawn(async move {
                if let Ok(client) = connect(&store, &id, &server).await {
                    remember(&store, &id, &server, &client);
                }
            });
        }
        while running.join_next().await.is_some() {}
    };
    let _ = tokio::time::timeout(Duration::from_secs(4), probes).await;
    let descriptions = descriptions.0.lock().ok();
    Ok(config
        .servers
        .into_iter()
        .filter(|(_, server)| {
            server.enabled && server.transport != crate::config::schema::McpTransport::Skills
        })
        .map(|(server_id, _)| {
            let description = descriptions
                .as_ref()
                .and_then(|entries| entries.get(&server_id))
                .and_then(|(_, description)| description.clone());
            ServerEntry {
                server_id,
                description,
            }
        })
        .collect())
}

/// Keep the server's own description when it advertises one. Older MCP servers
/// can supply instructions in the initialization response instead.
pub(in crate::tools::session_tools::mcp) fn remember(
    store: &ConfigStore,
    id: &str,
    config: &McpServerConfig,
    client: &Client,
) {
    let info = client.peer_info();
    let description = info.as_ref().and_then(|info| {
        info.server_info
            .as_ref()
            .and_then(|server| server.description.as_deref())
            .or(info.instructions.as_deref())
    });
    store.mcp_descriptions().remember(id, config, description);
}

pub(crate) async fn execute(store: &ConfigStore, input: &Value) -> Result<String, String> {
    super::args::validate(input)?;
    let servers = catalog(store).await.map_err(|err| err.to_string())?;
    Ok(super::output::format(servers))
}
