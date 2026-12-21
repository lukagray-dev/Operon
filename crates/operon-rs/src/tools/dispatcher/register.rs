//! Tool schema registry building `initial_snapshot.loaded_tools` and per-turn `/plan` tools.
//!
//! What this file does:
//! - Registers canonical `LoadedTool` definitions for all Phase 4 + Phase 5 built-in tools
//!   with cross-provider schemas (zero `oneOf` or `default` keys).
//! - Filters Work tools through `PermissionEvaluator` (`static_tool_decision`) so `"deny"`
//!   tools and `tools_enabled == false` modes never waste context tokens.
//! - Dynamically injects `create_plan` onto `/plan` turns via [`build_turn_tools`].

use crate::config::schema::{PermissionPolicyDecision, PermissionsConfig, SessionMode};
use crate::context::types::LoadedTool;
use crate::policy::{is_browser_tool, static_tool_decision};
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use crate::tools::browser::{
    browser_click, browser_fill, browser_navigate, browser_scroll, browser_snapshot, browser_tabs,
};
use crate::tools::fs::{
    edit_file, glob_search, grep_search, list_dir, read_file, view_media, write_file,
};
use crate::tools::memory::{
    memory_delete, memory_edit, memory_list, memory_read, memory_search, memory_write,
};
use crate::tools::session_tools::{
    ask_question, create_plan, subagent,
    todo::{todo_create, todo_list, todo_update},
};
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use crate::tools::shell::{manage_task, run_command};
use crate::tools::web::{web_fetch, web_search};

fn builtin_tool(
    name: &str,
    permission: PermissionPolicyDecision,
    description: &str,
    input_schema: serde_json::Value,
) -> LoadedTool {
    LoadedTool {
        name: name.to_string(),
        source: "builtin".to_string(),
        permission,
        description: description.to_string(),
        input_schema,
    }
}

/// Builds the [`LoadedTool`] definition for `web_search`.
#[must_use]
pub fn web_search_loaded_tool(permission: PermissionPolicyDecision) -> LoadedTool {
    builtin_tool(
        "web_search",
        permission,
        web_search::args::tool_description(),
        web_search::args::tool_input_schema(),
    )
}

/// Builds the [`LoadedTool`] definition for `web_fetch`.
#[must_use]
pub fn web_fetch_loaded_tool(permission: PermissionPolicyDecision) -> LoadedTool {
    builtin_tool(
        "web_fetch",
        permission,
        web_fetch::args::tool_description(),
        web_fetch::args::tool_input_schema(),
    )
}

/// Builds the [`LoadedTool`] definition for `ask_question`.
#[must_use]
pub fn ask_question_loaded_tool() -> LoadedTool {
    builtin_tool(
        "ask_question",
        PermissionPolicyDecision::Allow,
        ask_question::args::tool_description(),
        ask_question::args::tool_input_schema(),
    )
}

/// Builds the [`LoadedTool`] definition for `create_plan` (turn-scoped to `/plan`).
#[must_use]
pub fn create_plan_loaded_tool() -> LoadedTool {
    builtin_tool(
        "create_plan",
        PermissionPolicyDecision::Allow,
        create_plan::args::tool_description(),
        create_plan::args::tool_input_schema(),
    )
}

