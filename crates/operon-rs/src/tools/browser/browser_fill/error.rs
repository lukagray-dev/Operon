//! Error formatting helpers for `browser_fill`.

use crate::tools::browser::{BrowserHostError, format_browser_host_error};

/// Converts a [`BrowserHostError`] into the canonical 3-part `browser_fill` error banner.
#[must_use]
pub fn format_fill_error(err: &BrowserHostError) -> String {
    format_browser_host_error("browser_fill", err)
}
