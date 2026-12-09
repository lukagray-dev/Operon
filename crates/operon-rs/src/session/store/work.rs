//! Persistence helpers for Work (`wrk_<ULID>`) and Connector (`chn_<ULID>`) bundles,
//! including `PLAN.md` / `SUMMARY.md` lifecycle checks on rollback.

use std::fs;
use std::path::Path;

use crate::context::types::{ContentBlock, SessionMessage};

/// Checks whether any surviving `write_file` or `edit_file` tool call in `messages`
/// targeted `filename` (`PLAN.md` or `SUMMARY.md`).
#[must_use]
pub fn has_surviving_doc_mutation(messages: &[SessionMessage], filename: &str) -> bool {
    let target_lower = filename.to_ascii_lowercase();
    for msg in messages {
        for block in &msg.content {
            if let ContentBlock::ToolUse { name, input, .. } = block
                && (name == "write_file" || name == "edit_file")
            {
                let serialized = serde_json::to_string(input).unwrap_or_default().to_ascii_lowercase();
                if serialized.contains(&target_lower) {
                    return true;
                }
            }
        }
    }
    false
}

/// Removes `PLAN.md` or `SUMMARY.md` inside `session_dir` if no surviving tool call
/// prior to the rollback cutoff created or edited it (`docs/SYSTEM-PROMPT-AND-SESSIONS.md`).
pub fn prune_unreferenced_session_docs_sync(
    session_dir: &Path,
    surviving_messages: &[SessionMessage],
) {
    for doc_name in ["PLAN.md", "SUMMARY.md"] {
        let doc_path = session_dir.join(doc_name);
        if doc_path.is_file() && !has_surviving_doc_mutation(surviving_messages, doc_name) {
            let _ = fs::remove_file(&doc_path);
        }
    }
}
