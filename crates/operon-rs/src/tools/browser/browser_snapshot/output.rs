//! Pure raw-text formatter for `browser_snapshot` (`docs/TOOLS-AND-RESEARCH.md` §4.3).

use crate::tools::browser::{BrowserSnapshotElement, BrowserSnapshotResult};

/// Formats snapshot elements and readable text cleanly within `max_chars`.
#[must_use]
pub fn format_snapshot_result(
    res: &BrowserSnapshotResult,
    max_chars: usize,
    screenshot_note: Option<&str>,
) -> String {
    let title = if res.title.trim().is_empty() {
        res.url.as_str()
    } else {
        res.title.trim()
    };

    let mut out = format!(
        "=== Browser Snapshot (Tab {}: {title}) ===\nURL: {}",
        res.tab_id, res.url
    );

    if let Some(note) = screenshot_note.map(str::trim).filter(|s| !s.is_empty()) {
        out.push_str(&format!("\n{note}"));
    }

    out.push_str("\n--- Interactive Elements ---");
    if res.elements.is_empty() {
        out.push_str("\n(no interactive elements detected)");
    } else {
        for el in &res.elements {
            out.push('\n');
            out.push_str(&format_element_line(el));
        }
    }

    out.push_str("\n--- Page Text ---\n");
    let page_text = res.page_text.trim();
    if page_text.is_empty() {
        out.push_str("(page has no visible text)");
    } else {
        let remaining = max_chars.saturating_sub(out.chars().count());
        if remaining == 0 {
            out.push_str("[... page text omitted due to max_chars budget ...]");
        } else {
            let text_chars = page_text.chars().count();
            if text_chars > remaining {
                let slice: String = page_text.chars().take(remaining).collect();
                out.push_str(&slice);
                out.push_str("\n[... page text truncated at max_chars limit ...]");
            } else {
                out.push_str(page_text);
                if res.truncated {
                    out.push_str("\n[... page text truncated at max_chars limit ...]");
                }
            }
        }
    }

    out
}

fn format_element_line(el: &BrowserSnapshotElement) -> String {
    let mut line = if el.name.trim().is_empty() {
        format!("[{}] {}", el.r#ref, el.role)
    } else {
        format!("[{}] {} \"{}\"", el.r#ref, el.role, el.name.trim())
    };

    let mut attrs: Vec<String> = Vec::new();
    if el.required {
        attrs.push("required".to_string());
    }
    if el.disabled {
        attrs.push("disabled".to_string());
    }
    if let Some(checked) = el.checked {
        attrs.push(format!("checked={checked}"));
    }
    if let Some(val) = &el.value {
        attrs.push(format!("value=\"{val}\""));
    }
    if !el.options.is_empty() {
        let joined: Vec<String> = el
            .options
            .iter()
            .take(12)
            .map(|o| format!("\"{o}\""))
            .collect();
        let suffix = if el.options.len() > 12 { ", ..." } else { "" };
        attrs.push(format!("options: [{}{suffix}]", joined.join(", ")));
    }

    if !attrs.is_empty() {
        line.push_str(&format!(" ({})", attrs.join(", ")));
    }
    line
}
