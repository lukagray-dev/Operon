//! Error formatting helpers for `browser_navigate`.

use crate::tools::browser::{BrowserHostError, format_browser_host_error};

/// Converts a [`BrowserHostError`] into the canonical 3-part `browser_navigate` error banner.
#[must_use]
pub fn format_navigate_error(err: &BrowserHostError) -> String {
    format_browser_host_error("browser_navigate", err)
}
