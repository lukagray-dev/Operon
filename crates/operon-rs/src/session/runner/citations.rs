//! AI Research grounded citation tracker (`session.sources` URL normalization/dedup,
//! sequential `[n]`, and `[[n]]` validation & hallucination stripping).
//!
//! What this file does:
//! - Normalizes URLs (lowercasing scheme/host, stripping `utm_*` tracking params,
//!   fragments, and trailing slashes) so duplicate search hits reuse the same `[n]`.
//! - Registers `web_search` and `web_fetch` results sequentially into `session.sources`.
//! - Scans final assistant Markdown (outside fenced code blocks and inline code spans)
//!   for `[[n]]` markers, populates `cited_source_indices`, and strips hallucinated
//!   out-of-range `[[n]]` markers cleanly before persisting.

use std::collections::HashSet;

use regex::Regex;
use url::Url;

use crate::context::types::SourceEntry;
use crate::tools::web::web_search::output::SearchResultItem;

const TRACKING_QUERY_PARAMS: &[&str] = &[
    "fbclid", "gclid", "dclid", "msclkid", "mc_cid", "mc_eid", "igshid", "ref",
];

/// Normalizes a candidate HTTP(S) URL for deduplication across turns.
///
/// - Lowercases scheme and host (done by `url::Url`).
/// - Removes `#fragment` and tracking query parameters (`utm_*`, `fbclid`, `gclid`, etc.).
/// - Strips trailing `/` on non-root paths (`/docs/` -> `/docs`).
#[must_use]
pub fn normalize_url(raw: &str) -> String {
    let trimmed = raw.trim();
    let Ok(mut parsed) = Url::parse(trimmed) else {
        return trimmed.trim_end_matches('/').to_string();
    };

    parsed.set_fragment(None);

    // Filter out tracking parameters while preserving meaningful query strings (sorted or in order).
    let kept_pairs: Vec<(String, String)> = parsed
        .query_pairs()
        .filter(|(k, _)| {
            let lower = k.to_ascii_lowercase();
            !lower.starts_with("utm_") && !TRACKING_QUERY_PARAMS.contains(&lower.as_str())
        })
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();

    if kept_pairs.is_empty() {
        parsed.set_query(None);
    } else {
        let mut ser = url::form_urlencoded::Serializer::new(String::new());
        for (k, v) in &kept_pairs {
            ser.append_pair(k, v);
        }
        let encoded = ser.finish();
        parsed.set_query(Some(&encoded));
    }

    // Strip trailing slashes on non-root paths so `/guide/` and `/guide` deduplicate.
    let path = parsed.path().to_string();
    if path.len() > 1 && path.ends_with('/') {
        let trimmed_path = path.trim_end_matches('/');
        let final_path = if trimmed_path.is_empty() {
            "/"
        } else {
            trimmed_path
        };
        parsed.set_path(final_path);
    }

    parsed.to_string()
}

/// Extracts the clean host domain (without `www.`) from a URL string.
#[must_use]
pub fn extract_domain(raw_url: &str) -> Option<String> {
    let parsed = Url::parse(raw_url.trim()).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    Some(host.strip_prefix("www.").unwrap_or(&host).to_string())
}

/// Computes the next sequential 1-based source index for `sources`.
fn next_source_index(sources: &[SourceEntry]) -> u32 {
    sources.iter().map(|s| s.index).max().unwrap_or(0) + 1
}

/// Registers `web_search` results into `sources`, deduplicating normalized URLs.
///
/// Returns `(assigned_index, item)` pairs in display order plus the deduplicated
/// `assigned_source_indices` vector stored on `ContentBlock::ToolResult`.
pub fn register_search_results(
    sources: &mut Vec<SourceEntry>,
    items: &[SearchResultItem],
) -> (Vec<(u32, SearchResultItem)>, Vec<u32>) {
    let mut indexed_items = Vec::with_capacity(items.len());
    let mut assigned_indices = Vec::with_capacity(items.len());

    for item in items {
        let norm = normalize_url(&item.url);
        let existing_idx = sources
            .iter()
            .find(|s| normalize_url(&s.url) == norm)
            .map(|s| s.index);

        let idx = if let Some(found) = existing_idx {
            found
        } else {
            let new_idx = next_source_index(sources);
            let domain = extract_domain(&norm);
            let favicon_url = domain
                .as_deref()
                .map(|d| format!("https://{d}/favicon.ico"));
            let snippet =
                (!item.snippet.trim().is_empty()).then(|| item.snippet.trim().to_string());
            sources.push(SourceEntry {
                index: new_idx,
                title: item.title.clone(),
                url: norm.clone(),
                domain,
                snippet,
                favicon_url,
                fetched_full_text: Some(false),
            });
            new_idx
        };

        if !assigned_indices.contains(&idx) {
            assigned_indices.push(idx);
        }
        indexed_items.push((idx, item.clone()));
    }

    (indexed_items, assigned_indices)
}

