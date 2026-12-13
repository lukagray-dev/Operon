//! Raw-text output formatting for `memory_delete`.

/// Formats `=== Deleted memory/<file> ===`.
#[must_use]
pub fn format_memory_deleted(filename: &str) -> String {
    format!("=== Deleted memory/{filename} ===")
}
