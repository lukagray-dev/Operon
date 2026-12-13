//! Shared Rust regex search engine powering both `grep_search` and `memory_search`.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use globset::GlobBuilder;
use ignore::WalkBuilder;
use regex::RegexBuilder;

use crate::config::paths::OperonPaths;
use crate::policy::path_guard::resolve_fs_target_path;
use crate::tools::fs::shared::binary::is_binary_file_bytes;

use super::args::GrepSearchArgs;
use super::error::format_grep_error;
use super::output::{FileGrepHits, format_grep_results};

/// Maximum file size scanned by `grep_search` (`10 MB` per `docs/TOOLS-AND-RESEARCH.md` §2.4).
const MAX_GREP_FILE_BYTES: u64 = 10 * 1024 * 1024;

/// Reusable input parameters for [`execute_grep_in_roots`].
#[derive(Debug, Clone)]
pub struct GrepQuery {
    /// Tool name reported in error banners (`"grep_search"` or `"memory_search"`).
    pub tool_name: &'static str,
    /// Resolved absolute files/directories to scan.
    pub roots: Vec<PathBuf>,
    /// Optional base directory used to display relative paths when desired (e.g. `memory_dir`).
    pub display_base: Option<PathBuf>,
    /// Rust regex pattern.
    pub pattern: String,
    /// Optional filename glob filter (e.g. `"*.rs"` or `"*.md"`).
    pub include: Option<String>,
    /// Case-sensitivity flag.
    pub case_sensitive: bool,
    /// Number of context lines before/after each hit.
    pub context_lines: usize,
    /// Total match ceiling.
    pub max_results: usize,
}

/// Outcome of executing `grep_search` or `memory_search`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrepSearchExecution {
    /// Raw-text formatted output or 3-part error banner.
    pub content: String,
    /// Whether execution failed.
    pub is_error: bool,
}

/// Executes `grep_search` against workspace/target paths.
pub fn execute(
    paths: &OperonPaths,
    workspace_dir: Option<&str>,
    args: &GrepSearchArgs,
) -> GrepSearchExecution {
    let mut resolved_roots = Vec::with_capacity(args.paths.len());
    for raw in &args.paths {
        match resolve_fs_target_path(paths, workspace_dir, raw) {
            Ok(p) => {
                if !p.exists() {
                    return GrepSearchExecution {
                        content: format_grep_error(
                            "Not Found",
                            "grep_search",
                            &format!("Search target '{raw}' does not exist."),
                            &format!("Resolved path checked: '{}'", p.display()),
                            r#"Verify the path with `list_dir` or `glob_search` first. Example: {"pattern": "TODO", "paths": ["."]}"#,
                        ),
                        is_error: true,
                    };
                }
                resolved_roots.push(p);
            }
            Err(err) => {
                return GrepSearchExecution {
                    content: format_grep_error(
                        "Invalid Path",
                        "grep_search",
                        &err.to_string(),
                        &format!("Target path: '{raw}'"),
                        r#"Pass an absolute path or configure workspace_dir. Example: {"pattern": "fn main"}"#,
                    ),
                    is_error: true,
                };
            }
        }
    }

    execute_grep_in_roots(&GrepQuery {
        tool_name: "grep_search",
        roots: resolved_roots,
        display_base: None,
        pattern: args.pattern.clone(),
        include: args.include.clone(),
        case_sensitive: args.case_sensitive,
        context_lines: args.context_lines,
        max_results: args.max_results,
    })
}

