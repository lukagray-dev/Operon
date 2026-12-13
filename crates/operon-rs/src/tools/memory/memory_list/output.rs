//! Raw-text output formatting for `memory_list`.

use crate::tools::fs::shared::binary::format_human_size;
use crate::tools::memory::MemoryFileEntry;

/// Formats memory files into `=== Memory Files (N items) ===`.
#[must_use]
pub fn format_memory_list(entries: &[MemoryFileEntry]) -> String {
    if entries.is_empty() {
        return "=== Memory Files (0 items; ~/.operon/memory/ is empty) ===".to_string();
    }
    let mut lines = Vec::with_capacity(entries.len() + 1);
    lines.push(format!("=== Memory Files ({} items) ===", entries.len()));
    for entry in entries {
        lines.push(format!(
            "[FILE] {} # {}",
            entry.filename,
            format_human_size(entry.size_bytes)
        ));
    }
    lines.join("\n")
}
