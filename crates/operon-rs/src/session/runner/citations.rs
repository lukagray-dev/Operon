//! AI Research grounded citation tracker (`session.sources` URL normalization/dedup, sequential `[n]`, `[[n]]` validation).
//!
//! What this file does:
//! - Assigns sequential `[n]` indices across `web_search` and `web_fetch` calls in `res_<ULID>` sessions.
//! - Scans final assistant Markdown (outside fenced code blocks) to populate `cited_source_indices` and strip hallucinated `[[n]]` markers.
