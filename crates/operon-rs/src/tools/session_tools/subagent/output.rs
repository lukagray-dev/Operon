//! Raw-text output formatting for `subagent`.

/// Formats `=== Subagent Completed (<sub_id>) ===` (`docs/TOOLS-AND-RESEARCH.md` §3.5).
#[must_use]
pub fn format_subagent_completed(subagent_session_id: &str, final_summary: &str) -> String {
    let body = final_summary.trim();
    if body.is_empty() {
        format!("=== Subagent Completed ({subagent_session_id}) ===\n(No text output produced.)")
    } else {
        format!("=== Subagent Completed ({subagent_session_id}) ===\n{body}")
    }
}