/// Shared grep execution engine used by both `grep_search` and `memory_search`.
pub fn execute_grep_in_roots(query: &GrepQuery) -> GrepSearchExecution {
    let regex = match RegexBuilder::new(&query.pattern)
        .case_insensitive(!query.case_sensitive)
        .build()
    {
        Ok(r) => r,
        Err(err) => {
            return GrepSearchExecution {
                content: format_grep_error(
                    "Invalid Regex",
                    query.tool_name,
                    &format!("Invalid Rust regular expression '{}': {err}", query.pattern),
                    "Regex compilation failed before scanning any files.",
                    r#"Escape special regex characters like `\(`, `\[`, or `\.`, or simplify the pattern."#,
                ),
                is_error: true,
            };
        }
    };

    let include_matcher = match query.include.as_deref() {
        Some(glob_str) => match GlobBuilder::new(glob_str).build() {
            Ok(g) => Some(g.compile_matcher()),
            Err(err) => {
                return GrepSearchExecution {
                    content: format_grep_error(
                        "Invalid Include Filter",
                        query.tool_name,
                        &format!("Invalid filename glob '{glob_str}': {err}"),
                        "Include filter failed to compile.",
                        r#"Use a valid filename glob such as `"*.rs"` or `"*.ts"`."#,
                    ),
                    is_error: true,
                };
            }
        },
        None => None,
    };

    let mut file_paths: BTreeSet<PathBuf> = BTreeSet::new();
    for root in &query.roots {
        if root.is_file() {
            if matches_include(root, include_matcher.as_ref()) {
                file_paths.insert(root.clone());
            }
            continue;
        }
        let mut builder = WalkBuilder::new(root);
        builder
            .hidden(false)
            .git_ignore(true)
            .filter_entry(|entry| {
                let name = entry.file_name().to_string_lossy();
                name != ".git" && name != "target" && name != "node_modules"
            });
        for entry_res in builder.build() {
            let Ok(entry) = entry_res else {
                continue;
            };
            if entry.file_type().is_some_and(|ft| ft.is_file())
                && matches_include(entry.path(), include_matcher.as_ref())
            {
                file_paths.insert(entry.path().to_path_buf());
            }
        }
    }

    let mut file_hits = Vec::new();
    let mut total_matches = 0usize;
    let mut truncated = false;

    for file_path in file_paths {
        if total_matches >= query.max_results {
            truncated = true;
            break;
        }

        let Ok(meta) = fs::metadata(&file_path) else {
            continue;
        };
        if meta.len() > MAX_GREP_FILE_BYTES {
            continue;
        }
        let Ok(bytes) = fs::read(&file_path) else {
            continue;
        };
        if is_binary_file_bytes(&file_path, &bytes) {
            continue;
        }
        let Ok(text) = String::from_utf8(bytes) else {
            continue;
        };

        let all_lines: Vec<&str> = text.lines().collect();
        let mut matched_indices = Vec::new();
        for (idx, line) in all_lines.iter().enumerate() {
            if regex.is_match(line) {
                matched_indices.push(idx);
                total_matches += 1;
                if total_matches >= query.max_results {
                    truncated = true;
                    break;
                }
            }
        }

        if matched_indices.is_empty() {
            continue;
        }

        let mut render_indices = BTreeSet::new();
        for &m_idx in &matched_indices {
            let start = m_idx.saturating_sub(query.context_lines);
            let end = (m_idx + query.context_lines).min(all_lines.len().saturating_sub(1));
            for i in start..=end {
                render_indices.insert(i);
            }
        }

        let mut rendered_lines = Vec::with_capacity(render_indices.len());
        let mut prev_idx: Option<usize> = None;
        for idx in render_indices {
            if let Some(prev) = prev_idx
                && idx > prev + 1
            {
                rendered_lines.push("--".to_string());
            }
            rendered_lines.push(format!("L{}: {}", idx + 1, all_lines[idx]));
            prev_idx = Some(idx);
        }

        let file_label = match &query.display_base {
            Some(base) => file_path
                .strip_prefix(base)
                .unwrap_or(&file_path)
                .to_string_lossy()
                .replace('\\', "/"),
            None => file_path.to_string_lossy().into_owned(),
        };

        file_hits.push(FileGrepHits {
            file_label,
            match_count: matched_indices.len(),
            lines: rendered_lines,
        });
    }

    let searched_labels: Vec<String> = query
        .roots
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();

    GrepSearchExecution {
        content: format_grep_results(
            &query.pattern,
            &searched_labels,
            &file_hits,
            total_matches,
            truncated,
        ),
        is_error: false,
    }
}

fn matches_include(path: &Path, matcher: Option<&globset::GlobMatcher>) -> bool {
    let Some(m) = matcher else {
        return true;
    };
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    m.is_match(name) || m.is_match(path)
}
