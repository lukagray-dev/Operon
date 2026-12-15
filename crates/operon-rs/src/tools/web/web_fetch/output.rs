//! Pure raw-text formatter for `web_fetch` (`docs/TOOLS-AND-RESEARCH.md` §3.3).

/// Extracted readable webpage content returned by [`super::executor`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchedWebPage {
    /// Final resolved URL (after any validated HTTP redirects).
    pub final_url: String,
    /// Extracted `<title>` (or fallback URL/host label).
    pub title: String,
    /// Short plain-text snippet derived from the page body (used for `session.sources`).
    pub snippet: String,
    /// Clean Markdown (or plain text) truncated to `max_chars`.
    pub markdown: String,
    /// Whether `markdown` was truncated at `max_chars`.
    pub truncated: bool,
    /// Original character count before truncation.
    pub original_chars: usize,
}

/// Formats a fetched webpage into `=== Fetched [n]: <Title> (<URL>) ===` (or unindexed in Work mode).
#[must_use]
pub fn format_fetched_page(source_index: Option<u32>, page: &FetchedWebPage) -> String {
    let header = match source_index {
        Some(idx) => format!(
            "=== Fetched [{idx}]: {} ({}) ===",
            page.title, page.final_url
        ),
        None => format!("=== Fetched: {} ({}) ===", page.title, page.final_url),
    };

    if page.markdown.trim().is_empty() {
        return format!("{header}\n(Page contained no extractable readable text.)");
    }

    format!("{header}\n{}", page.markdown)
}
