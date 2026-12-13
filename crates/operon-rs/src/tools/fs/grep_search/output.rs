//! Raw-text output formatting for `grep_search` and `memory_search`.

/// All matches collected inside a single file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileGrepHits {
    /// Display path for the file header.
    pub file_label: String,
    /// Number of matching lines in this file.
    pub match_count: usize,
    /// Rendered context/match lines (`L10: ...`).
    pub lines: Vec<String>,
}

/// Formats grouped grep hits or a non-empty 0-match hint (`docs/TOOLS-AND-RESEARCH.md` §2.4).
#[must_use]
pub fn format_grep_results(
    pattern: &str,
    searched_labels: &[String],
    file_hits: &[FileGrepHits],
    total_matches: usize,
    truncated: bool,
) -> String {
    if file_hits.is_empty() {
        let scope = if searched_labels.is_empty() {
            ".".to_string()
        } else {
            searched_labels.join(", ")
        };
        return format!(
            "=== 0 matches found for \"{pattern}\" in {scope} ===\nHint: Try `case_sensitive: false`, simplify the regex, or verify filenames with `glob_search`."
        );
    }

    let mut sections = Vec::with_capacity(file_hits.len() + 2);
    for hit in file_hits {
        let mut block = Vec::with_capacity(hit.lines.len() + 1);
        block.push(format!(
            "=== {} ({} match{}) ===",
            hit.file_label,
            hit.match_count,
            if hit.match_count == 1 { "" } else { "es" }
        ));
        block.extend(hit.lines.iter().cloned());
        sections.push(block.join("\n"));
    }

    let mut footer = format!(
        "Showing {total_matches} match(es) across {} file(s).",
        file_hits.len()
    );
    if truncated {
        footer.push_str(" (Result cap reached; refine pattern or paths to see more.)");
    }
    sections.push(footer);
    sections.join("\n\n")
}
