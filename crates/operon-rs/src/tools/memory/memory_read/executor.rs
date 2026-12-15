//! Executor for `memory_read` scoped strictly to `~/.operon/memory/` with range support.

use std::sync::Arc;

use crate::config::atomic::PathLockRegistry;
use crate::config::paths::OperonPaths;
use crate::tools::fs::shared::range::{
    format_sliced_file_block, parse_path_and_range, slice_text_by_range,
};
use crate::tools::memory::read_memory_file;

use super::args::MemoryReadArgs;
use super::error::format_memory_read_error;
use super::output::format_memory_entry_error;

/// Outcome of executing `memory_read`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryReadExecution {
    /// Combined raw-text output matching `read_files` banners.
    pub content: String,
    /// `true` only when every requested memory path fails.
    pub is_error: bool,
}

/// Reads one or multiple Markdown memory files safely.
pub async fn execute(
    paths: &OperonPaths,
    locks: &Arc<PathLockRegistry>,
    args: &MemoryReadArgs,
) -> MemoryReadExecution {
    let mut blocks = Vec::with_capacity(args.paths.len());
    let mut ok_count = 0usize;
    let mut fail_count = 0usize;
    let mut last_err: Option<(String, String, String)> = None;

    for raw_entry in &args.paths {
        let (clean_name, range) = match parse_path_and_range(raw_entry) {
            Ok(pair) => pair,
            Err((what, fix)) => {
                fail_count += 1;
                last_err = Some((what.clone(), format!("Entry: '{raw_entry}'"), fix.clone()));
                blocks.push(format_memory_entry_error(
                    raw_entry,
                    &format!("{what} {fix}"),
                ));
                continue;
            }
        };

        let file = match read_memory_file(paths, locks, &clean_name).await {
            Ok(f) => f,
            Err(err) => {
                fail_count += 1;
                let msg = err.to_string();
                last_err = Some((
                    msg.clone(),
                    format!("Requested memory file: '{clean_name}'"),
                    r#"Use `memory_list` to verify available `.md` files inside ~/.operon/memory/."#
                        .to_string(),
                ));
                blocks.push(format_memory_entry_error(&clean_name, &msg));
                continue;
            }
        };

        match slice_text_by_range(&file.filename, &file.content, range) {
            Ok(sliced) => {
                ok_count += 1;
                blocks.push(format_sliced_file_block(&file.filename, &sliced));
            }
            Err(range_err) => {
                fail_count += 1;
                last_err = Some((
                    range_err.clone(),
                    format!("Memory file: '{}'", file.filename),
                    format!(
                        r#"Retry with a valid `#start-end` range inside '{}'."#,
                        file.filename
                    ),
                ));
                blocks.push(format_memory_entry_error(&file.filename, &range_err));
            }
        }
    }

    if ok_count == 0
        && fail_count == 1
        && let Some((what, ctx, fix)) = last_err
    {
        return MemoryReadExecution {
            content: format_memory_read_error(&what, &ctx, &fix),
            is_error: true,
        };
    }

    MemoryReadExecution {
        content: blocks.join("\n"),
        is_error: ok_count == 0,
    }
}
