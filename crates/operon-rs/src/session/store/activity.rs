//! File history belongs to the session. Only descriptors travel in the transcript.
//! Local copies use a non-syncable extension and are verified before displaying them.

use crate::{
    config::{atomic::atomic_write_bytes, schema::compute_content_hash},
    context::types::{ContentBlock, SessionMessage},
    error::{OperonError, Result},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::Path,
};

/// Treat large or binary content as unavailable, without affecting tool execution.
pub(crate) const MAX_SNAPSHOT_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileRange {
    pub start: usize,
    pub end: usize,
    pub sha256: String,
}

/// Preserve the requested spelling alongside canonical identity, even for failures.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileOutcome {
    pub path: String,
    pub operation: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagnostic: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<FileRange>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
}

pub(crate) fn digest(text: &str) -> String {
    compute_content_hash(text.as_bytes())[7..].to_owned()
}

impl FileOutcome {
    /// Start as failed. Only a confirmed read or committed write promotes the status.
    pub(crate) fn new(path: &str, operation: &str) -> Self {
        Self {
            path: path.to_owned(),
            operation: operation.to_owned(),
            status: "failed".into(),
            resolved_path: None,
            diagnostic: None,
            range: None,
            before: None,
            after: None,
        }
    }

    pub(crate) fn capture(&mut self, dir: &Path, before: Option<&str>, after: &str) {
        self.status = "ok".into();
        if let Some(before) = before
            && let Some(previous) = save_text(dir, before)
            && let Some(current) = save_text(dir, after)
        {
            self.before = Some(previous);
            self.after = Some(current);
        } else {
            self.diagnostic = Some("Change saved. A verified local diff is unavailable.".into());
        }
    }
}

fn save_text(dir: &Path, text: &str) -> Option<String> {
    if text.len() > MAX_SNAPSHOT_BYTES || text.contains('\0') {
        return None;
    }
    let hash = digest(text);
    let path = dir.join(format!("{hash}.snapshot"));
    if load_text(dir, &hash).is_none() {
        atomic_write_bytes(&path, text.as_bytes()).ok()?;
    }
    Some(hash)
}

fn valid_hash(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn load_text(dir: &Path, hash: &str) -> Option<String> {
    // A session can arrive via sync. Never interpret a descriptor as a path.
    if !valid_hash(hash) {
        return None;
    }
    let path = dir.join(format!("{hash}.snapshot"));
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_SNAPSHOT_BYTES as u64 {
        return None;
    }
    let text = fs::read_to_string(path).ok()?;
    (digest(&text) == hash).then_some(text)
}

#[derive(Debug, Serialize)]
pub struct AgentChange {
    pub path: String,
    pub resolved_path: String,
    pub incomplete: bool,
    pub segments: Vec<AgentSegment>,
}

#[derive(Debug, Serialize)]
pub struct AgentSegment {
    pub before: String,
    pub after: String,
}

fn outcomes(messages: &[SessionMessage]) -> impl Iterator<Item = &FileOutcome> {
    messages
        .iter()
        .flat_map(|message| &message.content)
        .filter_map(|block| match block {
            ContentBlock::ToolResult { file_outcomes, .. } => Some(file_outcomes),
            _ => None,
        })
        .flatten()
}

/// List metadata without reading file bodies.
pub fn agent_files(_session_dir: &Path, messages: &[SessionMessage]) -> Vec<AgentChange> {
    changes(messages, None)
}

/// Load only the selected file. A divergence between consecutive operations
/// means the user or another process intervened. Never attribute that gap to the model.
pub fn agent_changes(
    session_dir: &Path,
    messages: &[SessionMessage],
    resolved_path: &str,
) -> Vec<AgentChange> {
    changes(messages, Some((session_dir, resolved_path)))
}

fn changes(messages: &[SessionMessage], selection: Option<(&Path, &str)>) -> Vec<AgentChange> {
    let mut files = BTreeMap::new();
    let mut discontinuities = HashSet::new();
    for item in outcomes(messages) {
        let Some(path) = item.resolved_path.as_deref() else {
            continue;
        };
        if item.operation == "read" || item.status == "failed" {
            continue;
        }
        if let Some((_, target)) = selection
            && target != path
            && target != item.path
        {
            continue;
        }
        let file = files.entry(path).or_insert_with(|| AgentChange {
            path: item.path.clone(),
            resolved_path: path.into(),
            incomplete: false,
            segments: Vec::new(),
        });
        let (Some(previous), Some(current)) = (&item.before, &item.after) else {
            file.incomplete = true;
            discontinuities.insert(path);
            continue;
        };
        let Some((dir, _)) = selection else { continue };
        let (Some(before), Some(after)) = (load_text(dir, previous), load_text(dir, current))
        else {
            file.incomplete = true;
            discontinuities.insert(path);
            continue;
        };
        if !discontinuities.remove(path)
            && let Some(last) = file.segments.last_mut()
            && last.after == before
        {
            last.after = after;
        } else {
            file.segments.push(AgentSegment { before, after });
        }
    }
    files.into_values().collect()
}

fn hashes(messages: &[SessionMessage]) -> impl Iterator<Item = String> + '_ {
    outcomes(messages)
        .flat_map(|item| [item.before.as_deref(), item.after.as_deref()])
        .flatten()
        .filter(|hash| valid_hash(hash))
        .map(str::to_owned)
}

