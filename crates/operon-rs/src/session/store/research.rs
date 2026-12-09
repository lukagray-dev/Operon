//! Persistence helpers for AI Research (`res_<ULID>`) sessions and `sources` pruning.

use std::collections::HashSet;

use crate::context::types::{ContentBlock, SessionMessage, SourceEntry};

/// Collects every `assigned_source_indices` value present in surviving `tool_result` blocks.
#[must_use]
pub fn collect_referenced_source_indices(messages: &[SessionMessage]) -> HashSet<u32> {
    let mut keep = HashSet::new();
    for msg in messages {
        if let Some(cited) = &msg.cited_source_indices {
            for &idx in cited {
                keep.insert(idx);
            }
        }
        for block in &msg.content {
            if let ContentBlock::ToolResult {
                assigned_source_indices: Some(indices),
                ..
            } = block
            {
                for &idx in indices {
                    keep.insert(idx);
                }
            }
        }
    }
    keep
}

/// Filters `sources` down to entries still referenced by `surviving_messages`.
pub fn prune_sources_for_messages(
    sources: &mut Vec<SourceEntry>,
    surviving_messages: &[SessionMessage],
) {
    let keep = collect_referenced_source_indices(surviving_messages);
    sources.retain(|src| keep.contains(&src.index));
}
