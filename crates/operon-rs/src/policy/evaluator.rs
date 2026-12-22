//! 5-step `PermissionEvaluator` decision pipeline (`Allow` | `Ask` | `OutOfBounds` | `Deny`).
//!
//! What this file does:
//! - Implements the exact security gate defined in `docs/PERMISSION-and-TOOLS.md`:
//!   - **Step 0 (Built-in Exemptions & Host Scope):**
//!     `ask_question` always allowed; `todo_*` & turn-scoped `create_plan` allowed iff
//!     `tools_enabled == true`; `browser_*` denied on Mobile / when no `BrowserHost` exists.
//!   - **Step 1 (Master Kill Switch):** `tools_enabled == false` denies all other tools.
//!   - **Step 2 (Directory Boundary Check, `fs_tools` only):** Checks every target path
//!     against `allowed_directories` and isolates `~/.operon/memory/`.
//!   - **Step 3 (Rule Resolution):** Resolves `fs_tools`, `global_tools`, `browser_tools`,
//!     or `mcp_tools.servers.<mcp_id>`, failing closed (`Deny`) on unknown tools.
//!   - **Step 4 (Action Dispatch):** Maps resolved decision to `Allow`, `Ask`, or `Deny`.
//!
//! How it connects:
//! - Used by `tools::dispatcher::register` (filtering `loaded_tools`) and
//!   `session::runner::tool_dispatch` (runtime enforcement before tool execution).

use std::path::PathBuf;

use serde_json::Value;

use crate::config::paths::OperonPaths;
use crate::config::schema::{
    BROWSER_TOOL_NAMES, FS_TOOL_NAMES, GLOBAL_TOOL_NAMES, PermissionPolicyDecision,
    PermissionsConfig,
};

use super::path_guard::{
    PathBoundaryStatus, check_fs_path_boundary_with_extra_roots, extract_fs_tool_targets,
    resolve_fs_target_path,
};

const READ_ONLY_FS_TOOL_NAMES: &[&str] = &[
    "read_file",
    "grep_search",
    "glob_search",
    "list_dir",
    "view_media",
];

/// Result of running the 5-step `PermissionEvaluator` on a single tool invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyEvaluation {
    /// Tool is allowed to execute immediately (includes audit scope label).
    Allow {
        /// Human-readable audit scope (e.g. `"allowed_directory"`, `"global_policy"`).
        scope: &'static str,
    },
    /// Tool requires interactive Owner confirmation (`ApprovalRequired`).
    Ask {
        /// Canonical tool name.
        tool: String,
        /// Optional primary target path for display in the approval bar.
        path: Option<String>,
        /// Human-readable reason shown in the UI card.
        reason: String,
    },
    /// An `fs_tool` targeted a path outside `allowed_directories` (`OutOfBoundsDirPrompt`).
    OutOfBounds {
        /// Canonical `fs_tool` name.
        tool: String,
        /// Canonical target path that failed boundary containment.
        path: String,
        /// Suggested directory root to add if the user picks "Allow & Add to Allowlist".
        suggested_root: PathBuf,
        /// Human-readable explanation shown in the 3-choice crimson prompt.
        reason: String,
    },
    /// Tool is blocked by policy (either configuration `"deny"`, `tools_enabled == false`,
    /// memory isolation, or an unknown/invalid tool).
    Deny {
        /// Diagnostic reason embedded into `DENIED BY POLICY`.
        reason: String,
    },
}

