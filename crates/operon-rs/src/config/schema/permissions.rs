//! Schema for `~/.operon/config/permissions.json` (single-owner permission matrix).
//!
//! What this file does:
//! - Models `tools_enabled`, `allowed_directories`, `fs_tools`, `global_tools`, `browser_tools`,
//!   and `mcp_tools.servers.<mcp_id>`, with group modes (`allow_all` | `ask_all` | `deny_all` | `custom`).
//! - Uses safe conservative `ask_all` defaults on first boot (`browser_tools` omitted on mobile).
//!
//! How it connects:
//! - Evaluated by `policy::evaluator` before every tool call and populated by `mcp::registry`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Current schema version for `config/permissions.json`.
pub const PERMISSIONS_SCHEMA_VERSION: u32 = 1;

/// Default portable workspace directory pre-populated into `allowed_directories`.
pub const DEFAULT_ALLOWED_WORKSPACE: &str = "~/.operon/workspace";

/// Three-state per-tool permission decision (`allow` | `ask` | `deny`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PermissionPolicyDecision {
    /// Execute immediately without prompting.
    Allow,
    /// Suspend turn and prompt the user for confirmation.
    Ask,
    /// Block execution and return a structured `PermissionDenied` message.
    Deny,
}

/// Group-level permission preset (`allow_all` | `ask_all` | `deny_all` | `custom`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionGroupMode {
    /// Every tool in the group resolves to `"allow"`.
    AllowAll,
    /// Every tool in the group resolves to `"ask"`.
    #[default]
    AskAll,
    /// Every tool in the group resolves to `"deny"`.
    DenyAll,
    /// Consult individual tool keys in `tools`; unknown keys fail closed to `"deny"`.
    Custom,
}

/// Tool group map storing group `mode` alongside per-tool `allow` / `ask` / `deny` states.
///
/// Serializes flat as `{"mode": "custom", "read_file": "allow", ...}` matching
/// `ToolGroupPolicy` in `apps/ui/src/ts/shared/types.ts`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ToolGroupPolicy {
    /// Group preset mode (`allow_all` | `ask_all` | `deny_all` | `custom`).
    pub mode: PermissionGroupMode,
    /// Individual tool decisions keyed by canonical tool name.
    #[serde(flatten)]
    pub tools: BTreeMap<String, PermissionPolicyDecision>,
}

impl ToolGroupPolicy {
    /// Creates a policy group initialized with `mode` and explicit tool entries.
    #[must_use]
    pub fn with_mode_and_tools(
        mode: PermissionGroupMode,
        tool_names: &[&str],
        default_decision: PermissionPolicyDecision,
    ) -> Self {
        let mut tools = BTreeMap::new();
        for &name in tool_names {
            tools.insert(name.to_string(), default_decision);
        }
        Self { mode, tools }
    }

    /// Resolves the effective decision for `tool_name` (unknown tools fail closed to `Deny`
    /// when `mode == Custom`).
    #[must_use]
    pub fn effective_decision(&self, tool_name: &str) -> PermissionPolicyDecision {
        match self.mode {
            PermissionGroupMode::AllowAll => PermissionPolicyDecision::Allow,
            PermissionGroupMode::AskAll => PermissionPolicyDecision::Ask,
            PermissionGroupMode::DenyAll => PermissionPolicyDecision::Deny,
            PermissionGroupMode::Custom => self
                .tools
                .get(tool_name)
                .copied()
                .unwrap_or(PermissionPolicyDecision::Deny),
        }
    }
}

/// Per-MCP server tool permission registry under `permissions.json -> mcp_tools`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct McpToolsPolicy {
    /// Map of `<mcp_server_id>` -> [`ToolGroupPolicy`].
    pub servers: BTreeMap<String, ToolGroupPolicy>,
}

/// Root `~/.operon/config/permissions.json` schema (`docs/PERMISSION-and-TOOLS.md`).
///
/// Matches `PermissionsConfig` in `apps/ui/src/ts/shared/types.ts` 1:1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionsConfig {
    /// Schema version (`1`).
    pub version: u32,
    /// Master kill switch for all agentic tools (`ask_question` remains exempt).
    pub tools_enabled: bool,
    /// Canonical or portable `~` directory roots permitted for `fs_tools`.
    pub allowed_directories: Vec<String>,
    /// Path-dependent filesystem tools policy.
    pub fs_tools: ToolGroupPolicy,
    /// Path-independent global tools policy.
    pub global_tools: ToolGroupPolicy,
    /// Browser automation tools policy (omitted on Mobile).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub browser_tools: Option<ToolGroupPolicy>,
    /// Per-server MCP tool policies.
    pub mcp_tools: McpToolsPolicy,
}

/// Canonical `fs_tools` keys matching `FS_TOOL_DESCRIPTORS` in UI Settings.
pub const FS_TOOL_NAMES: &[&str] = &[
    "read_file",
    "write_file",
    "edit_file",
    "grep_search",
    "glob_search",
    "list_dir",
    "view_media",
];

/// Canonical `global_tools` keys matching `GLOBAL_TOOL_DESCRIPTORS` in UI Settings.
pub const GLOBAL_TOOL_NAMES: &[&str] = &[
    "web_search",
    "web_fetch",
    "run_command",
    "manage_task",
    "subagent",
    "memory_search",
    "memory_read",
    "memory_write",
    "memory_edit",
    "memory_list",
    "cron_create",
    "cron_edit",
    "cron_delete",
    "cron_list",
    "memory_delete",
];

