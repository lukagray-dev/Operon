//! Isolated subagent bundle (`sub_<ULID>.json`) resolution, copy-on-fork, and orphan pruning.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::config::OperonPaths;
use crate::context::types::{ContentBlock, SessionMessage};
use crate::error::{OperonError, Result};

/// Collects every `subagent_session_id` referenced by `tool_use` blocks in `messages`.
#[must_use]
pub fn collect_referenced_subagent_ids(messages: &[SessionMessage]) -> HashSet<String> {
    let mut ids = HashSet::new();
    for msg in messages {
        for block in &msg.content {
            if let ContentBlock::ToolUse {
                subagent_session_id: Some(sub_id),
                ..
            } = block
                && sub_id.starts_with("sub_")
            {
                ids.insert(sub_id.clone());
            }
        }
    }
    ids
}

/// Locates `<sub_id>.json` inside any Work or Connector parent session directory.
#[must_use]
pub fn find_subagent_bundle_path(paths: &OperonPaths, sub_id: &str) -> Option<PathBuf> {
    if !sub_id.starts_with("sub_")
        || sub_id.contains('/')
        || sub_id.contains('\\')
        || sub_id.contains("..")
    {
        return None;
    }
    let filename = format!("{sub_id}.json");

    if let Ok(entries) = fs::read_dir(paths.work_sessions_dir()) {
        for entry in entries.flatten() {
            let candidate = entry.path().join(&filename);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    if let Ok(connectors) = fs::read_dir(paths.connector_sessions_dir()) {
        for conn in connectors.flatten() {
            if let Ok(sessions) = fs::read_dir(conn.path()) {
                for sess in sessions.flatten() {
                    let candidate = sess.path().join(&filename);
                    if candidate.is_file() {
                        return Some(candidate);
                    }
                }
            }
        }
    }

    None
}

/// Copies all `sub_<ULID>.json` files referenced by `messages` into `dst_dir` during `fork`.
pub fn copy_referenced_subagents_sync(
    src_dir: &Path,
    dst_dir: &Path,
    messages: &[SessionMessage],
) -> Result<()> {
    let ids = collect_referenced_subagent_ids(messages);
    for sub_id in ids {
        let filename = format!("{sub_id}.json");
        let src = src_dir.join(&filename);
        if src.is_file() {
            fs::create_dir_all(dst_dir).map_err(|e| OperonError::io(dst_dir, e))?;
            let dst = dst_dir.join(&filename);
            fs::copy(&src, &dst).map_err(|e| OperonError::io(&dst, e))?;
        }
    }
    Ok(())
}

/// Deletes any `sub_*.json` file inside `session_dir` no longer referenced by `surviving_messages`.
pub fn prune_unreferenced_subagents_sync(
    session_dir: &Path,
    surviving_messages: &[SessionMessage],
) -> Result<()> {
    if !session_dir.is_dir() {
        return Ok(());
    }
    let keep = collect_referenced_subagent_ids(surviving_messages);
    let entries = fs::read_dir(session_dir).map_err(|e| OperonError::io(session_dir, e))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if let Some(name) = path.file_name().and_then(|n| n.to_str())
            && let Some(sub_id) = name.strip_suffix(".json")
            && sub_id.starts_with("sub_")
            && !keep.contains(sub_id)
        {
            let _ = fs::remove_file(&path);
        }
    }
    Ok(())
}
