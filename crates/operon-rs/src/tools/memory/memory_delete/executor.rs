//! Executor for `memory_delete` enforcing `SOUL.md` & `MEMORY.md` protection.

use std::sync::Arc;

use crate::config::atomic::PathLockRegistry;
use crate::config::paths::OperonPaths;
use crate::error::OperonError;
use crate::tools::memory::delete_memory_file;

use super::args::MemoryDeleteArgs;
use super::error::format_memory_delete_error;
use super::output::format_memory_deleted;

/// Outcome of executing `memory_delete`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryDeleteExecution {
    /// Formatted raw-text summary or 3-part error banner.
    pub content: String,
    /// Whether deletion failed.
    pub is_error: bool,
}

/// Deletes an obsolete `<topic>.md` memory file while rejecting protected core files.
pub async fn execute(
    paths: &OperonPaths,
    locks: &Arc<PathLockRegistry>,
    args: &MemoryDeleteArgs,
) -> MemoryDeleteExecution {
    match delete_memory_file(paths, locks, &args.file).await {
        Ok(()) => MemoryDeleteExecution {
            content: format_memory_deleted(&args.file),
            is_error: false,
        },
        Err(OperonError::ProtectedFile(msg)) => MemoryDeleteExecution {
            content: format_memory_delete_error(
                "Protected File",
                &msg,
                "Core memory files `SOUL.md` and `MEMORY.md` cannot be deleted.",
                "Use `memory_write` or `memory_edit` to update or clear sections inside `MEMORY.md` or `SOUL.md`.",
            ),
            is_error: true,
        },
        Err(err) => MemoryDeleteExecution {
            content: format_memory_delete_error(
                "Memory Delete Failed",
                &err.to_string(),
                &format!("Requested memory file: '{}'", args.file),
                "Verify the `<topic>.md` filename with `memory_list` first.",
            ),
            is_error: true,
        },
    }
}
