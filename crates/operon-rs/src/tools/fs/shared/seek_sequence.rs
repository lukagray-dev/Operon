//! 6-pass fuzzy line-sequence matcher and sequential hunk patch engine.
//!
//! Adapted from OpenAI Codex's `apply-patch/src/seek_sequence.rs` with Operon-specific
//! enhancements:
//! - Checks exact substring uniqueness first (`count == 1` applies; `count > 1` reports
//!   every matching 1-indexed line number for unambiguous model self-correction).
//! - Falls back across all 6 ordered fuzzy line-sequence passes (`docs/TOOLS-AND-RESEARCH.md` §2.6):
//!   1. Exact line sequence
//!   2. Trailing whitespace ignored (`trim_end`)
//!   3. Leading & trailing whitespace ignored (`trim`)
//!   4. Unicode punctuation normalized (dashes, curly quotes, non-breaking spaces -> ASCII)
//!   5. Case-insensitive trimmed match
//!   6. Case-insensitive Unicode-normalized match
//! - Detects ambiguous matches across every fuzzy pass too (if a pass hits `> 1` site,
//!   aborts that hunk with exact 1-indexed line numbers instead of guessing).
//! - Preserves the original file's dominant line ending (`\r\n` vs `\n`) cleanly.
//!
//! How it connects:
//! - Shared by `tools::fs::edit_file` and `tools::memory::memory_edit`.

/// One search-and-replace edit hunk supplied by `edit_file` or `memory_edit`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextEditHunk {
    /// Target block to locate inside the file.
    pub old_string: String,
    /// Replacement block.
    pub new_string: String,
}

/// Strategy pass that matched a single hunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchPass {
    /// Byte-for-byte substring match.
    ExactSubstring,
    /// Pass 1: exact line sequence match.
    LineExact,
    /// Pass 2: trailing whitespace ignored (`rstrip`).
    LineRstrip,
    /// Pass 3: leading and trailing whitespace ignored (`trim`).
    LineTrim,
    /// Pass 4: Unicode punctuation normalized to ASCII.
    LineUnicodeNormalized,
    /// Pass 5: case-insensitive trimmed line match.
    LineCaseInsensitiveTrim,
    /// Pass 6: case-insensitive Unicode-normalized match.
    LineCaseInsensitiveUnicode,
}

impl MatchPass {
    /// Human-readable label included in `[OK] Hunk N (L..-L..): Applied (...)` output.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::ExactSubstring => "exact match",
            Self::LineExact => "fuzzy pass 1: exact lines",
            Self::LineRstrip => "fuzzy pass 2: rstrip",
            Self::LineTrim => "fuzzy pass 3: trim",
            Self::LineUnicodeNormalized => "fuzzy pass 4: unicode normalized",
            Self::LineCaseInsensitiveTrim => "fuzzy pass 5: case-insensitive trim",
            Self::LineCaseInsensitiveUnicode => "fuzzy pass 6: case-insensitive unicode",
        }
    }
}

/// Outcome of applying a single hunk in sequence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HunkApplyResult {
    /// Hunk applied cleanly at 1-indexed `[start_line..=end_line]`.
    Applied {
        /// 1-based hunk number.
        hunk_index: usize,
        /// 1-indexed start line where the match occurred.
        start_line: usize,
        /// 1-indexed end line of the replaced region (in the pre-hunk buffer).
        end_line: usize,
        /// Pass that succeeded.
        pass: MatchPass,
    },
    /// Hunk failed (not found or ambiguous); buffer was not modified for this hunk.
    Failed {
        /// 1-based hunk number.
        hunk_index: usize,
        /// Diagnostic failure reason.
        reason: String,
        /// Original `old_string` echoed when missing so the model sees what failed.
        failed_old_string: Option<String>,
    },
}

/// Aggregate result of applying `edits` sequentially against a file's text buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SequentialEditOutcome {
    /// Updated buffer text after all succeeding hunks.
    pub updated_text: String,
    /// Per-hunk results in original order.
    pub hunk_results: Vec<HunkApplyResult>,
    /// Number of hunks that succeeded.
    pub applied_count: usize,
    /// Number of hunks that failed.
    pub failed_count: usize,
}

