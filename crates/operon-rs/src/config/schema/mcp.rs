//! Schema for `~/.operon/config/mcp.json` (stdio command/args/env and HTTP MCP server definitions).
//!
//! How it connects:
//! - Read by `mcp::client` on startup/settings change to connect servers and register tools.
//! - Matches `McpConfig` in `apps/ui/src/ts/shared/types.ts` 1:1.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Current schema version for `config/mcp.json`.
pub const MCP_SCHEMA_VERSION: u32 = 1;

/// Default filtered MCP Registry catalog (O-Hub static GitHub Pages index).
pub const DEFAULT_REGISTRY_URL: &str = "https://lukagray-dev.github.io/O-Hub/v0.1/meta.json";

/// Default Git marketplace backing O-Hub skill/plugin repository inspection.
pub const DEFAULT_MARKETPLACE_SOURCE: &str = "lukagray-dev/O-Hub";

/// Official upstream MCP Registry v0.1 endpoint (selectable as a built-in source).
pub const OFFICIAL_REGISTRY_URL: &str = "https://registry.modelcontextprotocol.io/v0.1/servers";

/// Backing format for a saved marketplace or registry source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum McpMarketplaceKind {
    /// Git repository or local folder containing `marketplace.json`.
    Git,
    /// HTTP MCP Registry API (`/v0.1/servers`) or O-Hub static registry (`meta.json`).
    Registry,
}

/// Transport mechanism used to connect to an MCP server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum McpTransport {
    /// Local subprocess speaking JSON-RPC over stdin/stdout.
    Stdio,
    /// Remote or local HTTP MCP endpoint.
    Http,
    /// Skills-only connector with no MCP server connection.
    Skills,
}

fn default_true() -> bool {
    true
}

/// Discovered skill directory bundled with an installed MCP connector.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpSkillConfig {
    /// Stable identifier within the connector (normalized skill folder name).
    pub id: String,
    /// Display name parsed from `SKILL.md` frontmatter (or folder name).
    pub name: String,
    /// Short summary parsed from `SKILL.md` frontmatter.
    pub description: String,
    /// Absolute path to the skill directory (`<install>/skills/<skill-name>`).
    pub dir: String,
    /// Absolute path to `SKILL.md`.
    pub path: String,
    /// Whether this skill is exposed to the model and readable via `fs_tools`.
    #[serde(default = "default_true")]
    pub enabled: bool,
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
    /// Optional publisher metadata used by Settings when showing this connector.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presentation: Option<McpPresentation>,
    /// Skills discovered inside this connector's installed bundle or package.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<McpSkillConfig>,
}

/// Display information saved with an imported connector. Older and custom
/// connectors can rely on their ID and connection settings.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpPresentation {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub website: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    /// Publisher artwork as an HTTPS URL or bounded inline image.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

/// A configured plugin catalog or MCP Registry source. This records preferences only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpMarketplaceSource {
    /// GitHub shorthand, a Git URL, a local marketplace root, or an HTTPS Registry URL.
    pub source: String,
    /// Explicit source kind; omitted legacy entries default to Git/local resolution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<McpMarketplaceKind>,
    /// Optional branch, tag, or commit for a Git-backed source.
    #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
    pub git_ref: Option<String>,
    /// Optional repo-relative paths that limit plugin metadata inspection.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sparse_paths: Vec<String>,
}

/// Root `~/.operon/config/mcp.json` schema.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpConfig {
    /// Schema version (`1`).
    pub version: u32,
    /// Configured MCP servers keyed by server ID (e.g., `"mcp_github"`).
    pub servers: BTreeMap<String, McpServerConfig>,
    /// Catalog sources are stored alongside servers so connector edits preserve them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marketplaces: Vec<McpMarketplaceSource>,
}

impl Default for McpConfig {
    fn default() -> Self {
        Self {
            version: MCP_SCHEMA_VERSION,
            servers: BTreeMap::new(),
            marketplaces: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marketplace_sources_roundtrip_and_are_optional_for_existing_configs() {
        let mut config: McpConfig =
            serde_json::from_value(serde_json::json!({"version": 1, "servers": {}})).unwrap();
        assert!(config.marketplaces.is_empty());
        config.marketplaces.push(McpMarketplaceSource {
            source: "owner/repo".into(),
            kind: None,
            git_ref: Some("main".into()),
            sparse_paths: vec![".agents/plugins".into(), "plugins/example".into()],
        });
        let json = serde_json::to_value(&config).unwrap();
        assert_eq!(json["marketplaces"][0]["ref"], "main");
        assert!(json["marketplaces"][0].get("kind").is_none());
        assert_eq!(serde_json::from_value::<McpConfig>(json).unwrap(), config);

        let reg: McpMarketplaceSource = serde_json::from_value(serde_json::json!({
            "source": DEFAULT_REGISTRY_URL,
            "kind": "registry"
        }))
        .unwrap();
        assert_eq!(reg.kind, Some(McpMarketplaceKind::Registry));
        assert!(reg.git_ref.is_none());
        assert!(reg.sparse_paths.is_empty());
    }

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
                presentation: Some(McpPresentation {
                    title: Some("GitHub".into()),
                    ..Default::default()
                }),
                skills: Vec::new(),
            },
        );
        let json = serde_json::to_value(&cfg).expect("serialize mcp");
        assert_eq!(json["servers"]["mcp_github"]["transport"], "stdio");
        assert!(json["servers"]["mcp_github"].get("url").is_none());

        let back: McpConfig = serde_json::from_value(json).expect("deserialize mcp");
        assert_eq!(back, cfg);
    }
}