/// Registers (or upgrades) a URL fetched via `web_fetch` inside `sources`,
/// setting `fetched_full_text = Some(true)` and returning its `[index]`.
pub fn register_fetched_url(
    sources: &mut Vec<SourceEntry>,
    url: &str,
    title: &str,
    snippet: &str,
) -> u32 {
    let norm = normalize_url(url);
    if let Some(existing) = sources.iter_mut().find(|s| normalize_url(&s.url) == norm) {
        existing.fetched_full_text = Some(true);
        if existing.title.trim().is_empty() && !title.trim().is_empty() {
            existing.title = title.trim().to_string();
        }
        if existing.snippet.as_deref().unwrap_or("").trim().is_empty() && !snippet.trim().is_empty()
        {
            existing.snippet = Some(snippet.trim().to_string());
        }
        return existing.index;
    }

    let new_idx = next_source_index(sources);
    let domain = extract_domain(&norm);
    let favicon_url = domain
        .as_deref()
        .map(|d| format!("https://{d}/favicon.ico"));
    let clean_title = if title.trim().is_empty() {
        domain.clone().unwrap_or_else(|| norm.clone())
    } else {
        title.trim().to_string()
    };
    let clean_snippet = (!snippet.trim().is_empty()).then(|| snippet.trim().to_string());

    sources.push(SourceEntry {
        index: new_idx,
        title: clean_title,
        url: norm,
        domain,
        snippet: clean_snippet,
        favicon_url,
        fetched_full_text: Some(true),
    });

    new_idx
}

/// Scans `markdown` outside fenced code blocks (` ``` ` / `~~~`) and inline code spans
/// for `[[n]]` citations.
///
/// - Indices present in `sources` are collected in deduplicated order of appearance.
/// - Out-of-range hallucinated markers (e.g. `[[99]]`) are stripped cleanly so the UI
///   never renders broken citation pills.
#[must_use]
pub fn finalize_citations(markdown: &str, sources: &[SourceEntry]) -> (String, Vec<u32>) {
    let valid_indices: HashSet<u32> = sources.iter().map(|s| s.index).collect();
    let cite_re = Regex::new(r"\[\[(\d+)\]\]").expect("valid citation regex");

    let mut cited_in_order: Vec<u32> = Vec::new();
    let mut seen_cited: HashSet<u32> = HashSet::new();
    let mut output_lines: Vec<String> = Vec::with_capacity(markdown.lines().count());

    let mut active_fence: Option<(char, usize)> = None;

    for raw_line in markdown.split('\n') {
        let line_no_cr = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let had_cr = raw_line.ends_with('\r');
        let trimmed_start = line_no_cr.trim_start();

        // Track Markdown fenced code blocks (``` or ~~~) so code samples like `arr[[0]]`
        // are never treated as citations.
        if let Some((fence_char, fence_len)) = active_fence {
            let count = trimmed_start
                .chars()
                .take_while(|&c| c == fence_char)
                .count();
            if count >= fence_len && trimmed_start[count..].trim().is_empty() {
                active_fence = None;
            }
            output_lines.push(raw_line.to_string());
            continue;
        } else if trimmed_start.starts_with("```") || trimmed_start.starts_with("~~~") {
            let fence_char = trimmed_start.chars().next().unwrap_or('`');
            let fence_len = trimmed_start
                .chars()
                .take_while(|&c| c == fence_char)
                .count();
            active_fence = Some((fence_char, fence_len));
            output_lines.push(raw_line.to_string());
            continue;
        }

        let processed = process_line_outside_inline_code(
            line_no_cr,
            &cite_re,
            &valid_indices,
            &mut cited_in_order,
            &mut seen_cited,
        );
        if had_cr {
            output_lines.push(format!("{processed}\r"));
        } else {
            output_lines.push(processed);
        }
    }

    (output_lines.join("\n"), cited_in_order)
}

/// Processes a single non-fenced Markdown line while preserving inline `` `...` `` spans.
fn process_line_outside_inline_code(
    line: &str,
    cite_re: &Regex,
    valid_indices: &HashSet<u32>,
    cited_in_order: &mut Vec<u32>,
    seen_cited: &mut HashSet<u32>,
) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;

    while let Some(bt_start) = rest.find('`') {
        let prefix = &rest[..bt_start];
        out.push_str(&replace_citations_in_prose(
            prefix,
            cite_re,
            valid_indices,
            cited_in_order,
            seen_cited,
        ));

        let after_start = &rest[bt_start..];
        let tick_count = after_start.chars().take_while(|&c| c == '`').count();
        let delimiter = &after_start[..tick_count];
        let body = &after_start[tick_count..];

        if let Some(close_rel) = body.find(delimiter) {
            let span_end = tick_count + close_rel + tick_count;
            out.push_str(&after_start[..span_end]);
            rest = &after_start[span_end..];
        } else {
            // Unclosed backtick: treat remaining text safely as prose.
            out.push_str(delimiter);
            rest = body;
        }
    }

    out.push_str(&replace_citations_in_prose(
        rest,
        cite_re,
        valid_indices,
        cited_in_order,
        seen_cited,
    ));

    cleanup_stripped_spacing(&out)
}

