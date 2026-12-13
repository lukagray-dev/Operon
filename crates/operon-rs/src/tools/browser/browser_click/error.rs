//! Error formatting helpers for `browser_click`.

use crate::tools::browser::{BrowserHostError, format_browser_host_error};

/// Converts a [`BrowserHostError`] into the canonical 3-part `browser_click` error banner.
#[must_use]
pub fn format_click_error(err: &BrowserHostError) -> String {
    format_browser_host_error("browser_click", err)
}