/// Normalizes typographic Unicode dashes, curly quotes, and exotic spaces to plain ASCII.
///
/// Mirrors Codex's `seek_sequence::normalise` helper so plain-ASCII patches still match
/// documents containing typographic punctuation.
#[must_use]
pub fn normalise_unicode_punctuation(s: &str) -> String {
    s.trim()
        .chars()
        .map(|c| match c {
            // Various dash / hyphen code-points -> ASCII '-'
            '\u{2010}' | '\u{2011}' | '\u{2012}' | '\u{2013}' | '\u{2014}' | '\u{2015}'
            | '\u{2212}' => '-',
            // Fancy single quotes -> '\''
            '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}' => '\'',
            // Fancy double quotes -> '"'
            '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{201F}' => '"',
            // Non-breaking space and other odd spaces -> normal space
            '\u{00A0}' | '\u{2002}' | '\u{2003}' | '\u{2004}' | '\u{2005}' | '\u{2006}'
            | '\u{2007}' | '\u{2008}' | '\u{2009}' | '\u{200A}' | '\u{202F}' | '\u{205F}'
            | '\u{3000}' => ' ',
            other => other,
        })
        .collect()
}

/// Finds all starting line indices (0-based) where `pattern` matches `lines` using
/// the tightest pass among the fuzzy line-sequence strategies.
///
/// When `allow_case_insensitive` is `false`, skips passes 5 and 6 so code edits fail
/// loudly on identifier casing mismatches instead of silently patching the wrong symbol.
#[must_use]
pub fn find_sequence_matches_with_options(
    lines: &[&str],
    pattern: &[&str],
    start: usize,
    allow_case_insensitive: bool,
) -> Option<(MatchPass, Vec<usize>)> {
    if pattern.is_empty() || pattern.len() > lines.len() || start > lines.len() - pattern.len() {
        return None;
    }

    type LineEqFn = fn(&str, &str) -> bool;
    let max_start = lines.len() - pattern.len();
    let all_passes: [(MatchPass, LineEqFn); 6] = [
        (MatchPass::LineExact, |a, b| a == b),
        (MatchPass::LineRstrip, |a, b| a.trim_end() == b.trim_end()),
        (MatchPass::LineTrim, |a, b| a.trim() == b.trim()),
        (MatchPass::LineUnicodeNormalized, |a, b| {
            normalise_unicode_punctuation(a) == normalise_unicode_punctuation(b)
        }),
        (MatchPass::LineCaseInsensitiveTrim, |a, b| {
            a.trim().eq_ignore_ascii_case(b.trim())
                || a.trim().to_lowercase() == b.trim().to_lowercase()
        }),
        (MatchPass::LineCaseInsensitiveUnicode, |a, b| {
            normalise_unicode_punctuation(a).to_lowercase()
                == normalise_unicode_punctuation(b).to_lowercase()
        }),
    ];
    let passes = if allow_case_insensitive {
        &all_passes[..]
    } else {
        &all_passes[..4]
    };

    for &(pass, eq_fn) in passes {
        let mut hits = Vec::new();
        for i in start..=max_start {
            let mut ok = true;
            for (p_idx, pat) in pattern.iter().enumerate() {
                if !eq_fn(lines[i + p_idx], pat) {
                    ok = false;
                    break;
                }
            }
            if ok {
                hits.push(i);
            }
        }
        if !hits.is_empty() {
            return Some((pass, hits));
        }
    }

    None
}

/// Finds all starting line indices (0-based) where `pattern` matches `lines` using
/// all 6 fuzzy line-sequence strategies (including case-insensitive passes).
#[must_use]
pub fn find_sequence_matches(
    lines: &[&str],
    pattern: &[&str],
    start: usize,
) -> Option<(MatchPass, Vec<usize>)> {
    find_sequence_matches_with_options(lines, pattern, start, true)
}

/// Convenience helper mirroring Codex's `seek_sequence` for callers needing only the
/// first matching line index from `start` (optionally preferring EOF first).
#[must_use]
pub fn seek_sequence(lines: &[&str], pattern: &[&str], start: usize, eof: bool) -> Option<usize> {
    if pattern.is_empty() {
        return Some(start);
    }
    if pattern.len() > lines.len() {
        return None;
    }
    let search_start = if eof {
        (lines.len() - pattern.len()).max(start)
    } else {
        start
    };
    find_sequence_matches(lines, pattern, search_start).map(|(_, hits)| hits[0])
}

/// Applies `edits` sequentially to `original_text` using all 6 fuzzy passes (including
/// case-insensitive matching — suitable for prose such as Markdown memory notes).
#[must_use]
pub fn apply_sequential_edits(
    display_path: &str,
    original_text: &str,
    edits: &[TextEditHunk],
) -> SequentialEditOutcome {
    apply_sequential_edits_with_options(display_path, original_text, edits, true)
}