fn replace_citations_in_prose(
    text: &str,
    cite_re: &Regex,
    valid_indices: &HashSet<u32>,
    cited_in_order: &mut Vec<u32>,
    seen_cited: &mut HashSet<u32>,
) -> String {
    cite_re
        .replace_all(text, |caps: &regex::Captures<'_>| {
            let Ok(num) = caps[1].parse::<u32>() else {
                return String::new();
            };
            if valid_indices.contains(&num) {
                if seen_cited.insert(num) {
                    cited_in_order.push(num);
                }
                caps[0].to_string()
            } else {
                String::new()
            }
        })
        .into_owned()
}

/// Tidies whitespace artifacts left behind when an out-of-range `[[99]]` was stripped
/// (e.g., `"fact ."` -> `"fact."`, `"fact  is"` -> `"fact is"`).
fn cleanup_stripped_spacing(line: &str) -> String {
    let mut cleaned = line.to_string();
    while cleaned.contains("  ") {
        // Preserve leading indentation by only collapsing internal double spaces.
        let leading_len = cleaned.len() - cleaned.trim_start_matches(' ').len();
        let (indent, body) = cleaned.split_at(leading_len);
        if !body.contains("  ") {
            break;
        }
        cleaned = format!("{indent}{}", body.replace("  ", " "));
    }
    for punct in [" .", " ,", " ;", " :", " !", " ?"] {
        let replacement = &punct[1..];
        cleaned = cleaned.replace(punct, replacement);
    }
    cleaned.trim_end_matches(' ').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_urls_and_deduplicates_across_turns() {
        let u1 = normalize_url("HTTPS://WWW.Example.COM/docs/page/?utm_source=x&id=42#top");
        let u2 = normalize_url("https://www.example.com/docs/page?id=42&fbclid=abc");
        assert_eq!(u1, u2);
        assert_eq!(extract_domain(&u1).as_deref(), Some("example.com"));

        let mut sources = Vec::new();
        let items_turn1 = vec![
            SearchResultItem {
                title: "Page A".into(),
                url: "https://www.example.com/docs/page/?utm_medium=web".into(),
                snippet: "Snippet A".into(),
            },
            SearchResultItem {
                title: "Page B".into(),
                url: "https://rust-lang.org/".into(),
                snippet: "Snippet B".into(),
            },
        ];
        let (indexed1, assigned1) = register_search_results(&mut sources, &items_turn1);
        assert_eq!(assigned1, vec![1, 2]);
        assert_eq!(indexed1[0].0, 1);
        assert_eq!(sources[0].fetched_full_text, Some(false));
        assert_eq!(
            sources[0].favicon_url.as_deref(),
            Some("https://example.com/favicon.ico")
        );

        // Turn 2: Page A reappears (normalized match -> reuses [1]), Page C gets [3].
        let items_turn2 = vec![
            SearchResultItem {
                title: "Page A Duplicate".into(),
                url: "https://www.example.com/docs/page".into(),
                snippet: "Snippet A2".into(),
            },
            SearchResultItem {
                title: "Page C".into(),
                url: "https://docs.rs/tokio".into(),
                snippet: "Tokio docs".into(),
            },
        ];
        let (indexed2, assigned2) = register_search_results(&mut sources, &items_turn2);
        assert_eq!(indexed2[0].0, 1);
        assert_eq!(indexed2[1].0, 3);
        assert_eq!(assigned2, vec![1, 3]);
        assert_eq!(sources.len(), 3);

        // `web_fetch` promotes existing [2] to `fetched_full_text = true` and registers new [4].
        let idx_existing =
            register_fetched_url(&mut sources, "https://rust-lang.org", "Rust", "Body");
        assert_eq!(idx_existing, 2);
        assert_eq!(sources[1].fetched_full_text, Some(true));

        let idx_new = register_fetched_url(&mut sources, "https://tauri.app/v2", "Tauri", "IPC");
        assert_eq!(idx_new, 4);
        assert_eq!(sources[3].fetched_full_text, Some(true));
    }

    #[test]
    fn validates_citations_outside_code_blocks_and_strips_hallucinations() {
        let sources = vec![
            SourceEntry {
                index: 1,
                title: "One".into(),
                url: "https://one.example".into(),
                domain: Some("one.example".into()),
                snippet: None,
                favicon_url: None,
                fetched_full_text: Some(true),
            },
            SourceEntry {
                index: 2,
                title: "Two".into(),
                url: "https://two.example".into(),
                domain: Some("two.example".into()),
                snippet: None,
                favicon_url: None,
                fetched_full_text: Some(false),
            },
        ];

        let md = "\
Claim one [[2]] and claim two [[1]] and bogus [[99]].
Also repeat [[2]] and inline code `matrix[[99]]` stays untouched.

```rust
let example = \"[[42]]\";
```
";
        let (cleaned, cited) = finalize_citations(md, &sources);
        assert_eq!(cited, vec![2, 1]);
        assert!(cleaned.contains("Claim one [[2]] and claim two [[1]] and bogus."));
        assert!(cleaned.contains("`matrix[[99]]`"));
        assert!(cleaned.contains("let example = \"[[42]]\";"));
        assert!(!cleaned.contains("bogus [[99]]"));
    }
}