/// Evaluates static rule lookup (Step 0 + Step 1 + Step 3) without path inspection.
///
/// Used at `session.create` time to decide which tools appear in `initial_snapshot.loaded_tools`
/// (tools resolving to `Deny` are omitted so the LLM never wastes context on blocked tools).
#[must_use]
pub fn static_tool_decision(
    permissions: &PermissionsConfig,
    tool_name: &str,
) -> PermissionPolicyDecision {
    if tool_name == "ask_question" {
        return PermissionPolicyDecision::Allow;
    }

    if !permissions.tools_enabled {
        return PermissionPolicyDecision::Deny;
    }

    if matches!(tool_name, "todo_create" | "todo_update" | "todo_list") {
        return PermissionPolicyDecision::Allow;
    }

    // `create_plan` is turn-scoped (only injected on `/plan` turns), never statically loaded.
    if tool_name == "create_plan" {
        return PermissionPolicyDecision::Deny;
    }

    if is_fs_tool(tool_name) {
        return permissions.fs_tools.effective_decision(tool_name);
    }

    if is_global_tool(tool_name) {
        return permissions.global_tools.effective_decision(tool_name);
    }

    if is_browser_tool(tool_name) {
        #[cfg(any(target_os = "android", target_os = "ios"))]
        return PermissionPolicyDecision::Deny;
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        return permissions
            .browser_tools
            .as_ref()
            .map_or(PermissionPolicyDecision::Deny, |grp| {
                grp.effective_decision(tool_name)
            });
    }

    // Check MCP tools formatted as `mcp:<server_id>:<tool>` or `<server_id>/<tool>` if present.
    if let Some((server_id, mcp_tool)) = parse_mcp_tool_ref(tool_name)
        && let Some(server_policy) = permissions.mcp_tools.servers.get(server_id)
    {
        return server_policy.effective_decision(mcp_tool);
    }

    // Fail closed for any unrecognized tool name.
    PermissionPolicyDecision::Deny
}

/// Runs the complete 5-step `PermissionEvaluator` gate for a Work/Connector tool call.
#[must_use]
pub fn evaluate_tool_call(
    paths: &OperonPaths,
    permissions: &PermissionsConfig,
    workspace_dir: Option<&str>,
    plan_mode: bool,
    browser_host_available: bool,
    tool_name: &str,
    input: &Value,
) -> PolicyEvaluation {
    evaluate_tool_call_with_skills(
        paths,
        permissions,
        workspace_dir,
        plan_mode,
        browser_host_available,
        &[],
        tool_name,
        input,
    )
}

/// Runs the complete 5-step `PermissionEvaluator` gate while allowing **read-only**
/// `fs_tools` inside verified enabled connector skill directories.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn evaluate_tool_call_with_skills(
    paths: &OperonPaths,
    permissions: &PermissionsConfig,
    workspace_dir: Option<&str>,
    plan_mode: bool,
    browser_host_available: bool,
    readonly_skill_dirs: &[PathBuf],
    tool_name: &str,
    input: &Value,
) -> PolicyEvaluation {
    // Step 0: Built-in Exemptions & Host Scope
    if tool_name == "ask_question" {
        return PolicyEvaluation::Allow {
            scope: "builtin_exempt",
        };
    }

    if matches!(tool_name, "todo_create" | "todo_update" | "todo_list") {
        return if permissions.tools_enabled {
            PolicyEvaluation::Allow {
                scope: "session_builtin",
            }
        } else {
            PolicyEvaluation::Deny {
                reason: "`tools_enabled` is false in permissions.json.".to_string(),
            }
        };
    }

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    if matches!(tool_name, "list_mcp" | "load_mcp_tools") && permissions.tools_enabled {
        return PolicyEvaluation::Allow {
            scope: "session_builtin",
        };
    }

    if tool_name == "create_plan" {
        if !permissions.tools_enabled {
            return PolicyEvaluation::Deny {
                reason: "`tools_enabled` is false in permissions.json.".to_string(),
            };
        }
        if !plan_mode {
            return PolicyEvaluation::Deny {
                reason: "`create_plan` is only available when `/plan` mode is active on the current prompt.".to_string(),
            };
        }
        return PolicyEvaluation::Allow {
            scope: "plan_mode_turn",
        };
    }

    if is_browser_tool(tool_name) && !browser_host_available {
        return PolicyEvaluation::Deny {
            reason: "No BrowserHost backend is available on this host surface.".to_string(),
        };
    }

    // Step 1: Master Kill Switch
    if !permissions.tools_enabled {
        return PolicyEvaluation::Deny {
            reason: "`tools_enabled` is false in permissions.json.".to_string(),
        };
    }

    // Step 2: Directory Boundary Check (`fs_tools`, plus optional `cwd` on `run_command`)
    let mut primary_display_path: Option<String> = None;
    let boundary_targets = if is_fs_tool(tool_name) {
        let (targets, is_dir_tool) = extract_fs_tool_targets(tool_name, input);
        if targets.is_empty() {
            // Let tool argument validator report the clean missing-field 3-part error.
            return evaluate_step_3_and_4(permissions, tool_name, None);
        }
        Some((targets, is_dir_tool))
    } else if tool_name == "run_command" {
        input
            .get("cwd")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|cwd| (vec![cwd.to_string()], true))
    } else {
        None
    };

    if let Some((targets, is_dir_tool)) = boundary_targets {
        for raw_target in targets {
            let resolved = match resolve_fs_target_path(paths, workspace_dir, &raw_target) {
                Ok(p) => p,
                Err(_) => {
                    // Preserve tool-level validation errors (e.g. missing workspace_dir on relative path)
                    // rather than falsely prompting OutOfBounds.
                    continue;
                }
            };

            if primary_display_path.is_none() {
                primary_display_path = Some(resolved.display().to_string());
            }

            let extra_roots = if is_read_only_fs_tool(tool_name) {
                readonly_skill_dirs
            } else {
                &[]
            };
            match check_fs_path_boundary_with_extra_roots(
                paths,
                &resolved,
                &permissions.allowed_directories,
                extra_roots,
                is_dir_tool,
            ) {
                Ok(PathBoundaryStatus::Allowed) => {}
                Ok(PathBoundaryStatus::MemoryIsolated {
                    canonical_target, ..
                }) => {
                    return PolicyEvaluation::Deny {
                        reason: format!(
                            "Direct fs_tools access to '{}' inside ~/.operon/memory/ is blocked unless explicitly allowlisted. Use memory_* tools (`memory_list`, `memory_read`, `memory_search`, `memory_write`, `memory_edit`) instead.",
                            canonical_target.display()
                        ),
                    };
                }
                Ok(PathBoundaryStatus::OutOfBounds {
                    canonical_target,
                    suggested_root,
                }) => {
                    return PolicyEvaluation::OutOfBounds {
                        tool: tool_name.to_string(),
                        path: canonical_target.display().to_string(),
                        suggested_root,
                        reason: "Path is outside `allowed_directories` in ~/.operon/config/permissions.json.".to_string(),
                    };
                }
                Err(err) => {
                    return PolicyEvaluation::Deny {
                        reason: format!("Failed to verify directory boundary: {err}"),
                    };
                }
            }
        }
    }

    // Step 3 & Step 4: Rule Resolution & Action Dispatch
    evaluate_step_3_and_4(permissions, tool_name, primary_display_path)
}

