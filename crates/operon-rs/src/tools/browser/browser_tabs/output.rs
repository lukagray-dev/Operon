//! Pure raw-text formatter for `browser_tabs` (`docs/TOOLS-AND-RESEARCH.md` §4.1).

use crate::tools::browser::BrowserTabsResult;

/// Formats open browser tabs into Operon's raw-text banner format.
#[must_use]
pub fn format_tabs_result(res: &BrowserTabsResult) -> String {
    let tab_noun = if res.tabs.len() == 1 { "tab" } else { "tabs" };
    let active_part = match res.active_tab_id {
        Some(id) => format!("; active: {id}"),
        None => String::new(),
    };

    let mut out = format!(
        "=== Open Browser Tabs ({} {tab_noun}{active_part}) ===",
        res.tabs.len()
    );

    if let Some(note) = res.note.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        out.push_str(&format!("\n{note}"));
    }

    if res.tabs.is_empty() {
        out.push_str("\n(no open HTTP(S) tabs; use action=\"open\" with a URL to open one)");
        return out;
    }

    for tab in &res.tabs {
        let marker = if tab.active { "* " } else { "  " };
        let active_tag = if tab.active { "(active) " } else { "" };
        let title = if tab.title.trim().is_empty() {
            tab.url.as_str()
        } else {
            tab.title.trim()
        };
        out.push_str(&format!(
            "\n{marker}[{}] {active_tag}{title} | {}",
            tab.id, tab.url
        ));
    }

    out
}
