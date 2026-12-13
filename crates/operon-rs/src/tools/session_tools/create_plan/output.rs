//! Raw-text output formatting for `create_plan`.

use std::path::Path;

/// Formats `=== Plan Created ===` banner (`docs/TOOLS-AND-RESEARCH.md` §3.8).
#[must_use]
pub fn format_plan_created(plan_path: &Path) -> String {
    format!(
        "=== Plan Created ===\nPath: {}\nNote: Please ensure `.operon/` is added to `.gitignore` if this workspace is a git repository, then continue with your tasks. Use standard filesystem tools (`read_files`, `edit_file`, `write_file`) to update this plan or write `SUMMARY.md` inside `.operon/` on subsequent turns.",
        plan_path.display()
    )
}
