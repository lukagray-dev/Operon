//! Human-in-the-loop approval suspension helpers, decision types, and denial banners.
//!
//! What this file does:
//! - Defines [`ApprovalDecision`] matching `"allow" | "deny" | "allow_once" | "allow_and_add"`
//!   in `apps/ui/src/ts/shared/types.ts` 1:1.
//! - Persists permanent directory allowlist additions via [`ConfigStore::add_allowed_directory`].
//! - Formats canonical 3-part `DENIED BY POLICY` and `DECLINED BY USER` error banners so the
//!   model reacts deterministically without retrying blocked operations.
//!
//! How it connects:
//! - Called by `session::runner::tool_dispatch` and `operon-bridge/src/handlers/approval.rs`.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::config::ConfigStore;
use crate::config::schema::PermissionsConfig;
use crate::error::Result;
use crate::tools::dispatcher::format_tool_error;

/// Owner response decision accepted by `approval.respond` (`docs/RPC-AND-TRANSPORTS.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalDecision {
    /// Approve a per-tool `"ask"` prompt for this single tool call.
    Allow,
    /// Decline a per-tool `"ask"` or out-of-bounds directory prompt.
    Deny,
    /// Approve a single out-of-bounds directory call without saving to `permissions.json`.
    AllowOnce,
    /// Canonicalize and append the target directory root to `permissions.json -> allowed_directories`.
    AllowAndAdd,
}

/// Persists `suggested_root` into `~/.operon/config/permissions.json -> allowed_directories`,
/// preserving any foreign-OS entries verbatim.
pub async fn persist_allowed_root(
    config: &ConfigStore,
    suggested_root: &Path,
) -> Result<PermissionsConfig> {
    let root_str = suggested_root.to_string_lossy().into_owned();
    config.add_allowed_directory(&root_str).await
}

/// Formats a terminal `DENIED BY POLICY` 3-part recovery banner (`docs/TOOLS-AND-RESEARCH.md` §1.3).
#[must_use]
pub fn format_policy_denied(tool_name: &str, reason: &str) -> String {
    format_tool_error(
        "Policy Denied",
        tool_name,
        &format!("DENIED BY POLICY: '{tool_name}' is disabled or blocked. {reason}"),
        "Policy configuration in ~/.operon/config/permissions.json prevented execution; no action ran.",
        "Do NOT retry this tool; use an alternative permitted approach or inform the user.",
    )
}

/// Formats a `DECLINED BY USER` 3-part recovery banner when the Owner rejects an `"ask"`
/// or `OutOfBoundsDirPrompt` request (`docs/TOOLS-AND-RESEARCH.md` §1.3).
#[must_use]
pub fn format_user_declined(tool_name: &str, target: Option<&str>) -> String {
    let ctx = match target.map(str::trim).filter(|s| !s.is_empty()) {
        Some(t) => format!("Target '{t}' was not accessed or modified."),
        None => "The tool was not executed and no state changed.".to_string(),
    };
    format_tool_error(
        "Permission Declined",
        tool_name,
        "DECLINED BY USER: The user declined this action.",
        &ctx,
        "Do not repeat the identical call; ask the user for guidance via `ask_question` or proceed differently.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approval_decision_roundtrips_with_typescript_wire_strings() {
        for (variant, expected) in [
            (ApprovalDecision::Allow, "\"allow\""),
            (ApprovalDecision::Deny, "\"deny\""),
            (ApprovalDecision::AllowOnce, "\"allow_once\""),
            (ApprovalDecision::AllowAndAdd, "\"allow_and_add\""),
        ] {
            let serialized = serde_json::to_string(&variant).unwrap();
            assert_eq!(serialized, expected);
            let back: ApprovalDecision = serde_json::from_str(&serialized).unwrap();
            assert_eq!(back, variant);
        }
    }

    #[test]
    fn denial_banners_follow_3_part_contract() {
        let pol = format_policy_denied("memory_delete", "Disabled in permissions.json");
        assert!(pol.contains("=== ERROR: Policy Denied (memory_delete) ==="));
        assert!(pol.contains("DENIED BY POLICY:"));
        assert!(pol.contains("How to fix:"));

        let decl = format_user_declined("run_command", Some("cargo clean"));
        assert!(decl.contains("=== ERROR: Permission Declined (run_command) ==="));
        assert!(decl.contains("DECLINED BY USER:"));
        assert!(decl.contains("ask_question"));
    }
}
