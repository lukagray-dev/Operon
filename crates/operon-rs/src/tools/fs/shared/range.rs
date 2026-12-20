//! Forgiving line-range parser (`#start-end`, `#Lstart-Lend`, `#start-EOF`, `:start-end`).
//!
//! What this file does:
//! - Splits a raw path argument into `(file_path, Option<ParsedRange>)` without breaking
//!   Windows drive letters (`C:\...`) or literal filenames containing `#` (e.g. `issue#42.md`).
//! - Extracts 1-indexed inclusive line slices and enforces the 1,000-line context-window cap
//!   when no explicit range is requested.
//!
//! How it connects:
//! - Reused by `tools::fs::read_file` and `tools::memory::memory_read`.

use crate::tools::dispatcher::ReadRange;

/// Maximum number of lines returned when reading a file without an explicit `#` range.
pub const FULL_READ_LINE_CAP: usize = 1_000;

/// Parsed 1-indexed inclusive line range request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParsedLineRange {
    /// First line to read (1-indexed, `>= 1`).
    pub start_line: usize,
    /// Last line to read (inclusive), or `None` for `EOF`.
    pub end_line: Option<usize>,
}

impl ParsedLineRange {
    /// Converts this parsed range into a [`ReadRange`] for `ReadLedger`.
    #[must_use]
    pub const fn to_read_range(self) -> ReadRange {
        ReadRange {
            start_line: self.start_line,
            end_line: self.end_line,
        }
    }
}

/// Splits `raw` into `(clean_path, Option<ParsedLineRange>)`, rejecting malformed range
/// suffixes that clearly attempt a range (e.g. `#10-5` or `#0-10` or `#abc-def`) with an
/// actionable error tuple `(what_failed, how_to_fix)`.
pub fn parse_path_and_range(
    raw: &str,
) -> std::result::Result<(String, Option<ParsedLineRange>), (String, String)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err((
            "File path entry must not be empty.".to_string(),
            r#"Example: {"paths": ["src/lib.rs#1-50"]}"#.to_string(),
        ));
    }

    if let Some(pos) = trimmed.rfind('#')
        && pos > 0
    {
        let suffix = &trimmed[pos + 1..];
        if looks_like_range_attempt(suffix) {
            let parsed = parse_range_spec(suffix)?;
            return Ok((trimmed[..pos].to_string(), Some(parsed)));
        }
    }

    if let Some(pos) = trimmed.rfind(':') {
        let is_windows_drive = pos == 1
            && trimmed
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphabetic);
        if !is_windows_drive && pos > 0 {
            let suffix = &trimmed[pos + 1..];
            if looks_like_range_attempt(suffix) {
                let parsed = parse_range_spec(suffix)?;
                return Ok((trimmed[..pos].to_string(), Some(parsed)));
            }
        }
    }

    Ok((trimmed.to_string(), None))
}

fn looks_like_range_attempt(suffix: &str) -> bool {
    if !suffix.contains('-') {
        return false;
    }
    let Some((left, right)) = suffix.split_once('-') else {
        return false;
    };
    let left_clean = left
        .strip_prefix('L')
        .or_else(|| left.strip_prefix('l'))
        .unwrap_or(left);
    let left_digits = !left_clean.is_empty() && left_clean.bytes().all(|b| b.is_ascii_digit());
    let right_clean = right
        .strip_prefix('L')
        .or_else(|| right.strip_prefix('l'))
        .unwrap_or(right);
    let right_valid_shape = right.eq_ignore_ascii_case("eof")
        || (!right_clean.is_empty() && right_clean.bytes().all(|b| b.is_ascii_digit()));
    left_digits && right_valid_shape
}

