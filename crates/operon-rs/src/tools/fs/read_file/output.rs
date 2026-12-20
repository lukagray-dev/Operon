//! Raw-text output formatting for `read_file`.

/// Formats an inline error banner (`docs/TOOLS-AND-RESEARCH.md` §2.1).
#[must_use]
pub fn format_entry_error(display_path: &str, message: &str) -> String {
    format!("=== {display_path} | ERROR: {message} ===")
}