/// Returns every Work-mode built-in tool descriptor (including non-mobile `browser_*` tools
/// and excluding turn-scoped `create_plan`) paired with its current static permission decision.
fn work_catalog(permissions: &PermissionsConfig) -> Vec<LoadedTool> {
    #[cfg_attr(any(target_os = "android", target_os = "ios"), allow(unused_mut))]
    let mut specs: Vec<(&str, &str, serde_json::Value)> = vec![
        (
            "ask_question",
            ask_question::args::tool_description(),
            ask_question::args::tool_input_schema(),
        ),
        (
            "read_file",
            read_file::args::tool_description(),
            read_file::args::tool_input_schema(),
        ),
        (
            "list_dir",
            list_dir::args::tool_description(),
            list_dir::args::tool_input_schema(),
        ),
        (
            "glob_search",
            glob_search::args::tool_description(),
            glob_search::args::tool_input_schema(),
        ),
        (
            "grep_search",
            grep_search::args::tool_description(),
            grep_search::args::tool_input_schema(),
        ),
        (
            "write_file",
            write_file::args::tool_description(),
            write_file::args::tool_input_schema(),
        ),
        (
            "edit_file",
            edit_file::args::tool_description(),
            edit_file::args::tool_input_schema(),
        ),
        (
            "view_media",
            view_media::args::tool_description(),
            view_media::args::tool_input_schema(),
        ),
        (
            "web_search",
            web_search::args::tool_description(),
            web_search::args::tool_input_schema(),
        ),
        (
            "web_fetch",
            web_fetch::args::tool_description(),
            web_fetch::args::tool_input_schema(),
        ),
        (
            "memory_list",
            memory_list::args::tool_description(),
            memory_list::args::tool_input_schema(),
        ),
        (
            "memory_read",
            memory_read::args::tool_description(),
            memory_read::args::tool_input_schema(),
        ),
        (
            "memory_search",
            memory_search::args::tool_description(),
            memory_search::args::tool_input_schema(),
        ),
        (
            "memory_write",
            memory_write::args::tool_description(),
            memory_write::args::tool_input_schema(),
        ),
        (
            "memory_edit",
            memory_edit::args::tool_description(),
            memory_edit::args::tool_input_schema(),
        ),
        (
            "memory_delete",
            memory_delete::args::tool_description(),
            memory_delete::args::tool_input_schema(),
        ),
        (
            "todo_create",
            todo_create::args::tool_description(),
            todo_create::args::tool_input_schema(),
        ),
        (
            "todo_update",
            todo_update::args::tool_description(),
            todo_update::args::tool_input_schema(),
        ),
        (
            "todo_list",
            todo_list::args::tool_description(),
            todo_list::args::tool_input_schema(),
        ),
        (
            "subagent",
            subagent::args::tool_description(),
            subagent::args::tool_input_schema(),
        ),
    ];

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    specs.extend([
        (
            "run_command",
            run_command::args::tool_description(),
            run_command::args::tool_input_schema(),
        ),
        (
            "manage_task",
            manage_task::args::tool_description(),
            manage_task::args::tool_input_schema(),
        ),
        (
            "browser_tabs",
            browser_tabs::args::tool_description(),
            browser_tabs::args::tool_input_schema(),
        ),
        (
            "browser_navigate",
            browser_navigate::args::tool_description(),
            browser_navigate::args::tool_input_schema(),
        ),
        (
            "browser_snapshot",
            browser_snapshot::args::tool_description(),
            browser_snapshot::args::tool_input_schema(),
        ),
        (
            "browser_click",
            browser_click::args::tool_description(),
            browser_click::args::tool_input_schema(),
        ),
        (
            "browser_fill",
            browser_fill::args::tool_description(),
            browser_fill::args::tool_input_schema(),
        ),
        (
            "browser_scroll",
            browser_scroll::args::tool_description(),
            browser_scroll::args::tool_input_schema(),
        ),
    ]);

    specs
        .into_iter()
        .filter_map(|(name, desc, schema)| {
            let decision = static_tool_decision(permissions, name);
            if decision == PermissionPolicyDecision::Deny {
                None
            } else {
                Some(builtin_tool(name, decision, desc, schema))
            }
        })
        .collect()
}

