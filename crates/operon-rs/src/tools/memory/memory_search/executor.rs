//! Executor for `memory_search` reusing `tools::fs::grep_search` scoped strictly to
//! `~/.operon/memory/*.md`.

use std::fs;

use crate::config::paths::OperonPaths;
use crate::tools::fs::grep_search::executor::{
    GrepQuery, GrepSearchExecution, execute_grep_in_roots,
};

use super::args::MemorySearchArgs;
use super::error::format_memory_search_error;

/// Executes `memory_search` over all `*.md` files inside `~/.operon/memory/`.
pub fn execute(paths: &OperonPaths, args: &MemorySearchArgs) -> GrepSearchExecution {
    let mem_dir = paths.memory_dir();
    if let Err(err) = fs::create_dir_all(&mem_dir) {
        return GrepSearchExecution {
            content: format_memory_search_error(
                &format!("Failed to access memory directory: {err}"),
                &format!("Memory root: '{}'", mem_dir.display()),
                "Verify ~/.operon/memory/ directory permissions.",
            ),
            is_error: true,
        };
    }

    let canon_mem = fs::canonicalize(&mem_dir)
        .map(crate::policy::strip_windows_verbatim_prefix)
        .unwrap_or(mem_dir);
    execute_grep_in_roots(&GrepQuery {
        tool_name: "memory_search",
        roots: vec![canon_mem.clone()],
        display_base: Some(canon_mem),
        pattern: args.pattern.clone(),
        include: Some("*.md".to_string()),
        case_sensitive: args.case_sensitive,
        context_lines: args.context_lines,
        max_results: 100,
    })
}
