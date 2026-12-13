//! Raw-text output formatting for `memory_read`.

/// Formats a per-entry inline error block for partial multi-file memory reads.
#[must_use]
pub fn format_memory_entry_error(filename: &str, message: &str) -> String {
    format!("=== {filename} | ERROR: {message} ===")
}
