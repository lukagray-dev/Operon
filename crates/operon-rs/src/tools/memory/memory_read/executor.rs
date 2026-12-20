//! Executor for `memory_read` scoped strictly to `~/.operon/memory/` with typed line ranges
//! and numbered `L<n>: ` output.

use std::sync::Arc;

use crate::config::atomic::PathLockRegistry;
use crate::config::paths::OperonPaths;
use crate::tools::fs::shared::range::{format_sliced_file_block_numbered, slice_text_by_range};
use crate::tools::memory::read_memory_file;

use super::args::MemoryReadArgs;
use super::error::format_memory_read_error;

/// Outcome of executing `memory_read`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryReadExecution {
    /// Raw-text output matching `read_file` numbered banners.
    pub content: String,
    /// `true` if reading failed.
    pub is_error: bool,
}

/// Reads a single Markdown memory file safely with `L<n>: ` line prefixes.
pub async fn execute(
    paths: &OperonPaths,
    locks: &Arc<PathLockRegistry>,
    args: &MemoryReadArgs,
) -> MemoryReadExecution {
    let file = match read_memory_file(paths, locks, &args.file).await {
        Ok(f) => f,
        Err(err) => {
            return MemoryReadExecution {
                content: format_memory_read_error(
                    &err.to_string(),
                    &format!("Requested memory file: '{}'", args.file),
                    r#"Use `memory_list` to verify available `.md` files inside ~/.operon/memory/."#,
                ),
                is_error: true,
            };
        }
    };

    match slice_text_by_range(&file.filename, &file.content, args.line_range()) {
        Ok(sliced) => MemoryReadExecution {
            content: format_sliced_file_block_numbered(&file.filename, &sliced),
            is_error: false,
        },
        Err(range_err) => MemoryReadExecution {
            content: format_memory_read_error(
                &range_err,
                &format!("Memory file: '{}'", file.filename),
                &format!(
                    r#"Adjust `start_line` / `end_line` inside '{}'. Example: {{"file": "{}", "start_line": 1, "end_line": 50}}"#,
                    file.filename, file.filename
                ),
            ),
            is_error: true,
        },
    }
}