fn references(dir: &Path, messages: &[SessionMessage]) -> HashSet<String> {
    // Child bundles share the parent directory. They may still need snapshots
    // after rolling the parent back to a point following the subagent's work.
    let mut keep: HashSet<String> = hashes(messages).collect();
    for id in super::subagent::collect_referenced_subagent_ids(messages) {
        if !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            continue;
        }
        let path = dir.join(format!("{id}.json"));
        if let Ok(child) =
            crate::config::atomic::read_json_sync::<crate::context::types::SessionBundle>(&path)
        {
            keep.extend(hashes(&child.messages));
        }
    }
    keep
}

/// Fork only surviving changes. Missing copies on another device remain unavailable.
pub(super) fn copy_snapshots(src: &Path, dst: &Path, messages: &[SessionMessage]) -> Result<()> {
    for hash in references(src, messages) {
        if let Some(text) = load_text(src, &hash) {
            atomic_write_bytes(&dst.join(format!("{hash}.snapshot")), text.as_bytes())?;
        }
    }
    Ok(())
}

/// Prune only verified sidecar filenames owned by this session.
pub(super) fn prune_snapshots(dir: &Path, messages: &[SessionMessage]) -> Result<()> {
    let keep = references(dir, messages);
    for entry in fs::read_dir(dir).map_err(|e| OperonError::io(dir, e))? {
        let path = entry.map_err(|e| OperonError::io(dir, e))?.path();
        if path.extension().is_some_and(|ext| ext == "snapshot")
            && let Some(hash) = path.file_stem().and_then(|name| name.to_str())
            && valid_hash(hash)
            && !keep.contains(hash)
        {
            fs::remove_file(&path).map_err(|e| OperonError::io(&path, e))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::types::{MessageKind, MessageRole};

    fn message(dir: &Path, before: &str, after: &str) -> SessionMessage {
        let mut item = FileOutcome::new("a.txt", "edit");
        item.resolved_path = Some("/workspace/a.txt".into());
        item.capture(dir, Some(before), after);
        SessionMessage {
            id: String::new(),
            timestamp: String::new(),
            provider: None,
            model: None,
            feedback: None,
            feedback_updated_at: None,
            usage: None,
            work_spans: None,
            compaction: None,
            cited_source_indices: None,
            role: MessageRole::Tool,
            kind: MessageKind::ToolResult,
            content: vec![ContentBlock::ToolResult {
                tool_use_id: "call".into(),
                name: "edit_file".into(),
                content: "OK".into(),
                is_error: false,
                duration_ms: None,
                assigned_source_indices: None,
                file_outcomes: vec![item],
            }],
        }
    }

    #[test]
    fn session_history_keeps_only_verified_agent_changes_and_survives_fork() {
        let dir = std::env::temp_dir().join(format!("operon-history-{}", uuid::Uuid::new_v4()));
        let fork = dir.join("fork");
        let messages = vec![
            message(&dir, "a", "b"),
            message(&dir, "b", "c"),
            message(&dir, "external", "next"),
        ];
        let serialized = serde_json::to_string(&messages).unwrap();
        assert!(!serialized.contains("external"));
        let loaded: Vec<SessionMessage> = serde_json::from_str(&serialized).unwrap();
        assert_eq!(agent_files(&dir, &loaded).len(), 1);
        copy_snapshots(&dir, &fork, &loaded).unwrap();
        prune_snapshots(&dir, &loaded[..1]).unwrap();
        assert!(agent_changes(&dir, &loaded, "a.txt")[0].incomplete);
        let files = agent_changes(&fork, &loaded, "/workspace/a.txt");
        assert_eq!(files[0].segments.len(), 2);
        assert_eq!(files[0].segments[0].before, "a");
        assert_eq!(files[0].segments[0].after, "c");
        assert_eq!(files[0].segments[1].before, "external");
        fs::write(fork.join(format!("{}.snapshot", digest("b"))), "corrupt").unwrap();
        let damaged = agent_changes(&fork, &loaded, "a.txt");
        assert!(damaged[0].incomplete);
        assert_eq!(damaged[0].segments.len(), 1);
        assert!(load_text(&fork, "../invalid").is_none());
        fs::remove_dir_all(dir).unwrap();
    }
}
