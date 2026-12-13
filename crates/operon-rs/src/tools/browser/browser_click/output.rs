//! Pure raw-text formatter for `browser_click` (`docs/TOOLS-AND-RESEARCH.md` §4.4).

use crate::tools::browser::BrowserClickResult;

/// Formats click outcome into Operon's raw-text banner format.
#[must_use]
pub fn format_click_result(res: &BrowserClickResult) -> String {
    let label_part = if res.label.trim().is_empty() {
        String::new()
    } else {
        format!(" \"{}\"", res.label.trim())
    };
    format!(
        "=== Clicked [{}] {}{} (Tab {}) ===\nCurrent URL: {}",
        res.r#ref, res.role, label_part, res.tab_id, res.current_url
    )
}
