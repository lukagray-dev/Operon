//! Pure raw-text formatter for `browser_scroll` (`docs/TOOLS-AND-RESEARCH.md` §4.6).

use crate::tools::browser::BrowserScrollResult;

/// Formats scroll position outcome into Operon's raw-text banner format.
#[must_use]
pub fn format_scroll_result(res: &BrowserScrollResult) -> String {
    format!(
        "=== Scrolled {} on Tab {} ===\nViewport offset: y={}px / scrollHeight={}px",
        res.direction.as_str(),
        res.tab_id,
        res.y_offset,
        res.scroll_height
    )
}
