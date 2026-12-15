//! `ReadLedger` tracking files read during the active conversation window.
//!
//! What this file does:
//! - Records which canonical file paths (and optional line ranges) the agent has inspected
//!   so `edit_file` verifies target files were read before modification.
//! - Hydrates reads from surviving `read_files` turns inside `messages[active_from_message_index..]`
//!   at the start of each `SessionRunner` turn.
//! - Provides `clear()` so `session::runner::compaction` resets the ledger whenever
//!   sliding-window compaction advances `active_from_message_index`.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::config::paths::OperonPaths;
use crate::context::types::{ContentBlock, SessionMessage};
use crate::policy::path_guard::{resolve_fs_target_path, strip_windows_verbatim_prefix};
use crate::tools::fs::read_files::args::parse_args as parse_read_files_args;
use crate::tools::fs::shared::range::parse_path_and_range;

/// Optional 1-indexed inclusive line range (`start`, `end`, where `None` end means EOF).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadRange {
    /// First line read (1-indexed).
    pub start_line: usize,
    /// Last line read (inclusive), or `None` if read through EOF.
    pub end_line: Option<usize>,
}

/// Tracks files read inside the current uncompacted context window.
#[derive(Debug, Clone, Default)]
pub struct ReadLedger {
    /// Maps canonical or normalized file paths to the list of line ranges read so far.
    entries: HashMap<PathBuf, Vec<Option<ReadRange>>>,
}

impl ReadLedger {
    /// Creates an empty [`ReadLedger`] for a new session or turn.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Hydrates `ReadLedger` from surviving successful `read_files` calls inside the
    /// active uncompacted slice (`messages[active_from_message_index..]`).
    pub fn hydrate_from_messages(
        &mut self,
        paths: &OperonPaths,
        workspace_dir: Option<&str>,
        active_messages: &[SessionMessage],
    ) {
        let mut successful_call_ids: HashSet<String> = HashSet::new();
        for msg in active_messages {
            for block in &msg.content {
                if let ContentBlock::ToolResult {
                    tool_use_id,
                    name,
                    is_error,
                    ..
                } = block
                    && name == "read_files"
                    && !is_error
                {
                    successful_call_ids.insert(tool_use_id.clone());
                }
            }
        }

        if successful_call_ids.is_empty() {
            return;
        }

        for msg in active_messages {
            for block in &msg.content {
                if let ContentBlock::ToolUse {
                    id, name, input, ..
                } = block
                    && name == "read_files"
                    && successful_call_ids.contains(id)
                    && let Ok(parsed) = parse_read_files_args(input)
                {
                    for raw_entry in parsed.paths {
                        if let Ok((clean, range_opt)) = parse_path_and_range(&raw_entry)
                            && let Ok(resolved) =
                                resolve_fs_target_path(paths, workspace_dir, &clean)
                            && resolved.is_file()
                        {
                            self.record_read(resolved, range_opt.map(|r| r.to_read_range()));
                        }
                    }
                }
            }
        }
    }

    /// Records that `path` was read (optionally bounded to `range`).
    pub fn record_read(&mut self, path: impl Into<PathBuf>, range: Option<ReadRange>) {
        let key = strip_windows_verbatim_prefix(path.into());
        let list = self.entries.entry(key).or_default();
        if !list.contains(&range) {
            list.push(range);
        }
    }

    /// Returns `true` if `path` has been read at least once in the active window.
    #[must_use]
    pub fn has_read(&self, path: &Path) -> bool {
        let key = strip_windows_verbatim_prefix(path.to_path_buf());
        self.entries.contains_key(&key)
    }

    /// Returns all recorded ranges for `path`, if any.
    #[must_use]
    pub fn ranges_for(&self, path: &Path) -> Option<&[Option<ReadRange>]> {
        let key = strip_windows_verbatim_prefix(path.to_path_buf());
        self.entries.get(&key).map(Vec::as_slice)
    }

    /// Returns how many distinct file paths are currently tracked.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` when no file reads are currently recorded.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Clears all tracked reads (called after sliding compaction drops old turns).
    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::bootstrap_operon_dir;
    use crate::context::types::{MessageKind, MessageRole};
    use serde_json::json;
    use std::fs;
    use uuid::Uuid;

    #[test]
    fn tracks_reads_deduplicates_ranges_and_clears_on_compaction() {
        let mut ledger = ReadLedger::new();
        assert!(ledger.is_empty());

        let file_a = PathBuf::from("crates/operon-rs/Cargo.toml");
        let slice = Some(ReadRange {
            start_line: 1,
            end_line: Some(25),
        });

        ledger.record_read(&file_a, slice);
        ledger.record_read(&file_a, slice);
        ledger.record_read(&file_a, None);

        assert!(ledger.has_read(&file_a));
        assert_eq!(ledger.len(), 1);
        assert_eq!(ledger.ranges_for(&file_a).unwrap().len(), 2);

        ledger.clear();
        assert!(ledger.is_empty());
        assert!(!ledger.has_read(&file_a));
    }

    #[test]
    fn hydrates_successful_read_files_from_active_messages() {
        let root = std::env::temp_dir().join(format!("operon-ledger-{}", Uuid::new_v4()));
        let paths = OperonPaths::from_root(&root);
        bootstrap_operon_dir(&paths).unwrap();
        let target = paths.workspace_dir().join("lib.rs");
        fs::write(&target, "pub fn a() {}\n").unwrap();

        let msgs = vec![
            SessionMessage {
                id: "m1".into(),
                role: MessageRole::Assistant,
                kind: MessageKind::Message,
                timestamp: "2026-12-13T10:00:00Z".into(),
                provider: None,
                model: None,
                feedback: None,
                feedback_updated_at: None,
                usage: None,
                work_spans: None,
                cited_source_indices: None,
                compaction: None,
                content: vec![ContentBlock::ToolUse {
                    id: "c1".into(),
                    name: "read_files".into(),
                    input: json!({ "paths": ["lib.rs#1-1"] }),
                    permission: None,
                    subagent_session_id: None,
                }],
            },
            SessionMessage {
                id: "m2".into(),
                role: MessageRole::Tool,
                kind: MessageKind::ToolResult,
                timestamp: "2026-12-13T10:00:01Z".into(),
                provider: None,
                model: None,
                feedback: None,
                feedback_updated_at: None,
                usage: None,
                work_spans: None,
                cited_source_indices: None,
                compaction: None,
                content: vec![ContentBlock::ToolResult {
                    tool_use_id: "c1".into(),
                    name: "read_files".into(),
                    content: "ok".into(),
                    is_error: false,
                    duration_ms: Some(1),
                    file_outcomes: Vec::new(),
                    assigned_source_indices: None,
                }],
            },
        ];

        let mut ledger = ReadLedger::new();
        ledger.hydrate_from_messages(&paths, Some("~/.operon/workspace"), &msgs);
        assert!(ledger.has_read(&fs::canonicalize(&target).unwrap()));

        let _ = fs::remove_dir_all(&root);
    }
}