/// Builds the `initial_snapshot.loaded_tools` list for a newly created session.
///
/// - **AI Research (`mode == "research"`):** Always bypasses `permissions.json` and
///   unconditionally loads `web_search`, `web_fetch`, and `ask_question` with `Allow`.
/// - **Operon Work (`mode == "work"`):**
///   - When `tools_enabled == false`, loads **only** `ask_question`.
///   - When `tools_enabled == true`, loads all `"allow"` / `"ask"` Work tools plus
///     `todo_*` and `ask_question`, omitting `"deny"` tools and turn-scoped `create_plan`.
#[must_use]
pub fn build_loaded_tools_for_session(
    mode: SessionMode,
    permissions: &PermissionsConfig,
) -> Vec<LoadedTool> {
    match mode {
        SessionMode::Research => vec![
            web_search_loaded_tool(PermissionPolicyDecision::Allow),
            web_fetch_loaded_tool(PermissionPolicyDecision::Allow),
            ask_question_loaded_tool(),
        ],
        SessionMode::Work => {
            #[allow(unused_mut)]
            let mut tools = work_catalog(permissions);
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            if permissions.tools_enabled {
                tools.extend(mcp_builtin_tools());
            }
            tools
        }
    }
}

/// Builds the active turn's tool list, dynamically appending `create_plan` when `/plan`
/// mode is active in Work mode (`tools_enabled == true`) and filtering/adding `browser_*`
/// tools based on live `BrowserHost` availability and `permissions.json`.
#[must_use]
pub fn build_turn_tools_with_host(
    base_loaded_tools: &[LoadedTool],
    mode: SessionMode,
    permissions: &PermissionsConfig,
    plan_mode: bool,
    browser_host_available: bool,
) -> Vec<LoadedTool> {
    // Older sessions also receive the current MCP built-ins and latest fs_tools
    // schemas (including migrating `read_files` -> `read_file`) when resumed.
    let mut tools = base_loaded_tools.to_vec();
    tools.retain(|tool| {
        !matches!(tool.name.as_str(), "list_mcp" | "load_mcp_tools")
            && !tool.name.starts_with("mcp__")
    });
    if mode == SessionMode::Work && permissions.tools_enabled {
        tools.retain(|tool| {
            !matches!(
                tool.name.as_str(),
                "read_files"
                    | "read_file"
                    | "list_dir"
                    | "glob_search"
                    | "grep_search"
                    | "write_file"
                    | "edit_file"
                    | "view_media"
                    | "memory_list"
                    | "memory_read"
                    | "memory_search"
                    | "memory_write"
                    | "memory_edit"
                    | "memory_delete"
                    | "run_command"
                    | "manage_task"
            )
        });
        #[cfg_attr(any(target_os = "android", target_os = "ios"), allow(unused_mut))]
        let mut refreshed_specs = vec![
            (
                "read_file",
                read_file::args::tool_description(),
                read_file::args::tool_input_schema(),
            ),
            (
                "list_dir",
                list_dir::args::tool_description(),
                list_dir::args::tool_input_schema(),
            ),
            (
                "glob_search",
                glob_search::args::tool_description(),
                glob_search::args::tool_input_schema(),
            ),
            (
                "grep_search",
                grep_search::args::tool_description(),
                grep_search::args::tool_input_schema(),
            ),
            (
                "write_file",
                write_file::args::tool_description(),
                write_file::args::tool_input_schema(),
            ),
            (
                "edit_file",
                edit_file::args::tool_description(),
                edit_file::args::tool_input_schema(),
            ),
            (
                "view_media",
                view_media::args::tool_description(),
                view_media::args::tool_input_schema(),
            ),
            (
                "memory_list",
                memory_list::args::tool_description(),
                memory_list::args::tool_input_schema(),
            ),
            (
                "memory_read",
                memory_read::args::tool_description(),
                memory_read::args::tool_input_schema(),
            ),
            (
                "memory_search",
                memory_search::args::tool_description(),
                memory_search::args::tool_input_schema(),
            ),
            (
                "memory_write",
                memory_write::args::tool_description(),
                memory_write::args::tool_input_schema(),
            ),
            (
                "memory_edit",
                memory_edit::args::tool_description(),
                memory_edit::args::tool_input_schema(),
            ),
            (
                "memory_delete",
                memory_delete::args::tool_description(),
                memory_delete::args::tool_input_schema(),
            ),
        ];
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        {
            refreshed_specs.push((
                "run_command",
                run_command::args::tool_description(),
                run_command::args::tool_input_schema(),
            ));
            refreshed_specs.push((
                "manage_task",
                manage_task::args::tool_description(),
                manage_task::args::tool_input_schema(),
            ));
        }
        for (name, desc, schema) in refreshed_specs {
            let decision = static_tool_decision(permissions, name);
            if decision != PermissionPolicyDecision::Deny {
                tools.push(builtin_tool(name, decision, desc, schema));
            }
        }
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    if mode == SessionMode::Work && permissions.tools_enabled {
        tools.extend(mcp_builtin_tools());
    }

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    if mode == SessionMode::Work && permissions.tools_enabled {
        use crate::tools::cron::{cron_create, cron_delete, cron_edit, cron_list};
        let specs = [
            (
                "cron_create",
                cron_create::args::tool_description(),
                cron_create::args::tool_input_schema(),
            ),
            (
                "cron_edit",
                cron_edit::args::tool_description(),
                cron_edit::args::tool_input_schema(),
            ),
            (
                "cron_delete",
                cron_delete::args::tool_description(),
                cron_delete::args::tool_input_schema(),
            ),
            (
                "cron_list",
                cron_list::args::tool_description(),
                cron_list::args::tool_input_schema(),
            ),
        ];
        for (name, description, schema) in specs {
            let decision = static_tool_decision(permissions, name);
            if decision != PermissionPolicyDecision::Deny {
                tools.push(builtin_tool(name, decision, description, schema));
            }
        }
    }

    if mode == SessionMode::Work {
        if !browser_host_available || !permissions.tools_enabled {
            tools.retain(|t| !is_browser_tool(&t.name));
        } else {
            // Re-evaluate live browser tool decisions so toggling settings or resuming a
            // mobile-created session on Desktop/Chrome updates available browser tools cleanly.
            tools.retain(|t| {
                !is_browser_tool(&t.name)
                    || static_tool_decision(permissions, &t.name) != PermissionPolicyDecision::Deny
            });

            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            {
                let browser_specs: [(&str, &str, serde_json::Value); 6] = [
                    (
                        "browser_tabs",
                        browser_tabs::args::tool_description(),
                        browser_tabs::args::tool_input_schema(),
                    ),
                    (
                        "browser_navigate",
                        browser_navigate::args::tool_description(),
                        browser_navigate::args::tool_input_schema(),
                    ),
                    (
                        "browser_snapshot",
                        browser_snapshot::args::tool_description(),
                        browser_snapshot::args::tool_input_schema(),
                    ),
                    (
                        "browser_click",
                        browser_click::args::tool_description(),
                        browser_click::args::tool_input_schema(),
                    ),
                    (
                        "browser_fill",
                        browser_fill::args::tool_description(),
                        browser_fill::args::tool_input_schema(),
                    ),
                    (
                        "browser_scroll",
                        browser_scroll::args::tool_description(),
                        browser_scroll::args::tool_input_schema(),
                    ),
                ];
                for (name, desc, schema) in browser_specs {
                    let decision = static_tool_decision(permissions, name);
                    if decision != PermissionPolicyDecision::Deny
                        && !tools.iter().any(|t| t.name == name)
                    {
                        tools.push(builtin_tool(name, decision, desc, schema));
                    }
                }
            }
        }
    }

    if mode == SessionMode::Work
        && permissions.tools_enabled
        && plan_mode
        && !tools.iter().any(|t| t.name == "create_plan")
    {
        tools.push(create_plan_loaded_tool());
    }
    tools
}

/// Builds the active turn's tool list without an attached `BrowserHost` backend.
#[must_use]
pub fn build_turn_tools(
    base_loaded_tools: &[LoadedTool],
    mode: SessionMode,
    permissions: &PermissionsConfig,
    plan_mode: bool,
) -> Vec<LoadedTool> {
    build_turn_tools_with_host(base_loaded_tools, mode, permissions, plan_mode, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn contains_forbidden_schema_key(value: &Value) -> bool {
        match value {
            Value::Object(map) => {
                if map.contains_key("oneOf") || map.contains_key("default") {
                    return true;
                }
                map.values().any(contains_forbidden_schema_key)
            }
            Value::Array(arr) => arr.iter().any(contains_forbidden_schema_key),
            _ => false,
        }
    }

    #[test]
    fn research_mode_ignores_permissions_and_work_filters_by_policy_and_plan_mode() {
        let disabled = PermissionsConfig {
            tools_enabled: false,
            ..PermissionsConfig::default()
        };

        // Research mode ignores `permissions.json` (`tools_enabled = false`) and loads all 3 tools.
        let res_tools = build_loaded_tools_for_session(SessionMode::Research, &disabled);
        let res_names: Vec<&str> = res_tools.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(res_names, vec!["web_search", "web_fetch", "ask_question"]);

        // Work mode with `tools_enabled = false` loads strictly `ask_question`.
        let work_disabled = build_loaded_tools_for_session(SessionMode::Work, &disabled);
        let disabled_names: Vec<&str> = work_disabled.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(disabled_names, vec!["ask_question"]);

        // Work mode with `tools_enabled = true` loads Work tools (excluding denied & create_plan).
        let mut perms = PermissionsConfig::default();
        perms
            .global_tools
            .tools
            .insert("memory_delete".into(), PermissionPolicyDecision::Deny);
        perms.global_tools.mode = crate::config::schema::PermissionGroupMode::Custom;
        perms
            .global_tools
            .tools
            .insert("run_command".into(), PermissionPolicyDecision::Allow);
        perms
            .global_tools
            .tools
            .insert("manage_task".into(), PermissionPolicyDecision::Ask);

        let work_enabled = build_loaded_tools_for_session(SessionMode::Work, &perms);
        for tool in &work_enabled {
            assert!(
                !contains_forbidden_schema_key(&tool.input_schema),
                "schema for '{}' must not contain oneOf or default",
                tool.name
            );
        }
        assert!(work_enabled.iter().any(|t| t.name == "read_file"));
        assert!(work_enabled.iter().any(|t| t.name == "run_command"));
        assert!(work_enabled.iter().any(|t| t.name == "manage_task"));
        assert!(work_enabled.iter().any(|t| t.name == "todo_create"));
        assert!(work_enabled.iter().any(|t| t.name == "browser_tabs"));
        assert!(!work_enabled.iter().any(|t| t.name == "memory_delete"));
        assert!(!work_enabled.iter().any(|t| t.name == "create_plan"));

        // Without BrowserHost, `browser_*` tools are filtered out on the turn.
        let no_browser_turn =
            build_turn_tools_with_host(&work_enabled, SessionMode::Work, &perms, false, false);
        assert!(!no_browser_turn.iter().any(|t| t.name == "browser_tabs"));

        // With BrowserHost + `/plan`, both `browser_*` and `create_plan` are present.
        let plan_turn =
            build_turn_tools_with_host(&work_enabled, SessionMode::Work, &perms, true, true);
        assert!(plan_turn.iter().any(|t| t.name == "create_plan"));
        assert!(plan_turn.iter().any(|t| t.name == "browser_snapshot"));
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn mcp_builtin_tools() -> impl Iterator<Item = LoadedTool> {
    use crate::tools::session_tools::mcp::{list_mcp, load_mcp_tools};

    [
        (
            "list_mcp",
            list_mcp::args::DESCRIPTION,
            list_mcp::args::schema(),
        ),
        (
            "load_mcp_tools",
            load_mcp_tools::args::DESCRIPTION,
            load_mcp_tools::args::schema(),
        ),
    ]
    .into_iter()
    .map(|(name, description, input_schema)| LoadedTool {
        name: name.into(),
        description: description.into(),
        input_schema,
        source: "builtin".into(),
        permission: PermissionPolicyDecision::Allow,
    })
}
