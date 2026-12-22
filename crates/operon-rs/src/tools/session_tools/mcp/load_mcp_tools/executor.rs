//! Work session MCP connections and the exact routing table behind model tool names.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use rmcp::model::{CallToolRequestParams, Tool};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::config::ConfigStore;
use crate::config::schema::{McpServerConfig, PermissionPolicyDecision, PermissionsConfig};
use crate::context::types::LoadedTool;
use crate::policy::evaluator::mcp_tool_decision;

use crate::mcp::client::{Client, request};
use crate::mcp::registry::discover_and_register;

struct LoadedServer {
    config: McpServerConfig,
    client: Client,
    tools: BTreeMap<String, Tool>,
}

/// Keeps the MCP transports alive across turns of a Work session.
#[derive(Default)]
pub struct TurnMcp {
    servers: BTreeMap<String, Arc<LoadedServer>>,
}

impl std::fmt::Debug for TurnMcp {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_list().entries(self.servers.keys()).finish()
    }
}

impl TurnMcp {
    /// The send handler can reuse the selected server while validating a slash
    /// command, without copying unrelated routes or locking during network I/O.
    pub fn selected(&self, server_id: &str) -> Self {
        Self {
            servers: self
                .servers
                .get_key_value(server_id)
                .map(|(id, server)| (id.clone(), Arc::clone(server)))
                .into_iter()
                .collect(),
        }
    }

    pub(crate) fn retain_selected(&mut self, ids: &BTreeSet<String>) {
        self.servers.retain(|id, _| ids.contains(id));
    }

    pub(crate) fn extend(&mut self, other: Self) {
        self.servers.extend(other.servers);
    }

    pub(crate) fn remember_in(&self, ids: &mut BTreeSet<String>) {
        ids.extend(self.servers.keys().cloned());
    }

    /// Restore saved choices, checking the current settings on every resume.
    /// An unavailable connector doesn't prevent the user from continuing the chat.
    pub(crate) async fn restore(&mut self, store: &ConfigStore, ids: &BTreeSet<String>) {
        for id in ids {
            if let Err(error) = self.load(store, id).await {
                self.servers.remove(id);
                tracing::debug!(server_id = %id, %error, "Could not restore session MCP server");
            }
        }
    }

    pub(crate) async fn execute(
        &mut self,
        store: &ConfigStore,
        input: &Value,
    ) -> Result<String, String> {
        let args: super::args::LoadArgs = serde_json::from_value(input.clone()).map_err(
            |_| "Provide exactly one string field, server_id. Use list_mcp to find its value.",
        )?;
        self.load(store, &args.server_id).await
    }

    /// Open and register exactly one server. A failed load leaves the registry intact.
    pub async fn load(&mut self, store: &ConfigStore, server_id: &str) -> Result<String, String> {
        let mut permissions = store
            .load_permissions()
            .await
            .map_err(|err| err.to_string())?;
        if !permissions.tools_enabled {
            return Err("Work tools are disabled in permissions.".into());
        }
        let config = get_enabled_server(store, server_id).await?;
        if self
            .servers
            .get(server_id)
            .is_none_or(|server| server.config != config || server.client.is_closed())
        {
            let (client, tools, updated) = discover_and_register(store, server_id, &config).await?;
            permissions = updated;
            super::super::list_mcp::executor::remember(store, server_id, &config, &client);
            if !permissions.tools_enabled {
                return Err("Work tools were disabled during discovery.".into());
            }
            let mut registered = BTreeMap::new();
            for tool in tools {
                let name = model_name(server_id, &tool.name);
                if registered.insert(name, tool).is_some() {
                    return Err("The MCP server returned duplicate tool names.".into());
                }
            }
            self.servers.insert(
                server_id.into(),
                Arc::new(LoadedServer {
                    config,
                    client,
                    tools: registered,
                }),
            );
        }
        let names = self.servers[server_id]
            .tools
            .iter()
            .filter(|(_, tool)| {
                mcp_tool_decision(&permissions, server_id, &tool.name)
                    != PermissionPolicyDecision::Deny
            })
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>();
        Ok(super::output::format(server_id, &names))
    }

    /// Recheck live permissions before each model request.
    pub(crate) fn definitions<'a>(
        &'a self,
        permissions: &'a PermissionsConfig,
    ) -> impl Iterator<Item = LoadedTool> + 'a {
        self.servers.iter().flat_map(move |(id, server)| {
            server.tools.iter().filter_map(move |(name, tool)| {
                let permission = mcp_tool_decision(permissions, id, &tool.name);
                (permission != PermissionPolicyDecision::Deny).then(|| LoadedTool {
                    name: name.clone(),
                    source: format!("mcp:{id}"),
                    permission,
                    description: tool.description.as_deref().unwrap_or_default().to_owned(),
                    input_schema: Value::Object((*tool.input_schema).clone()),
                })
            })
        })
    }

    pub(crate) fn route(&self, name: &str) -> Option<(&str, &str)> {
        self.servers.iter().find_map(|(id, server)| {
            server
                .tools
                .get(name)
                .map(|tool| (id.as_str(), tool.name.as_ref()))
        })
    }

    pub(crate) async fn call(
        &self,
        store: &ConfigStore,
        name: &str,
        input: &Value,
    ) -> Result<(String, bool), String> {
        let (id, original_name) = self
            .route(name)
            .ok_or("Load this MCP tool's server before calling it.")?;
        let server = &self.servers[id];
        if get_enabled_server(store, id).await? != server.config {
            return Err("The MCP server configuration changed. Reload it before retrying.".into());
        }
        let args = input
            .as_object()
            .ok_or("MCP tool arguments must be a JSON object.")?;
        let params =
            CallToolRequestParams::new(original_name.to_owned()).with_arguments(args.clone());
        let result = request("tool call", server.client.call_tool(params)).await?;
        let is_error = result.is_error.unwrap_or(false);
        // Preserve structured results and non-text content in the raw-text contract.
        let content = if result.structured_content.is_none()
            && result.content.iter().all(|item| item.as_text().is_some())
        {
            result
                .content
                .iter()
                .filter_map(|item| item.as_text())
                .map(|item| item.text.as_str())
                .collect::<Vec<_>>()
                .join("\n")
        } else {
            serde_json::to_string(&result).map_err(|_| "Could not encode the MCP tool result.")?
        };
        Ok((content, is_error))
    }
}

async fn get_enabled_server(store: &ConfigStore, id: &str) -> Result<McpServerConfig, String> {
    store
        .load_mcp()
        .await
        .map_err(|err| err.to_string())?
        .servers
        .remove(id)
        .filter(|server| {
            server.enabled && server.transport != crate::config::schema::McpTransport::Skills
        })
        .ok_or_else(|| {
            format!(
                "MCP server '{id}' is unknown or disabled. Check list_mcp or Connector Settings."
            )
        })
}

pub(super) fn model_name(id: &str, tool: &str) -> String {
    let name = format!("mcp__{id}__{tool}");
    // Keep ordinary names readable and use a disjoint namespace for pairs that
    // would be ambiguous or invalid under providers' function name constraints.
    if !id.is_empty()
        && !id.starts_with('_')
        && !id.ends_with('_')
        && !id.contains("__")
        && !tool.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    {
        return name;
    }
    let mut hash = Sha256::new();
    hash.update((id.len() as u64).to_le_bytes());
    hash.update(id);
    hash.update(tool);
    format!("mcp____{}", URL_SAFE_NO_PAD.encode(hash.finalize()))
}
