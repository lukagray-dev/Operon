//! `ReadLedger` tracking files read during the active conversation window.
//!
//! What this file does:
//! - Records which file paths (and optional line ranges) the agent has inspected
//!   so later tools (such as Phase 5 `edit_file`) can verify context was read first.
//! - Provides `clear()` so `session::runner::compaction` can reset the ledger whenever
//!   sliding-window compaction advances `active_from_message_index`.
//!
//! How it connects:
//! - Owned by `tools::dispatcher::ToolDispatcher` and cleared by `session::runner::compaction`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Optional 1-indexed inclusive line range (`start`, `end`, where `None` end means EOF).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadRange {
    /// First line read (1-indexed).
    pub start_line: usize,
    /// Last line read (inclusive), or `None` if read through EOF.
    pub end_line: Option<usize>,
}

/// Tracks files read inside the current uncompacted context window.
#[derive(Debug, Clone, Default)]
pub struct ReadLedger {
    /// Maps canonical or normalized file paths to the list of line ranges read so far.
    entries: HashMap<PathBuf, Vec<Option<ReadRange>>>,
}

impl ReadLedger {
    /// Creates an empty [`ReadLedger`] for a new session or turn.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Records that `path` was read (optionally bounded to `range`).
    ///
    /// We store `None` when the entire file was read, or `Some(ReadRange)` when
    /// only a `#start-end` slice was requested.
    pub fn record_read(&mut self, path: impl Into<PathBuf>, range: Option<ReadRange>) {
        let key = path.into();
        let list = self.entries.entry(key).or_default();
        if !list.contains(&range) {
            list.push(range);
        }
    }

    /// Returns `true` if `path` has been read at least once in the active window.
    #[must_use]
    pub fn has_read(&self, path: &Path) -> bool {
        self.entries.contains_key(path)
    }

    /// Returns all recorded ranges for `path`, if any.
    #[must_use]
    pub fn ranges_for(&self, path: &Path) -> Option<&[Option<ReadRange>]> {
        self.entries.get(path).map(Vec::as_slice)
    }

    /// Returns how many distinct file paths are currently tracked.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` when no file reads are currently recorded.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Clears all tracked reads (called after sliding compaction drops old turns).
    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_reads_deduplicates_ranges_and_clears_on_compaction() {
        let mut ledger = ReadLedger::new();
        assert!(ledger.is_empty());

        let file_a = PathBuf::from("crates/operon-rs/Cargo.toml");
        let slice = Some(ReadRange {
            start_line: 1,
            end_line: Some(25),
        });

        ledger.record_read(&file_a, slice);
        // Recording the exact same slice twice should not duplicate the entry.
        ledger.record_read(&file_a, slice);
        ledger.record_read(&file_a, None);

        assert!(ledger.has_read(&file_a));
        assert_eq!(ledger.len(), 1);
        assert_eq!(ledger.ranges_for(&file_a).unwrap().len(), 2);

        ledger.clear();
        assert!(ledger.is_empty());
        assert!(!ledger.has_read(&file_a));
    }
}