/// Executes Steps 3 & 4 (`Rule Resolution` -> `Action Dispatch`), also called directly
/// after an `OutOfBoundsDirPrompt` resolves to `AllowOnce` or `AllowAndAdd`.
#[must_use]
pub fn evaluate_step_3_and_4(
    permissions: &PermissionsConfig,
    tool_name: &str,
    display_path: Option<String>,
) -> PolicyEvaluation {
    if !permissions.tools_enabled {
        return PolicyEvaluation::Deny {
            reason: "`tools_enabled` is false in permissions.json.".to_string(),
        };
    }

    evaluate_decision(
        static_tool_decision(permissions, tool_name),
        tool_name,
        display_path,
    )
}

/// Resolve the permission using the original server and tool IDs from the turn registry.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(crate) fn mcp_tool_decision(
    permissions: &PermissionsConfig,
    server: &str,
    tool: &str,
) -> PermissionPolicyDecision {
    if permissions.tools_enabled {
        permissions
            .mcp_tools
            .servers
            .get(server)
            .map_or(PermissionPolicyDecision::Deny, |group| {
                group.effective_decision(&crate::mcp::registry::permission_key(tool))
            })
    } else {
        PermissionPolicyDecision::Deny
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(crate) fn evaluate_mcp_call(
    permissions: &PermissionsConfig,
    name: &str,
    route: Option<(&str, &str)>,
) -> PolicyEvaluation {
    let decision = route.map_or(PermissionPolicyDecision::Deny, |(server, tool)| {
        mcp_tool_decision(permissions, server, tool)
    });
    evaluate_decision(decision, name, None)
}

fn evaluate_decision(
    decision: PermissionPolicyDecision,
    tool_name: &str,
    display_path: Option<String>,
) -> PolicyEvaluation {
    match decision {
        PermissionPolicyDecision::Allow => PolicyEvaluation::Allow {
            scope: if is_fs_tool(tool_name) {
                "allowed_directory"
            } else {
                "global_policy"
            },
        },
        PermissionPolicyDecision::Ask => PolicyEvaluation::Ask {
            tool: tool_name.to_string(),
            path: display_path,
            reason: format!(
                "Tool '{tool_name}' is configured as 'ask' in ~/.operon/config/permissions.json."
            ),
        },
        PermissionPolicyDecision::Deny => PolicyEvaluation::Deny {
            reason: format!("'{tool_name}' resolved to 'deny' in permissions.json."),
        },
    }
}

/// Returns `true` if `tool_name` belongs to `fs_tools`.
#[must_use]
pub fn is_fs_tool(tool_name: &str) -> bool {
    FS_TOOL_NAMES.contains(&tool_name)
}

/// Returns `true` if `tool_name` is a non-mutating `fs_tools` operation permitted
/// inside enabled connector skill directories.
#[must_use]
pub fn is_read_only_fs_tool(tool_name: &str) -> bool {
    READ_ONLY_FS_TOOL_NAMES.contains(&tool_name)
}

/// Returns `true` if `tool_name` belongs to `global_tools`.
#[must_use]
pub fn is_global_tool(tool_name: &str) -> bool {
    GLOBAL_TOOL_NAMES.contains(&tool_name)
}

/// Returns `true` if `tool_name` belongs to `browser_tools`.
#[must_use]
pub fn is_browser_tool(tool_name: &str) -> bool {
    BROWSER_TOOL_NAMES.contains(&tool_name)
}

fn parse_mcp_tool_ref(tool_name: &str) -> Option<(&str, &str)> {
    if let Some(rest) = tool_name.strip_prefix("mcp:") {
        return rest.split_once(':');
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::bootstrap_operon_dir;
    use crate::config::schema::PermissionGroupMode;
    use serde_json::json;
    use uuid::Uuid;

    struct TempEnv(PathBuf, OperonPaths);
    impl TempEnv {
        fn new(label: &str) -> Self {
            let root = std::env::temp_dir().join(format!("operon-eval-{label}-{}", Uuid::new_v4()));
            let paths = OperonPaths::from_root(&root);
            bootstrap_operon_dir(&paths).unwrap();
            Self(root, paths)
        }
    }
    impl Drop for TempEnv {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn enforces_step0_exemptions_and_master_kill_switch() {
        let env = TempEnv::new("kill");
        let perms = PermissionsConfig {
            tools_enabled: false,
            ..PermissionsConfig::default()
        };

        // ask_question stays allowed even when tools_enabled == false
        assert!(matches!(
            evaluate_tool_call(
                &env.1,
                &perms,
                None,
                false,
                false,
                "ask_question",
                &json!({})
            ),
            PolicyEvaluation::Allow { .. }
        ));

        // todo_* and normal tools deny when tools_enabled == false
        assert!(matches!(
            evaluate_tool_call(
                &env.1,
                &perms,
                None,
                false,
                false,
                "todo_create",
                &json!({})
            ),
            PolicyEvaluation::Deny { .. }
        ));
        assert!(matches!(
            evaluate_tool_call(
                &env.1,
                &perms,
                None,
                false,
                false,
                "read_file",
                &json!({"path": "a.txt"})
            ),
            PolicyEvaluation::Deny { .. }
        ));
    }

    #[test]
    fn gates_create_plan_to_plan_mode_and_denies_browser_without_host() {
        let env = TempEnv::new("plan-browser");
        let perms = PermissionsConfig::default();

        assert!(matches!(
            evaluate_tool_call(
                &env.1,
                &perms,
                None,
                false,
                false,
                "create_plan",
                &json!({})
            ),
            PolicyEvaluation::Deny { .. }
        ));
        assert!(matches!(
            evaluate_tool_call(&env.1, &perms, None, true, false, "create_plan", &json!({})),
            PolicyEvaluation::Allow { .. }
        ));
        assert!(matches!(
            evaluate_tool_call(
                &env.1,
                &perms,
                None,
                false,
                false,
                "browser_tabs",
                &json!({})
            ),
            PolicyEvaluation::Deny { .. }
        ));
    }

    #[test]
    fn step2_checks_oob_and_memory_isolation_before_step3_rules() {
        let env = TempEnv::new("step2");
        let mut perms = PermissionsConfig::default();
        perms.fs_tools.mode = PermissionGroupMode::AllowAll;

        let ext = std::env::temp_dir().join(format!("operon-ext-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&ext).unwrap();

        // Even with fs_tools = allow_all, out-of-bounds triggers OutOfBoundsDirPrompt!
        let oob = evaluate_tool_call(
            &env.1,
            &perms,
            Some(&ext.to_string_lossy()),
            false,
            false,
            "read_file",
            &json!({ "path": "secret.txt" }),
        );
        assert!(matches!(oob, PolicyEvaluation::OutOfBounds { .. }));

        // Memory access via fs_tools is blocked by isolation.
        let mem = evaluate_tool_call(
            &env.1,
            &perms,
            Some("~/.operon/workspace"),
            false,
            false,
            "read_file",
            &json!({ "path": "../memory/SOUL.md" }),
        );
        assert!(matches!(mem, PolicyEvaluation::Deny { .. }));

        // `run_command` with `cwd` enforces the same allowlist and memory boundaries.
        let oob_cmd = evaluate_tool_call(
            &env.1,
            &perms,
            Some(&ext.to_string_lossy()),
            false,
            false,
            "run_command",
            &json!({ "command": "echo hi", "cwd": "." }),
        );
        assert!(matches!(oob_cmd, PolicyEvaluation::OutOfBounds { .. }));

        let mem_cmd = evaluate_tool_call(
            &env.1,
            &perms,
            Some("~/.operon/workspace"),
            false,
            false,
            "run_command",
            &json!({ "command": "echo hi", "cwd": "../memory" }),
        );
        assert!(matches!(mem_cmd, PolicyEvaluation::Deny { .. }));

        let _ = std::fs::remove_dir_all(&ext);
    }

    #[test]
    fn readonly_skill_roots_allow_read_tools_only_and_preserve_parent_and_write_blocks() {
        let env = TempEnv::new("skills-policy");
        let mut perms = PermissionsConfig::default();
        perms.fs_tools.mode = PermissionGroupMode::AllowAll;

        let install_root = env.1.root().join("mcp").join("installed").join("bundle-1");
        let skill_dir = install_root.join("skills").join("demo");
        std::fs::create_dir_all(skill_dir.join("templates")).unwrap();
        let skill_md = skill_dir.join("SKILL.md");
        std::fs::write(&skill_md, "# Demo").unwrap();
        let secret_env = install_root.join(".env");
        std::fs::write(&secret_env, "KEY=SECRET").unwrap();

        let canon_skill_dir =
            crate::policy::path_guard::canonicalize_with_ancestor(&skill_dir).unwrap();
        let extra = vec![canon_skill_dir];

        for tool in [
            "read_file",
            "grep_search",
            "glob_search",
            "list_dir",
            "view_media",
        ] {
            let target = if matches!(tool, "list_dir" | "glob_search" | "grep_search") {
                skill_dir.to_string_lossy().into_owned()
            } else {
                skill_md.to_string_lossy().into_owned()
            };
            let res = evaluate_tool_call_with_skills(
                &env.1,
                &perms,
                None,
                false,
                false,
                &extra,
                tool,
                &json!({ "path": target }),
            );
            assert!(
                matches!(res, PolicyEvaluation::Allow { .. }),
                "{tool} should be allowed inside skill dir, got {res:?}"
            );
        }

        // Mutating tools stay OutOfBounds inside skill directories.
        for tool in ["write_file", "edit_file"] {
            let res = evaluate_tool_call_with_skills(
                &env.1,
                &perms,
                None,
                false,
                false,
                &extra,
                tool,
                &json!({ "path": skill_md.to_string_lossy() }),
            );
            assert!(
                matches!(res, PolicyEvaluation::OutOfBounds { .. }),
                "{tool} must remain OutOfBounds inside skill dir, got {res:?}"
            );
        }

        // Traversal out of skill dir into parent bundle `.env` stays OutOfBounds.
        let escape = evaluate_tool_call_with_skills(
            &env.1,
            &perms,
            None,
            false,
            false,
            &extra,
            "read_file",
            &json!({ "path": format!("{}/../../.env", skill_dir.display()) }),
        );
        assert!(matches!(escape, PolicyEvaluation::OutOfBounds { .. }));

        // Explicit `deny` in permissions.fs_tools still wins.
        perms.fs_tools.mode = PermissionGroupMode::Custom;
        perms
            .fs_tools
            .tools
            .insert("read_file".into(), PermissionPolicyDecision::Deny);
        let denied = evaluate_tool_call_with_skills(
            &env.1,
            &perms,
            None,
            false,
            false,
            &extra,
            "read_file",
            &json!({ "path": skill_md.to_string_lossy() }),
        );
        assert!(matches!(denied, PolicyEvaluation::Deny { .. }));
    }
}
