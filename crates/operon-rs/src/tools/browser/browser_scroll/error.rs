//! Error formatting helpers for `browser_scroll`.

use crate::tools::browser::{BrowserHostError, format_browser_host_error};

/// Converts a [`BrowserHostError`] into the canonical 3-part `browser_scroll` error banner.
#[must_use]
pub fn format_scroll_error(err: &BrowserHostError) -> String {
    format_browser_host_error("browser_scroll", err)
}
