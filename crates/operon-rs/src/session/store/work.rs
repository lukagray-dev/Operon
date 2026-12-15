//! Persistence helpers for Work (`wrk_<ULID>`) and Connector (`chn_<ULID>`) bundles,
//! including `PLAN.md` / `SUMMARY.md` lifecycle checks on rollback.

use std::fs;
use std::path::{Path, PathBuf};

use ignore::WalkBuilder;
use serde::Serialize;

use crate::config::OperonPaths;
use crate::context::types::{ContentBlock, SessionMessage};
use crate::error::{OperonError, Result};
use crate::policy::strip_verbatim_str;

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
                let serialized = serde_json::to_string(input)
                    .unwrap_or_default()
                    .to_ascii_lowercase();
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

/// Entry returned by [`list_workspace_entries`] for `@` mention autocomplete.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WorkspaceMentionEntry {
    /// Clean relative path (or rule label) without any `\\?\` prefix.
    pub path: String,
    /// `"file"`, `"directory"`, or `"rule"`.
    pub kind: String,
}

/// Lists workspace files, directories, or rule files for `@` mention autocomplete.
///
/// Uses `ignore::WalkBuilder` so `.gitignore` rules are respected and caps results at `limit`.
pub fn list_workspace_entries(
    paths: &OperonPaths,
    workspace_dir: Option<&str>,
    kind: &str,
    query: &str,
    limit: usize,
) -> Result<Vec<WorkspaceMentionEntry>> {
    let cap = limit.clamp(1, 200);
    let needle = query.trim().to_ascii_lowercase();

    if kind == "rules" {
        let mut entries = Vec::new();
        let mut candidates: Vec<(String, PathBuf)> = vec![
            (
                "AGENTS.md (Global)".to_string(),
                paths.root().join("AGENTS.md"),
            ),
            ("SOUL.md".to_string(), paths.soul_md()),
        ];
        if let Some(ws) = workspace_dir.map(str::trim).filter(|s| !s.is_empty())
            && let Ok(ws_path) = paths.expand_tilde(ws)
        {
            candidates.insert(0, ("AGENTS.md".to_string(), ws_path.join("AGENTS.md")));
            let rules_dir = ws_path.join(".operon").join("rules");
            if rules_dir.is_dir()
                && let Ok(read_dir) = fs::read_dir(&rules_dir)
            {
                for entry in read_dir.flatten() {
                    let p = entry.path();
                    if p.is_file() {
                        let name = p
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        candidates.push((format!(".operon/rules/{name}"), p));
                    }
                }
            }
        }
        for (label, p) in candidates {
            if p.is_file() && (needle.is_empty() || label.to_ascii_lowercase().contains(&needle)) {
                entries.push(WorkspaceMentionEntry {
                    path: strip_verbatim_str(&label),
                    kind: "rule".to_string(),
                });
                if entries.len() >= cap {
                    break;
                }
            }
        }
        return Ok(entries);
    }

    let raw_ws = workspace_dir
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| OperonError::Validation("workspace_dir is required".to_string()))?;
    let ws_root = paths.expand_tilde(raw_ws)?;
    if !ws_root.is_dir() {
        return Ok(Vec::new());
    }

    let want_dirs = kind == "directories";
    let mut entries = Vec::new();
    let walker = WalkBuilder::new(&ws_root)
        .hidden(true)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .max_depth(Some(8))
        .build();

    for result in walker.flatten() {
        let path = result.path();
        if path == ws_root {
            continue;
        }
        let is_dir = result.file_type().is_some_and(|ft| ft.is_dir());
        if want_dirs != is_dir {
            continue;
        }
        let Ok(rel) = path.strip_prefix(&ws_root) else {
            continue;
        };
        let rel_str = strip_verbatim_str(&rel.to_string_lossy().replace('\\', "/"));
        if rel_str.is_empty() {
            continue;
        }
        if !needle.is_empty() && !rel_str.to_ascii_lowercase().contains(&needle) {
            continue;
        }
        entries.push(WorkspaceMentionEntry {
            path: rel_str,
            kind: if is_dir {
                "directory".to_string()
            } else {
                "file".to_string()
            },
        });
        if entries.len() >= cap {
            break;
        }
    }

    Ok(entries)
}
