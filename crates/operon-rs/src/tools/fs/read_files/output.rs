//! Raw-text output formatting for `read_files`.

/// Formats a per-entry inline error banner for partial multi-file reads (`docs/TOOLS-AND-RESEARCH.md` §2.1).
#[must_use]
pub fn format_entry_error(display_path: &str, message: &str) -> String {
    format!("=== {display_path} | ERROR: {message} ===")
}
