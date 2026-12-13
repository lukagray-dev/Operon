//! Raw-text output formatting for `view_media`.

use crate::tools::fs::shared::binary::format_human_size;

/// Single loaded media file entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedMediaSummary {
    /// Display path passed to `view_media`.
    pub path: String,
    /// Detected MIME type.
    pub mime_type: String,
    /// Byte length.
    pub size_bytes: u64,
}

/// Formats `=== Loaded N media file(s) ===` confirmation text.
#[must_use]
pub fn format_loaded_media(entries: &[LoadedMediaSummary]) -> String {
    let mut lines = Vec::with_capacity(entries.len() + 1);
    lines.push(format!("=== Loaded {} media file(s) ===", entries.len()));
    for entry in entries {
        lines.push(format!(
            "[OK] {} ({}, {})",
            entry.path,
            entry.mime_type,
            format_human_size(entry.size_bytes)
        ));
    }
    lines.join("\n")
}