/// Canonical `browser_tools` keys matching `BROWSER_TOOL_DESCRIPTORS` in UI Settings.
pub const BROWSER_TOOL_NAMES: &[&str] = &[
    "browser_tabs",
    "browser_navigate",
    "browser_snapshot",
    "browser_click",
    "browser_fill",
    "browser_scroll",
];

impl Default for PermissionsConfig {
    /// Seeds conservative first-boot defaults: `tools_enabled = true`,
    /// `allowed_directories = ["~/.operon/workspace"]`, and `"ask_all"` presets
    /// for `fs_tools`, `global_tools`, and (on non-mobile targets) `browser_tools`.
    fn default() -> Self {
        #[cfg(any(target_os = "android", target_os = "ios"))]
        let browser_tools = None;
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        let browser_tools = Some(ToolGroupPolicy::with_mode_and_tools(
            PermissionGroupMode::AskAll,
            BROWSER_TOOL_NAMES,
            PermissionPolicyDecision::Ask,
        ));

        Self {
            version: PERMISSIONS_SCHEMA_VERSION,
            tools_enabled: true,
            allowed_directories: vec![DEFAULT_ALLOWED_WORKSPACE.to_string()],
            fs_tools: ToolGroupPolicy::with_mode_and_tools(
                PermissionGroupMode::AskAll,
                FS_TOOL_NAMES,
                PermissionPolicyDecision::Ask,
            ),
            global_tools: ToolGroupPolicy::with_mode_and_tools(
                PermissionGroupMode::AskAll,
                GLOBAL_TOOL_NAMES,
                PermissionPolicyDecision::Ask,
            ),
            browser_tools,
            mcp_tools: McpToolsPolicy::default(),
        }
    }
}

impl PermissionsConfig {
    /// Migrates legacy tool keys in-place (currently `"read_files"` -> `"read_file"`)
    /// and ensures non-mobile hosts always expose `browser_tools` defaults (e.g., after
    /// loading or syncing a mobile-created `permissions.json`).
    /// Returns `true` if any field was updated.
    pub fn migrate_legacy_tool_names(&mut self) -> bool {
        let mut changed = false;
        if let Some(legacy_decision) = self.fs_tools.tools.remove("read_files") {
            self.fs_tools
                .tools
                .entry("read_file".to_string())
                .or_insert(legacy_decision);
            changed = true;
        }
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        if self.browser_tools.is_none() {
            self.browser_tools = Some(ToolGroupPolicy::with_mode_and_tools(
                PermissionGroupMode::AskAll,
                BROWSER_TOOL_NAMES,
                PermissionPolicyDecision::Ask,
            ));
            changed = true;
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_permissions_seed_conservative_ask_all_and_default_workspace() {
        let perms = PermissionsConfig::default();
        assert_eq!(perms.version, 1);
        assert!(perms.tools_enabled);
        assert_eq!(perms.allowed_directories, vec!["~/.operon/workspace"]);
        assert_eq!(perms.fs_tools.mode, PermissionGroupMode::AskAll);
        assert_eq!(
            perms.fs_tools.effective_decision("read_file"),
            PermissionPolicyDecision::Ask
        );
        assert_eq!(
            perms.global_tools.effective_decision("run_command"),
            PermissionPolicyDecision::Ask
        );
        assert!(perms.mcp_tools.servers.is_empty());

        let json = serde_json::to_value(&perms).expect("serialize permissions");
        assert_eq!(json["fs_tools"]["mode"], "ask_all");
        assert_eq!(json["fs_tools"]["read_file"], "ask");

        let back: PermissionsConfig = serde_json::from_value(json).expect("deserialize");
        assert_eq!(back, perms);
    }

    #[test]
    fn custom_mode_fails_closed_for_unknown_tools_and_migrates_legacy_read_files() {
        let mut group = ToolGroupPolicy {
            mode: PermissionGroupMode::Custom,
            ..Default::default()
        };
        group
            .tools
            .insert("read_file".into(), PermissionPolicyDecision::Allow);
        assert_eq!(
            group.effective_decision("read_file"),
            PermissionPolicyDecision::Allow
        );
        assert_eq!(
            group.effective_decision("unknown_tool"),
            PermissionPolicyDecision::Deny
        );

        let mut perms = PermissionsConfig::default();
        perms.fs_tools.mode = PermissionGroupMode::Custom;
        perms.fs_tools.tools.remove("read_file");
        perms
            .fs_tools
            .tools
            .insert("read_files".into(), PermissionPolicyDecision::Allow);
        assert!(perms.migrate_legacy_tool_names());
        assert!(!perms.fs_tools.tools.contains_key("read_files"));
        assert_eq!(
            perms.fs_tools.effective_decision("read_file"),
            PermissionPolicyDecision::Allow
        );

        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        {
            let mut mobile_synced = PermissionsConfig::default();
            mobile_synced.browser_tools = None;
            assert!(mobile_synced.migrate_legacy_tool_names());
            let bt = mobile_synced
                .browser_tools
                .expect("desktop must backfill browser_tools");
            assert_eq!(bt.mode, PermissionGroupMode::AskAll);
            assert_eq!(
                bt.effective_decision("browser_navigate"),
                PermissionPolicyDecision::Ask
            );
        }
    }
}