fn parse_range_spec(spec: &str) -> std::result::Result<ParsedLineRange, (String, String)> {
    let example =
        r#"Use `#start-end` or `#start-EOF` with 1-indexed lines (e.g. `src/lib.rs#1-25`)."#;
    let Some((left, right)) = spec.split_once('-') else {
        return Err((
            format!("Invalid range suffix '#{spec}'."),
            example.to_string(),
        ));
    };

    let left_clean = left
        .strip_prefix('L')
        .or_else(|| left.strip_prefix('l'))
        .unwrap_or(left);
    let start_line: usize = left_clean.parse().map_err(|_| {
        (
            format!("Invalid start line in range '#{spec}'."),
            example.to_string(),
        )
    })?;
    if start_line == 0 {
        return Err((
            format!("Line numbers are 1-indexed; start line cannot be 0 in '#{spec}'."),
            example.to_string(),
        ));
    }

    if right.eq_ignore_ascii_case("eof") {
        return Ok(ParsedLineRange {
            start_line,
            end_line: None,
        });
    }

    let right_clean = right
        .strip_prefix('L')
        .or_else(|| right.strip_prefix('l'))
        .unwrap_or(right);
    let end_line: usize = right_clean.parse().map_err(|_| {
        (
            format!("Invalid end line in range '#{spec}'."),
            example.to_string(),
        )
    })?;

    if end_line < start_line {
        return Err((
            format!(
                "Invalid line range '#{spec}': end line ({end_line}) is smaller than start line ({start_line})."
            ),
            format!("Swap or widen the range, e.g. `#{end_line}-{start_line}`."),
        ));
    }

    Ok(ParsedLineRange {
        start_line,
        end_line: Some(end_line),
    })
}

/// Extracted slice from a UTF-8 text file alongside header metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlicedFileText {
    /// 1-indexed starting line actually returned.
    pub actual_start: usize,
    /// 1-indexed ending line actually returned (0 if file is empty).
    pub actual_end: usize,
    /// Total line count in the file.
    pub total_lines: usize,
    /// Whether `end_line` was `EOF` (`#start-EOF`).
    pub is_eof: bool,
    /// Whether the 1,000-line full-read cap truncated the output.
    pub capped_at_limit: bool,
    /// Joined text content for the selected slice.
    pub text: String,
}

/// Slices `content` according to an optional [`ParsedLineRange`] and enforces the
/// 1,000-line cap when no range is specified.
pub fn slice_text_by_range(
    display_path: &str,
    content: &str,
    range: Option<ParsedLineRange>,
) -> std::result::Result<SlicedFileText, String> {
    let lines: Vec<&str> = content.lines().collect();
    let total_lines = lines.len();

    if total_lines == 0 {
        if let Some(r) = range
            && r.start_line > 1
        {
            return Err(format!(
                "File '{display_path}' is empty (0 lines); requested #{}-{} cannot be satisfied.",
                r.start_line,
                r.end_line
                    .map_or_else(|| "EOF".to_string(), |e| e.to_string())
            ));
        }
        return Ok(SlicedFileText {
            actual_start: 1,
            actual_end: 0,
            total_lines: 0,
            is_eof: range.is_some_and(|r| r.end_line.is_none()),
            capped_at_limit: false,
            text: String::new(),
        });
    }

    match range {
        Some(r) => {
            if r.start_line > total_lines {
                return Err(format!(
                    "File has {total_lines} lines; requested #{}-{}. Retry with #1-{total_lines}.",
                    r.start_line,
                    r.end_line
                        .map_or_else(|| "EOF".to_string(), |e| e.to_string())
                ));
            }
            let end_line = r.end_line.unwrap_or(total_lines).min(total_lines);
            let slice = &lines[r.start_line - 1..end_line];
            Ok(SlicedFileText {
                actual_start: r.start_line,
                actual_end: end_line,
                total_lines,
                is_eof: r.end_line.is_none(),
                capped_at_limit: false,
                text: slice.join("\n"),
            })
        }
        None => {
            let capped = total_lines > FULL_READ_LINE_CAP;
            let actual_end = total_lines.min(FULL_READ_LINE_CAP);
            let slice = &lines[..actual_end];
            Ok(SlicedFileText {
                actual_start: 1,
                actual_end,
                total_lines,
                is_eof: false,
                capped_at_limit: capped,
                text: slice.join("\n"),
            })
        }
    }
}

