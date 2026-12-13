//! Error formatting helpers for `browser_tabs`.

use crate::tools::browser::{BrowserHostError, format_browser_host_error};

/// Converts a [`BrowserHostError`] into the canonical 3-part `browser_tabs` error banner.
#[must_use]
pub fn format_tabs_error(err: &BrowserHostError) -> String {
    format_browser_host_error("browser_tabs", err)
}
