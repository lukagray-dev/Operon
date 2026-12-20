//! Raw-text output formatting and 10,000-char head/tail truncation for `run_command`.

use std::path::Path;

/// Maximum merged `stdout` + `stderr` character count returned to the LLM.
pub const MAX_COMMAND_OUTPUT_CHARS: usize = 10_000;

/// Truncates `raw` cleanly at `MAX_COMMAND_OUTPUT_CHARS`, preserving head + tail
/// and reporting the omitted character count.
#[must_use]
pub fn cap_command_output(raw: &str) -> String {
    let normalized = raw.replace("\r\n", "\n");
    let total_chars = normalized.chars().count();
    if total_chars <= MAX_COMMAND_OUTPUT_CHARS {
        return normalized;
    }
    let half = MAX_COMMAND_OUTPUT_CHARS / 2;
    let omitted = total_chars.saturating_sub(half * 2);
    let head: String = normalized.chars().take(half).collect();
    let tail: String = normalized
        .chars()
        .skip(total_chars.saturating_sub(half))
        .collect();
    format!(
        "{head}\n[... omitted {omitted} characters (showing first {half} and last {half}) ...]\n{tail}"
    )
}

/// Formats command exit status and output (`docs/TOOLS-AND-RESEARCH.md` §3.1).
#[must_use]
pub fn format_command_result(
    exit_code: i32,
    duration_ms: u64,
    cwd: &Path,
    merged_output: &str,
) -> String {
    let trimmed = merged_output.trim_end();
    if exit_code == 0 {
        if trimmed.is_empty() {
            return format!(
                "=== Command exited with code 0 (duration: {duration_ms}ms) | (no stdout/stderr output) ==="
            );
        }
        return format!(
            "=== Command exited with code 0 (duration: {duration_ms}ms) ===\n{}",
            cap_command_output(trimmed)
        );
    }

    let body = if trimmed.is_empty() {
        "(no stdout/stderr output)".to_string()
    } else {
        cap_command_output(trimmed)
    };
    format!(
        "=== Command failed with exit code {exit_code} (duration: {duration_ms}ms) ===\nContext: cwd='{}'\n{body}",
        cwd.display()
    )
}

/// Combines stdout and stderr streams with a clear `--- stderr ---` separator
/// when both streams contain output.
#[must_use]
pub fn merge_streams(stdout: &str, stderr: &str) -> String {
    let out = stdout.trim_end();
    let err = stderr.trim_end();
    match (out.trim().is_empty(), err.trim().is_empty()) {
        (true, true) => String::new(),
        (false, true) => out.to_string(),
        (true, false) => err.to_string(),
        (false, false) => format!("{out}\n--- stderr ---\n{err}"),
    }
}