/// Applies `edits` sequentially to `original_text` with configurable case-insensitive
/// fallback (`false` for code edits so casing mistakes fail instead of silently matching).
#[must_use]
pub fn apply_sequential_edits_with_options(
    display_path: &str,
    original_text: &str,
    edits: &[TextEditHunk],
    allow_case_insensitive: bool,
) -> SequentialEditOutcome {
    let preferred_eol = if original_text.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut buffer = normalize_to_lf(original_text);
    let mut hunk_results = Vec::with_capacity(edits.len());
    let mut applied_count = 0usize;
    let mut failed_count = 0usize;

    for (idx, edit) in edits.iter().enumerate() {
        let hunk_index = idx + 1;
        let old_lf = normalize_to_lf(&edit.old_string);
        let new_lf = normalize_to_lf(&edit.new_string);

        if old_lf.is_empty() {
            failed_count += 1;
            hunk_results.push(HunkApplyResult::Failed {
                hunk_index,
                reason: "old_string must not be empty; include the existing lines to replace."
                    .to_string(),
                failed_old_string: Some(edit.old_string.clone()),
            });
            continue;
        }

        // Step A: Exact substring match check
        let exact_offsets: Vec<usize> = buffer.match_indices(&old_lf).map(|(pos, _)| pos).collect();
        if exact_offsets.len() == 1 {
            let byte_pos = exact_offsets[0];
            let start_line = line_number_at_byte(&buffer, byte_pos);
            let old_lines = count_spanned_lines(&old_lf);
            let end_line = start_line + old_lines.saturating_sub(1);

            let mut next_buf = String::with_capacity(buffer.len() - old_lf.len() + new_lf.len());
            next_buf.push_str(&buffer[..byte_pos]);
            next_buf.push_str(&new_lf);
            next_buf.push_str(&buffer[byte_pos + old_lf.len()..]);
            buffer = next_buf;

            applied_count += 1;
            hunk_results.push(HunkApplyResult::Applied {
                hunk_index,
                start_line,
                end_line,
                pass: MatchPass::ExactSubstring,
            });
            continue;
        }

        if exact_offsets.len() > 1 {
            let line_nums: Vec<String> = exact_offsets
                .iter()
                .map(|&pos| line_number_at_byte(&buffer, pos).to_string())
                .collect();
            failed_count += 1;
            hunk_results.push(HunkApplyResult::Failed {
                hunk_index,
                reason: format!(
                    "Ambiguous match: matched {} times at lines {}. Include 2-3 surrounding lines in old_string to target one site.",
                    line_nums.len(),
                    line_nums.join(", ")
                ),
                failed_old_string: None,
            });
            continue;
        }

        // Step B: 6-pass fuzzy line sequence fallback
        let had_trailing_nl = buffer.ends_with('\n');
        let mut lines: Vec<String> = split_logical_lines(&buffer);
        let pattern: Vec<String> = split_logical_lines(&old_lf);
        let line_refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        let pat_refs: Vec<&str> = pattern.iter().map(String::as_str).collect();

        match find_sequence_matches_with_options(
            &line_refs,
            &pat_refs,
            0,
            allow_case_insensitive,
        ) {
            Some((pass, hits)) if hits.len() == 1 => {
                let start_idx = hits[0];
                let start_line = start_idx + 1;
                let end_line = start_idx + pattern.len();
                let replacement_lines: Vec<String> = if new_lf.is_empty() {
                    Vec::new()
                } else {
                    split_logical_lines(&new_lf)
                };
                lines.splice(start_idx..start_idx + pattern.len(), replacement_lines);
                buffer = lines.join("\n");
                if had_trailing_nl && !buffer.is_empty() && !buffer.ends_with('\n') {
                    buffer.push('\n');
                }

                applied_count += 1;
                hunk_results.push(HunkApplyResult::Applied {
                    hunk_index,
                    start_line,
                    end_line,
                    pass,
                });
            }
            Some((_, hits)) => {
                let line_nums: Vec<String> = hits.iter().map(|i| (i + 1).to_string()).collect();
                failed_count += 1;
                hunk_results.push(HunkApplyResult::Failed {
                    hunk_index,
                    reason: format!(
                        "Ambiguous match: matched {} times at lines {}. Include 2-3 surrounding lines in old_string to target one site.",
                        line_nums.len(),
                        line_nums.join(", ")
                    ),
                    failed_old_string: None,
                });
            }
            None => {
                let total_lines = lines.len();
                failed_count += 1;
                hunk_results.push(HunkApplyResult::Failed {
                    hunk_index,
                    reason: format!(
                        "old_string not found in {display_path} ({total_lines} lines). Re-read the target line range with `read_file` and retry."
                    ),
                    failed_old_string: Some(edit.old_string.clone()),
                });
            }
        }
    }

    let final_text = if preferred_eol == "\r\n" {
        buffer.replace('\n', "\r\n")
    } else {
        buffer
    };

    SequentialEditOutcome {
        updated_text: final_text,
        hunk_results,
        applied_count,
        failed_count,
    }
}

fn normalize_to_lf(s: &str) -> String {
    s.replace("\r\n", "\n")
}

