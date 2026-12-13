//! Raw-text output formatting for `glob_search`.

/// Formats matching workspace paths or a non-empty 0-match broadening hint.
#[must_use]
pub fn format_glob_matches(
    pattern: &str,
    base_dir_display: &str,
    matches: &[String],
    total_found: usize,
) -> String {
    if matches.is_empty() {
        return format!(
            "=== (\"{pattern}\") in {base_dir_display} (0 matches) ===\nHint: Broaden the pattern (e.g. `**/*<name>*`) or inspect the root directory with `list_dir`."
        );
    }

    let mut lines = Vec::with_capacity(matches.len() + 2);
    lines.push(format!(
        "=== (\"{pattern}\") in {base_dir_display} ({} match(es)) ===",
        matches.len()
    ));
    lines.extend(matches.iter().cloned());
    if total_found > matches.len() {
        lines.push(format!(
            "[... showing first {} of {} total matches; narrow the glob or pass a subdirectory in `path` ...]",
            matches.len(),
            total_found
        ));
    }
    lines.join("\n")
}
