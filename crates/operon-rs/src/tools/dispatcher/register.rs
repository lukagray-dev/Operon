//! Tool schema registry building `initial_snapshot.loaded_tools`.
//!
//! What this file does:
//! - Registers canonical `LoadedTool` definitions (`web_search`, `web_fetch`, `ask_question`)
//!   with cross-provider schemas (no `oneOf` or `default` keys).
//! - Filters registered tools by `SessionMode`:
//!   - `Research`: unconditionally loads `web_search`, `web_fetch`, and `ask_question` (`Allow`).
//!   - `Work`: in Phase 4 loads `ask_question` (`Allow`) only (`fs_tools`, `global_tools`,
//!     `browser_tools`, and `PermissionEvaluator` arrive in Phases 5–6).

use crate::config::schema::{PermissionPolicyDecision, PermissionsConfig, SessionMode};
use crate::context::types::LoadedTool;
use crate::tools::session_tools::ask_question;
use crate::tools::web::{web_fetch, web_search};

/// Builds the [`LoadedTool`] definition for `web_search`.
#[must_use]
pub fn web_search_loaded_tool(permission: PermissionPolicyDecision) -> LoadedTool {
    LoadedTool {
        name: "web_search".to_string(),
        source: "builtin".to_string(),
        permission,
        description: web_search::args::tool_description().to_string(),
        input_schema: web_search::args::tool_input_schema(),
    }
}

/// Builds the [`LoadedTool`] definition for `web_fetch`.
#[must_use]
pub fn web_fetch_loaded_tool(permission: PermissionPolicyDecision) -> LoadedTool {
    LoadedTool {
        name: "web_fetch".to_string(),
        source: "builtin".to_string(),
        permission,
        description: web_fetch::args::tool_description().to_string(),
        input_schema: web_fetch::args::tool_input_schema(),
    }
}

/// Builds the [`LoadedTool`] definition for `ask_question`.
#[must_use]
pub fn ask_question_loaded_tool() -> LoadedTool {
    LoadedTool {
        name: "ask_question".to_string(),
        source: "builtin".to_string(),
        permission: PermissionPolicyDecision::Allow,
        description: ask_question::args::tool_description().to_string(),
        input_schema: ask_question::args::tool_input_schema(),
    }
}

/// Builds the `initial_snapshot.loaded_tools` list for a newly created session.
///
/// - **AI Research (`mode == "research"`):** Always bypasses `permissions.json` and
///   unconditionally loads `web_search`, `web_fetch`, and `ask_question` with `Allow`.
/// - **Operon Work (`mode == "work"`):** Loads `ask_question` (always allowed even when
///   `tools_enabled == false`) until Phase 5 adds `PermissionEvaluator` and Work tools.
#[must_use]
pub fn build_loaded_tools_for_session(
    mode: SessionMode,
    _permissions: &PermissionsConfig,
) -> Vec<LoadedTool> {
    match mode {
        SessionMode::Research => vec![
            web_search_loaded_tool(PermissionPolicyDecision::Allow),
            web_fetch_loaded_tool(PermissionPolicyDecision::Allow),
            ask_question_loaded_tool(),
        ],
        SessionMode::Work => vec![ask_question_loaded_tool()],
    }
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
    fn research_mode_loads_web_tools_and_ask_question_without_forbidden_schema_keys() {
        let perms = PermissionsConfig {
            tools_enabled: false,
            ..PermissionsConfig::default()
        };

        // Research mode ignores `permissions.json` (`tools_enabled = false`) and loads all 3 tools.
        let res_tools = build_loaded_tools_for_session(SessionMode::Research, &perms);
        let names: Vec<&str> = res_tools.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, vec!["web_search", "web_fetch", "ask_question"]);
        assert!(res_tools
            .iter()
            .all(|t| t.permission == PermissionPolicyDecision::Allow));

        for tool in &res_tools {
            assert!(
                !contains_forbidden_schema_key(&tool.input_schema),
                "schema for '{}' must not contain oneOf or default",
                tool.name
            );
        }

        // Work mode keeps `loaded_tools` limited to `ask_question` until Phase 5.
        let work_tools = build_loaded_tools_for_session(SessionMode::Work, &perms);
        let work_names: Vec<&str> = work_tools.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(work_names, vec!["ask_question"]);
    }
}
