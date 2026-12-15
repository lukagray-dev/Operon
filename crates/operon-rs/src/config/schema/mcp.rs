//! Schema for `~/.operon/config/mcp.json` (stdio command/args/env and HTTP MCP server definitions).
//!
//! How it connects:
//! - Read by `mcp::client` on startup/settings change to connect servers and register tools.
//! - Matches `McpConfig` in `apps/ui/src/ts/shared/types.ts` 1:1.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Current schema version for `config/mcp.json`.
pub const MCP_SCHEMA_VERSION: u32 = 1;

/// Transport mechanism used to connect to an MCP server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum McpTransport {
    /// Local subprocess speaking JSON-RPC over stdin/stdout.
    Stdio,
    /// Remote or local HTTP MCP endpoint.
    Http,
}

/// Optional inbound listener & sender allowlist for an MCP connector in `config/mcp.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpInboundConfig {
    /// Whether inbound message notifications from this connector are processed.
    pub enabled: bool,
    /// Exact normalized sender IDs permitted to trigger Work sessions (`fail-closed`).
    pub allowlist: Vec<String>,
    /// Workspace directory bound to sessions created by this connector.
    pub workspace_dir: String,
}

/// Single MCP connector entry inside `~/.operon/config/mcp.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpServerConfig {
    /// Whether this MCP connector is active.
    pub enabled: bool,
    /// `stdio` or `http`.
    pub transport: McpTransport,
    /// Executable name or path for `stdio` servers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// Command arguments for `stdio` servers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub args: Option<Vec<String>>,
    /// Environment variables passed to `stdio` servers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub env: Option<BTreeMap<String, String>>,
    /// Endpoint URL for `http` servers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Custom HTTP headers for `http` servers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub headers: Option<BTreeMap<String, String>>,
    /// Optional inbound messaging listener configuration.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inbound: Option<McpInboundConfig>,
}

/// Root `~/.operon/config/mcp.json` schema.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpConfig {
    /// Schema version (`1`).
    pub version: u32,
    /// Configured MCP servers keyed by server ID (e.g., `"mcp_github"`).
    pub servers: BTreeMap<String, McpServerConfig>,
}

impl Default for McpConfig {
    fn default() -> Self {
        Self {
            version: MCP_SCHEMA_VERSION,
            servers: BTreeMap::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_config_roundtrips_stdio_and_http_entries() {
        let mut cfg = McpConfig::default();
        cfg.servers.insert(
            "mcp_github".into(),
            McpServerConfig {
                enabled: true,
                transport: McpTransport::Stdio,
                command: Some("npx".into()),
                args: Some(vec![
                    "-y".into(),
                    "@modelcontextprotocol/server-github".into(),
                ]),
                env: None,
                url: None,
                headers: None,
                inbound: None,
            },
        );
        let json = serde_json::to_value(&cfg).expect("serialize mcp");
        assert_eq!(json["servers"]["mcp_github"]["transport"], "stdio");
        assert!(json["servers"]["mcp_github"].get("url").is_none());

        let back: McpConfig = serde_json::from_value(json).expect("deserialize mcp");
        assert_eq!(back, cfg);
    }
}
