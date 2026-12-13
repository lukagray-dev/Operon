//! Error formatting helpers for `browser_snapshot`.

use crate::tools::browser::{BrowserHostError, format_browser_host_error};

/// Converts a [`BrowserHostError`] into the canonical 3-part `browser_snapshot` error banner.
#[must_use]
pub fn format_snapshot_error(err: &BrowserHostError) -> String {
    format_browser_host_error("browser_snapshot", err)
}
