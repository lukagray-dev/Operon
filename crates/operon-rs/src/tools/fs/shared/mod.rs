//! Shared helpers for filesystem (`fs_tools`) and memory (`memory_*`) tools.
//!
//! Separated cleanly by single responsibility:
//! - `range`: `#start-end` / `#start-EOF` line parsing and 1,000-line context-window capping.
//! - `binary`: 8 KB NUL-byte & binary extension detection plus binary byte unit formatting.
//! - `similarity`: closest-filename suggestions when a target file does not exist.
//! - `seek_sequence`: Codex-inspired 6-pass fuzzy line-sequence matcher & hunk applier.

pub mod binary;
pub mod range;
pub mod seek_sequence;
pub mod similarity;
