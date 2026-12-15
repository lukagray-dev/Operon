//! Structured 3-part error types for `web_fetch`.

use crate::tools::dispatcher::format_tool_error;

/// Errors returned by [`super::executor`] formatted into Operon's 3-part recovery banner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebFetchError {
    /// URL failed scheme or syntax validation or targeted a blocked SSRF destination.
    InvalidOrBlockedUrl {
        /// Target URL attempted.
        url: String,
        /// Specific reason it was blocked.
        reason: String,
    },
    /// Upstream HTTP request failed or returned a non-2xx status code.
    HttpError {
        /// Target URL attempted.
        url: String,
        /// Optional HTTP status code.
        status: Option<u16>,
        /// Diagnostic message.
        reason: String,
    },
    /// Response body was a binary or non-textual MIME type (`application/pdf`, `image/*`, etc.).
    UnsupportedContentType {
        /// Target URL attempted.
        url: String,
        /// Reported `Content-Type` header.
        content_type: String,
    },
}

impl WebFetchError {
    /// Formats this error into Operon's 3-part raw-text banner.
    #[must_use]
    pub fn to_banner(&self) -> String {
        match self {
            Self::InvalidOrBlockedUrl { url, reason } => format_tool_error(
                "Invalid URL",
                "web_fetch",
                reason,
                &format!("Blocked URL: {url}"),
                "Provide a public `http://` or `https://` URL (loopback, link-local, private IPs, and `file://` are disallowed). Example: {\"url\": \"https://example.com\"}",
            ),
            Self::HttpError {
                url,
                status,
                reason,
            } => {
                let status_ctx = status
                    .map(|c| format!("HTTP {c} from {url}"))
                    .unwrap_or_else(|| format!("Target URL: {url}"));
                format_tool_error(
                    "Fetch Failed",
                    "web_fetch",
                    reason,
                    &status_ctx,
                    "Verify the URL is reachable and publicly accessible, or search for an alternate mirror via `web_search`.",
                )
            }
            Self::UnsupportedContentType { url, content_type } => format_tool_error(
                "Unsupported Content Type",
                "web_fetch",
                &format!(
                    "Cannot extract readable Markdown from binary/non-text MIME type '{content_type}'."
                ),
                &format!("Target URL: {url}"),
                "Fetch an HTML, Markdown, JSON, or plain-text page instead.",
            ),
        }
    }
}
