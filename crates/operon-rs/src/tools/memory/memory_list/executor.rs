//! Executor for `memory_list` delegating to `tools::memory::guard`.

use crate::config::paths::OperonPaths;
use crate::tools::memory::list_memory_files;

use super::error::format_memory_list_error;
use super::output::format_memory_list;

/// Outcome of executing `memory_list`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryListExecution {
    /// Raw-text summary or 3-part error banner.
    pub content: String,
    /// Whether listing failed.
    pub is_error: bool,
}

/// Lists all Markdown memory files inside `~/.operon/memory/`.
pub async fn execute(paths: &OperonPaths) -> MemoryListExecution {
    match list_memory_files(paths).await {
        Ok(entries) => MemoryListExecution {
            content: format_memory_list(&entries),
            is_error: false,
        },
        Err(err) => MemoryListExecution {
            content: format_memory_list_error(
                &err.to_string(),
                &format!("Memory root: '{}'", paths.memory_dir().display()),
                "Verify ~/.operon/memory/ exists and is readable.",
            ),
            is_error: true,
        },
    }
}