/// Formats a [`SlicedFileText`] banner matching `docs/TOOLS-AND-RESEARCH.md` §2.1.
#[must_use]
pub fn format_sliced_file_block(display_path: &str, sliced: &SlicedFileText) -> String {
    format_sliced_file_block_impl(display_path, sliced, false)
}

/// Formats a [`SlicedFileText`] banner with `L<n>: ` line prefixes so callers can
/// reference exact line numbers without manually counting lines.
#[must_use]
pub fn format_sliced_file_block_numbered(display_path: &str, sliced: &SlicedFileText) -> String {
    format_sliced_file_block_impl(display_path, sliced, true)
}

fn format_sliced_file_block_impl(
    display_path: &str,
    sliced: &SlicedFileText,
    numbered: bool,
) -> String {
    if sliced.total_lines == 0 {
        return format!("=== {display_path} | Empty file (0 lines) ===");
    }
    let header = if sliced.capped_at_limit {
        format!(
            "=== {display_path} | Line 1 to {FULL_READ_LINE_CAP}: File is too big ({} lines total). Complete file reading may bloat your context window. Use `start_line` and `end_line` to read targeted ranges ===",
            sliced.total_lines
        )
    } else if sliced.is_eof {
        format!(
            "=== {display_path} | Line {} to End Of File ===",
            sliced.actual_start
        )
    } else {
        format!(
            "=== {display_path} | Line {} to {} ===",
            sliced.actual_start, sliced.actual_end
        )
    };
    if !numbered {
        return format!("{header}\n{}", sliced.text);
    }
    let numbered_lines = sliced
        .text
        .split('\n')
        .enumerate()
        .map(|(idx, line)| format!("L{}: {line}", sliced.actual_start + idx))
        .collect::<Vec<_>>()
        .join("\n");
    format!("{header}\n{numbered_lines}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ranges_and_preserves_windows_drives_and_literal_hashes() {
        let (p1, r1) = parse_path_and_range("src/main.rs#1-25").unwrap();
        assert_eq!(p1, "src/main.rs");
        assert_eq!(
            r1,
            Some(ParsedLineRange {
                start_line: 1,
                end_line: Some(25)
            })
        );

        let (p2, r2) = parse_path_and_range("src/main.rs#L45-EOF").unwrap();
        assert_eq!(p2, "src/main.rs");
        assert_eq!(
            r2,
            Some(ParsedLineRange {
                start_line: 45,
                end_line: None
            })
        );

        let (p3, r3) = parse_path_and_range(r"C:\Operon\issue#12\notes.md").unwrap();
        assert_eq!(p3, r"C:\Operon\issue#12\notes.md");
        assert_eq!(r3, None);

        assert!(parse_path_and_range("src/main.rs#0-10").is_err());
        assert!(parse_path_and_range("src/main.rs#20-10").is_err());
    }

    #[test]
    fn enforces_1000_line_cap_and_out_of_range_diagnostics() {
        let big = (1..=1205)
            .map(|i| format!("line {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let sliced = slice_text_by_range("big.txt", &big, None).unwrap();
        assert!(sliced.capped_at_limit);
        assert_eq!(sliced.actual_end, 1000);
        assert_eq!(sliced.total_lines, 1205);

        let out = format_sliced_file_block("big.txt", &sliced);
        assert!(out.contains("File is too big (1205 lines total)"));

        let numbered = format_sliced_file_block_numbered(
            "slice.rs",
            &SlicedFileText {
                actual_start: 10,
                actual_end: 12,
                total_lines: 20,
                is_eof: false,
                capped_at_limit: false,
                text: "a\nb\nc".to_string(),
            },
        );
        assert_eq!(
            numbered,
            "=== slice.rs | Line 10 to 12 ===\nL10: a\nL11: b\nL12: c"
        );

        let err = slice_text_by_range(
            "big.txt",
            "a\nb\nc",
            Some(ParsedLineRange {
                start_line: 10,
                end_line: Some(20),
            }),
        )
        .unwrap_err();
        assert!(err.contains("File has 3 lines; requested #10-20. Retry with #1-3."));
    }
}
