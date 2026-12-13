//! Raw-text formatting for `list_dir`.

use crate::tools::fs::shared::binary::format_human_size;

/// Single listed entry produced by `list_dir`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedEntry {
    /// Relative display path (`/` separators; directories end with `/`).
    pub display_name: String,
    /// `true` for directories, `false` for files.
    pub is_dir: bool,
    /// Computed byte size.
    pub size_bytes: u64,
}

/// Formats `list_dir` entries into canonical `=== Listing contents ... ===` raw text.
#[must_use]
pub fn format_listing(display_dir: &str, entries: &[ListedEntry], truncated: bool) -> String {
    if entries.is_empty() {
        return format!(
            "=== Listing contents inside \"{display_dir}\" (0 items; directory is empty) ==="
        );
    }

    let mut lines = Vec::with_capacity(entries.len() + 2);
    lines.push(format!(
        "=== Listing contents inside \"{display_dir}\" with sizes ({} items) ===",
        entries.len()
    ));

    for entry in entries {
        let tag = if entry.is_dir { "[DIR]" } else { "[FILE]" };
        let size = format_human_size(entry.size_bytes);
        lines.push(format!("{tag} {} # {size}", entry.display_name));
    }

    if truncated {
        lines.push("[... listing truncated at 1,000 entries; pass a deeper subdirectory path or narrow with glob_search ...]".to_string());
    }

    lines.join("\n")
}
