//! Pure raw-text formatter for `web_search` (`docs/TOOLS-AND-RESEARCH.md` §3.2).

/// Single parsed search result item returned by DuckDuckGo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchResultItem {
    /// Human-readable page title.
    pub title: String,
    /// Target HTTP/HTTPS URL (with DuckDuckGo redirect wrappers unwrapped).
    pub url: String,
    /// Short descriptive snippet text.
    pub snippet: String,
}

/// Formats indexed search results into Operon's raw-text banner format.
///
/// Guarantees a non-empty status header even when `results` has `0` items.
#[must_use]
pub fn format_search_results(query: &str, indexed: &[(usize, &SearchResultItem)]) -> String {
    if indexed.is_empty() {
        return format!(
            "=== Web Search: \"{query}\" (0 results) ===\nNo search results matched this query. Try broader or fewer keywords, or remove overly restrictive quotes."
        );
    }

    let noun = if indexed.len() == 1 {
        "result"
    } else {
        "results"
    };
    let mut out = format!("=== Web Search: \"{query}\" ({} {noun}) ===", indexed.len());

    for (idx, item) in indexed {
        out.push_str(&format!("\n[{idx}] {}\nURL: {}", item.title, item.url));
        if !item.snippet.trim().is_empty() {
            out.push_str(&format!("\nSnippet: {}", item.snippet.trim()));
        }
        out.push('\n');
    }

    out.trim_end().to_string()
}
