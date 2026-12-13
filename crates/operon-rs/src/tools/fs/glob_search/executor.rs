//! Executor for `glob_search` using `globset` + `ignore::WalkBuilder`.

use globset::GlobBuilder;
use ignore::WalkBuilder;

use crate::config::paths::OperonPaths;
use crate::policy::path_guard::resolve_fs_target_path;

use super::args::GlobSearchArgs;
use super::error::format_glob_error;
use super::output::format_glob_matches;

/// Outcome of executing `glob_search`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlobSearchExecution {
    /// Formatted raw-text output.
    pub content: String,
    /// Whether execution failed.
    pub is_error: bool,
}

/// Runs `glob_search` against `workspace_dir` (or `args.path`).
pub fn execute(
    paths: &OperonPaths,
    workspace_dir: Option<&str>,
    args: &GlobSearchArgs,
) -> GlobSearchExecution {
    let raw_dir = args.path.as_deref().unwrap_or(".");
    let base_dir = match resolve_fs_target_path(paths, workspace_dir, raw_dir) {
        Ok(p) => p,
        Err(err) => {
            return GlobSearchExecution {
                content: format_glob_error(
                    "Invalid Path",
                    &err.to_string(),
                    &format!("Requested base path: '{raw_dir}'"),
                    r#"Pass an absolute path or configure workspace_dir. Example: {"pattern": "**/*.rs"}"#,
                ),
                is_error: true,
            };
        }
    };

    if !base_dir.is_dir() {
        return GlobSearchExecution {
            content: format_glob_error(
                "Invalid Directory",
                &format!("Base directory does not exist or is not a directory: '{raw_dir}'."),
                &format!("Resolved path: '{}'", base_dir.display()),
                r#"Check the directory with `list_dir` first. Example: {"pattern": "**/*.rs", "path": "."}"#,
            ),
            is_error: true,
        };
    }

    let normalized_pat = args.pattern.replace('\\', "/");
    let glob = match GlobBuilder::new(&normalized_pat)
        .literal_separator(false)
        .build()
    {
        Ok(g) => g.compile_matcher(),
        Err(err) => {
            return GlobSearchExecution {
                content: format_glob_error(
                    "Invalid Glob Pattern",
                    &format!("Invalid glob syntax '{}': {err}", args.pattern),
                    "Glob syntax must use valid `*`, `**`, `?`, or `[...]` wildcards.",
                    r#"Fix the wildcard syntax. Example: {"pattern": "src/**/*.rs"}"#,
                ),
                is_error: true,
            };
        }
    };

    let mut builder = WalkBuilder::new(&base_dir);
    builder
        .hidden(false)
        .git_ignore(true)
        .filter_entry(|entry| {
            let name = entry.file_name().to_string_lossy();
            name != ".git" && name != "target" && name != "node_modules"
        });

    let mut matches = Vec::new();
    for entry_res in builder.build() {
        let Ok(entry) = entry_res else {
            continue;
        };
        if entry.path() == base_dir {
            continue;
        }
        let rel = entry
            .path()
            .strip_prefix(&base_dir)
            .unwrap_or(entry.path())
            .to_string_lossy()
            .replace('\\', "/");
        if glob.is_match(&rel) {
            matches.push(rel);
        }
    }

    matches.sort();
    matches.dedup();
    let total_found = matches.len();
    matches.truncate(args.max_results);

    let base_display = base_dir.to_string_lossy().replace('\\', "/");
    GlobSearchExecution {
        content: format_glob_matches(&args.pattern, &base_display, &matches, total_found),
        is_error: false,
    }
}