fn split_logical_lines(s: &str) -> Vec<String> {
    let trimmed_trail = s.strip_suffix('\n').unwrap_or(s);
    if trimmed_trail.is_empty() {
        return Vec::new();
    }
    trimmed_trail.split('\n').map(str::to_string).collect()
}

fn line_number_at_byte(s: &str, byte_pos: usize) -> usize {
    s[..byte_pos].bytes().filter(|&b| b == b'\n').count() + 1
}

fn count_spanned_lines(s: &str) -> usize {
    let stripped = s.strip_suffix('\n').unwrap_or(s);
    if stripped.is_empty() {
        1
    } else {
        stripped.bytes().filter(|&b| b == b'\n').count() + 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applies_exact_and_all_six_fuzzy_passes() {
        // Exact + Pass 2 (rstrip)
        let src = "fn main() {\n    let x = 1;   \n}\n";
        let outcome = apply_sequential_edits(
            "src/main.rs",
            src,
            &[TextEditHunk {
                old_string: "    let x = 1;".into(),
                new_string: "    let x = 2;".into(),
            }],
        );
        assert_eq!(outcome.applied_count, 1);
        assert_eq!(outcome.failed_count, 0);
        assert!(outcome.updated_text.contains("    let x = 2;"));

        // Pass 3 (trim)
        let res_trim = apply_sequential_edits(
            "a.rs",
            "    alpha()\n    beta()\n",
            &[TextEditHunk {
                old_string: "alpha()\nbeta()".into(),
                new_string: "    gamma()".into(),
            }],
        );
        assert!(matches!(
            res_trim.hunk_results[0],
            HunkApplyResult::Applied {
                pass: MatchPass::LineTrim,
                ..
            }
        ));

        // Pass 4 (unicode punctuation)
        let res_uni = apply_sequential_edits(
            "doc.md",
            "— “Hello”\u{00A0}world\n",
            &[TextEditHunk {
                old_string: "- \"Hello\" world".into(),
                new_string: "- \"Hi\" world".into(),
            }],
        );
        assert!(matches!(
            res_uni.hunk_results[0],
            HunkApplyResult::Applied {
                pass: MatchPass::LineUnicodeNormalized,
                ..
            }
        ));

        // Pass 5 (case-insensitive trim)
        let res_ci = apply_sequential_edits(
            "a.txt",
            "  HELLO WORLD\n",
            &[TextEditHunk {
                old_string: "hello world".into(),
                new_string: "  goodbye world".into(),
            }],
        );
        assert!(matches!(
            res_ci.hunk_results[0],
            HunkApplyResult::Applied {
                pass: MatchPass::LineCaseInsensitiveTrim,
                ..
            }
        ));

        // Case-insensitive pass disabled for code edits fails cleanly on casing mismatch.
        let strict_case = apply_sequential_edits_with_options(
            "a.rs",
            "  let FOO = 1;\n",
            &[TextEditHunk {
                old_string: "let foo = 1;".into(),
                new_string: "let foo = 2;".into(),
            }],
            false,
        );
        assert_eq!(strict_case.applied_count, 0);
        assert_eq!(strict_case.failed_count, 1);

        // Pass 6 (case-insensitive unicode)
        let res_ci_uni = apply_sequential_edits(
            "a.txt",
            "— “ALPHA”\n",
            &[TextEditHunk {
                old_string: "- \"alpha\"".into(),
                new_string: "- \"beta\"".into(),
            }],
        );
        assert!(matches!(
            res_ci_uni.hunk_results[0],
            HunkApplyResult::Applied {
                pass: MatchPass::LineCaseInsensitiveUnicode,
                ..
            }
        ));
    }

    #[test]
    fn reports_ambiguous_matches_with_line_numbers_and_preserves_crlf() {
        let src = "let a = 1;\r\nlet b = 2;\r\nlet a = 1;\r\n";
        let amb = apply_sequential_edits(
            "dup.rs",
            src,
            &[TextEditHunk {
                old_string: "let a = 1;".into(),
                new_string: "let a = 9;".into(),
            }],
        );
        assert_eq!(amb.applied_count, 0);
        assert_eq!(amb.failed_count, 1);
        match &amb.hunk_results[0] {
            HunkApplyResult::Failed { reason, .. } => {
                assert!(reason.contains("1, 3"));
            }
            _ => panic!("expected ambiguous failure"),
        }

        let unique = apply_sequential_edits(
            "dup.rs",
            src,
            &[TextEditHunk {
                old_string: "let b = 2;".into(),
                new_string: "let b = 3;".into(),
            }],
        );
        assert_eq!(
            unique.updated_text,
            "let a = 1;\r\nlet b = 3;\r\nlet a = 1;\r\n"
        );
    }
}
