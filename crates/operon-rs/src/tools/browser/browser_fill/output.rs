//! Pure raw-text formatter for `browser_fill` (`docs/TOOLS-AND-RESEARCH.md` §4.5).

use crate::tools::browser::BrowserFillResult;

/// Formats batch field-fill outcomes into Operon's raw-text banner format.
///
/// Avoids echoing raw sensitive input values back in verbose logs; reports selected
/// combobox/select labels cleanly.
#[must_use]
pub fn format_fill_result(res: &BrowserFillResult) -> (String, bool) {
    let total = res.outcomes.len();
    let ok_count = res.outcomes.iter().filter(|o| o.ok).count();
    let any_failed = ok_count < total;

    let mut out = format!(
        "=== Filled {ok_count} of {total} field(s) (Tab {}) ===",
        res.tab_id
    );
    for item in &res.outcomes {
        let label_part = if item.label.trim().is_empty() {
            String::new()
        } else {
            format!(" \"{}\"", item.label.trim())
        };
        if item.ok {
            let suffix = item
                .selected_value
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| format!(" -> \"{s}\""))
                .unwrap_or_default();
            out.push_str(&format!(
                "\n[OK] [{}] {}{label_part}{suffix}",
                item.r#ref, item.role
            ));
        } else {
            let reason = item
                .error
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Failed to update field.");
            out.push_str(&format!(
                "\n[FAILED] [{}] {}{label_part}: {reason}",
                item.r#ref, item.role
            ));
        }
    }

    (out, any_failed)
}
