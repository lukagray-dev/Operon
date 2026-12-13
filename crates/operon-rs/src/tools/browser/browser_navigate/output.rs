//! Pure raw-text formatter for `browser_navigate` (`docs/TOOLS-AND-RESEARCH.md` §4.2).

use crate::tools::browser::BrowserNavigateResult;

/// Formats navigation outcome into Operon's raw-text banner format.
#[must_use]
pub fn format_navigate_result(res: &BrowserNavigateResult) -> String {
    let title = if res.title.trim().is_empty() {
        res.url.as_str()
    } else {
        res.title.trim()
    };
    let status = if res.status.trim().is_empty() {
        "loaded (refs cleared; call browser_snapshot to inspect elements)"
    } else {
        res.status.trim()
    };
    format!(
        "=== Navigated Tab {} ===\nTitle: {title}\nURL: {}\nStatus: {status}",
        res.tab_id, res.url
    )
}
