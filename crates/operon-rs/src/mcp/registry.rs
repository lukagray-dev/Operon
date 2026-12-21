//! Register discovered tool names for Settings while preserving the owner's decisions.

use std::collections::BTreeSet;

use rmcp::model::Tool;

use crate::config::ConfigStore;
use crate::config::atomic::{atomic_write_json, read_json_sync};
use crate::config::schema::{
    McpConfig, McpServerConfig, PermissionGroupMode, PermissionsConfig, ToolGroupPolicy,
};
use crate::error::OperonError;

use super::client::{Client, connect, discover};

/// The permission group is flattened into JSON alongside its reserved `mode`
/// field. Escape that name and the escape prefix itself to keep tool keys unique.
pub(crate) fn permission_key(tool: &str) -> std::borrow::Cow<'_, str> {
    if tool == "mode" || tool.starts_with("mcp:") {
        format!("mcp:{tool}").into()
    } else {
        tool.into()
    }
}

/// Open a saved connector, fetch its tool list, and close the connection.
/// A manually requested probe also works while the connector is disabled.
pub async fn test_connection(store: &ConfigStore, server_id: &str) -> Result<Vec<String>, String> {
    let config = store
        .load_mcp()
        .await
        .map_err(|err| err.to_string())?
        .servers
        .remove(server_id)
        .ok_or("Save the connector before testing it.")?;
    let (client, tools, _) = discover_and_register(store, server_id, &config).await?;
    if config
        .presentation
        .as_ref()
        .and_then(|details| details.icon.as_ref())
        .is_none()
        && let Some(icon) = client.peer_info().and_then(|info| {
            let icons = info.server_info.as_ref()?.icons.as_deref()?;
            use rmcp::model::IconTheme;
            [Some(IconTheme::Dark), None, Some(IconTheme::Light)]
                .into_iter()
                .find_map(|theme| {
                    icons
                        .iter()
                        .filter(|icon| icon.theme == theme)
                        .find_map(|icon| super::icons::declared_icon(&icon.src))
                })
        })
        && let Err(error) = store
            .remember_mcp_icon(server_id.into(), config, icon)
            .await
    {
        tracing::debug!(%error, "Could not save artwork from the MCP handshake");
    }
    Ok(tools
        .into_iter()
        .map(|tool| tool.name.into_owned())
        .collect())
}

/// Test Connection and the Work loader share discovery. Work can keep the
/// initialized connection to execute tools later in the same session.
pub(crate) async fn discover_and_register(
    store: &ConfigStore,
    server_id: &str,
    config: &McpServerConfig,
) -> Result<(Client, Vec<Tool>, PermissionsConfig), String> {
    let client = connect(store, server_id, config).await?;
    let tools = discover(&client).await?;
    let names = tools
        .iter()
        .map(|tool| tool.name.to_string())
        .collect::<BTreeSet<_>>();
    if names.len() != tools.len() || names.contains("") {
        return Err("The MCP server returned empty or duplicate tool names.".into());
    }
    let permissions = register(store, server_id, config, names)
        .await
        .map_err(|err| err.to_string())?;
    Ok((client, tools, permissions))
}

async fn register(
    store: &ConfigStore,
    server_id: &str,
    expected: &McpServerConfig,
    names: BTreeSet<String>,
) -> crate::error::Result<PermissionsConfig> {
    let mcp_path = store.paths().mcp_json();
    let permissions_path = store.paths().permissions_json();
    // Perform the network work before acquiring either file lock. Recheck the
    // settings so a slow probe cannot resurrect a deleted or edited connector.
    let mcp_guard = store.locks().lock_for(&mcp_path).lock_owned().await;
    let permission_guard = store.locks().lock_for(&permissions_path).lock_owned().await;
    let expected = expected.clone();
    let server_id = server_id.to_owned();
    tokio::task::spawn_blocking(move || {
        let (_mcp_guard, _permission_guard) = (mcp_guard, permission_guard);
        let current: McpConfig = read_json_sync(&mcp_path)?;
        if current.servers.get(&server_id) != Some(&expected) {
            return Err(OperonError::Validation(
                "The connector changed during discovery. Please retry.".into(),
            ));
        }
        let mut permissions: PermissionsConfig = read_json_sync(&permissions_path)?;
        let mut changed = !permissions.mcp_tools.servers.contains_key(&server_id);
        let group = permissions
            .mcp_tools
            .servers
            .entry(server_id)
            .or_insert_with(|| ToolGroupPolicy {
                mode: PermissionGroupMode::AskAll,
                tools: Default::default(),
            });
        for name in names {
            let key = permission_key(&name);
            // Preserve existing rules, including tools temporarily absent from a
            // server's catalog. New tools inherit the group's effective policy.
            let decision = group.effective_decision(&key);
            if let std::collections::btree_map::Entry::Vacant(entry) =
                group.tools.entry(key.into_owned())
            {
                entry.insert(decision);
                changed = true;
            }
        }
        if changed {
            atomic_write_json(&permissions_path, &permissions)?;
        }
        Ok(permissions)
    })
    .await
    .map_err(|err| OperonError::Session(format!("MCP registry update failed: {err}")))?
}
