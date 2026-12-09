//! Structured 3-part error types for `web_search`.

use crate::tools::dispatcher::format_tool_error;

/// Errors returned by [`super::executor`] formatted into Operon's 3-part recovery banner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebSearchError {
    /// Upstream network/HTTP failure querying DuckDuckGo.
    Network(String),
    /// DuckDuckGo returned an HTTP error or anti-bot/rate-limit challenge page.
    RateLimitedOrBlocked {
        /// Human-readable status or challenge note.
        detail: String,
    },
    /// HTML parser could not locate valid markup structure.
    ParseFailure(String),
}

impl WebSearchError {
    /// Formats this error into Operon's 3-part raw-text banner (`What failed` / `Context` / `How to fix`).
    #[must_use]
    pub fn to_banner(&self) -> String {
        match self {
            Self::Network(msg) => format_tool_error(
                "Network Error",
                "web_search",
                msg,
                "Failed while contacting DuckDuckGo search endpoint.",
                "Retry with a concise query or verify internet connectivity.",
            ),
            Self::RateLimitedOrBlocked { detail } => format_tool_error(
                "Search Unavailable",
                "web_search",
                detail,
                "DuckDuckGo temporarily rate-limited or challenged automated requests on both HTML and Lite endpoints.",
                "Wait briefly and retry with a simpler, shorter query (or use `web_fetch` on a known URL).",
            ),
            Self::ParseFailure(msg) => format_tool_error(
                "Parse Error",
                "web_search",
                msg,
                "Received unexpected response markup from search endpoint.",
                "Retry the search with different keywords.",
            ),
        }
    }
}
