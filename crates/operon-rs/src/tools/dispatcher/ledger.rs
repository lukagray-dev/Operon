//! `ReadLedger` tracking files read during the active conversation window.
//!
//! What this file does:
//! - Records which canonical file paths (and optional line ranges) the agent has inspected
//!   so `edit_file` verifies target files were read before modification.
//! - Hydrates reads from surviving `read_file` (and legacy `read_files`) turns inside
//!   `messages[active_from_message_index..]` at the start of each `SessionRunner` turn.
//! - Provides `clear()` so `session::runner::compaction` resets the ledger whenever
//!   sliding-window compaction advances `active_from_message_index`.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::config::paths::OperonPaths;
use crate::context::types::{ContentBlock, SessionMessage};
use crate::policy::path_guard::{resolve_fs_target_path, strip_windows_verbatim_prefix};
use crate::tools::fs::read_file::args::parse_args as parse_read_file_args;
use crate::tools::fs::shared::range::parse_path_and_range;
use crate::tools::shared::coerce_json_array_lenient;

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

    /// Hydrates `ReadLedger` from surviving successful `read_file` (and legacy `read_files`)
    /// calls inside the active uncompacted slice (`messages[active_from_message_index..]`).
    ///
    /// When `ToolResult.file_outcomes` is present, only entries with `status != "failed"` are
    /// recorded so a failed entry inside a legacy mixed batch is never falsely marked read.
    pub fn hydrate_from_messages(
        &mut self,
        paths: &OperonPaths,
        workspace_dir: Option<&str>,
        active_messages: &[SessionMessage],
    ) {
        let mut successful_call_ids: HashSet<String> = HashSet::new();
        let mut calls_with_outcomes: HashSet<String> = HashSet::new();

        for msg in active_messages {
            for block in &msg.content {
                if let ContentBlock::ToolResult {
                    tool_use_id,
                    name,
                    is_error,
                    file_outcomes,
                    ..
                } = block
                    && matches!(name.as_str(), "read_file" | "read_files")
                {
                    if !file_outcomes.is_empty() {
                        calls_with_outcomes.insert(tool_use_id.clone());
                        for outcome in file_outcomes {
                            if outcome.status == "failed" {
                                continue;
                            }
                            let resolved = outcome
                                .resolved_path
                                .as_deref()
                                .map(PathBuf::from)
                                .or_else(|| {
                                    resolve_fs_target_path(paths, workspace_dir, &outcome.path).ok()
                                });
                            if let Some(p) = resolved
                                && p.is_file()
                            {
                                let range = outcome.range.as_ref().map(|r| ReadRange {
                                    start_line: r.start,
                                    end_line: Some(r.end),
                                });
                                self.record_read(p, range);
                            }
                        }
                    } else if !is_error {
                        successful_call_ids.insert(tool_use_id.clone());
                    }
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
                    && matches!(name.as_str(), "read_file" | "read_files")
                    && !calls_with_outcomes.contains(id)
                    && successful_call_ids.contains(id)
                {
                    if let Ok(parsed) = parse_read_file_args(input)
                        && let Ok(resolved) =
                            resolve_fs_target_path(paths, workspace_dir, &parsed.path)
                        && resolved.is_file()
                    {
                        self.record_read(resolved, parsed.line_range().map(|r| r.to_read_range()));
                        continue;
                    }
                    // Legacy `{ "paths": ["a.rs#1-20", ...] }` fallback for older transcripts.
                    if let Some(arr) = input.get("paths").and_then(coerce_json_array_lenient) {
                        for item in arr {
                            if let Some(raw_entry) = item.as_str()
                                && let Ok((clean, range_opt)) = parse_path_and_range(raw_entry)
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
    use crate::session::store::activity::{FileOutcome, FileRange};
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
    fn hydrates_new_and_legacy_read_calls_and_skips_failed_outcomes() {
        let root = std::env::temp_dir().join(format!("operon-ledger-{}", Uuid::new_v4()));
        let paths = OperonPaths::from_root(&root);
        bootstrap_operon_dir(&paths).unwrap();
        let target_a = paths.workspace_dir().join("lib.rs");
        let target_b = paths.workspace_dir().join("failed.rs");
        fs::write(&target_a, "pub fn a() {}\n").unwrap();
        fs::write(&target_b, "pub fn b() {}\n").unwrap();

        let ok_outcome = FileOutcome {
            path: "lib.rs".into(),
            operation: "read".into(),
            status: "ok".into(),
            resolved_path: Some(
                fs::canonicalize(&target_a)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned(),
            ),
            range: Some(FileRange {
                start: 1,
                end: 1,
                sha256: "abc".into(),
            }),
            before: None,
            after: None,
            diagnostic: None,
        };
        let fail_outcome = FileOutcome {
            path: "failed.rs".into(),
            operation: "read".into(),
            status: "failed".into(),
            resolved_path: Some(
                fs::canonicalize(&target_b)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned(),
            ),
            range: None,
            before: None,
            after: None,
            diagnostic: Some("range error".into()),
        };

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
                    input: json!({ "paths": ["lib.rs#1-1", "failed.rs#99-100"] }),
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
                    file_outcomes: vec![ok_outcome, fail_outcome],
                    assigned_source_indices: None,
                }],
            },
            SessionMessage {
                id: "m3".into(),
                role: MessageRole::Assistant,
                kind: MessageKind::Message,
                timestamp: "2026-12-13T10:00:02Z".into(),
                provider: None,
                model: None,
                feedback: None,
                feedback_updated_at: None,
                usage: None,
                work_spans: None,
                cited_source_indices: None,
                compaction: None,
                content: vec![ContentBlock::ToolUse {
                    id: "c2".into(),
                    name: "read_file".into(),
                    input: json!({ "path": "lib.rs", "start_line": 1, "end_line": 1 }),
                    permission: None,
                    subagent_session_id: None,
                }],
            },
            SessionMessage {
                id: "m4".into(),
                role: MessageRole::Tool,
                kind: MessageKind::ToolResult,
                timestamp: "2026-12-13T10:00:03Z".into(),
                provider: None,
                model: None,
                feedback: None,
                feedback_updated_at: None,
                usage: None,
                work_spans: None,
                cited_source_indices: None,
                compaction: None,
                content: vec![ContentBlock::ToolResult {
                    tool_use_id: "c2".into(),
                    name: "read_file".into(),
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
        assert!(ledger.has_read(&fs::canonicalize(&target_a).unwrap()));
        assert!(!ledger.has_read(&fs::canonicalize(&target_b).unwrap()));

        let _ = fs::remove_dir_all(&root);
    }
}
