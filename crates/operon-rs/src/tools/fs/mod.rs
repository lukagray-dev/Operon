//! Path-dependent filesystem tools (`fs_tools` — 7 tools) plus shared filesystem helpers.
//!
//! How it connects:
//! - All relative paths resolve against `session.workspace_dir` (fail fast if `null`).
//! - Every path passes `policy::path_guard` (`allowed_directories`, `~/.operon/memory/` block).

pub mod edit_file;
pub mod glob_search;
pub mod grep_search;
pub mod list_dir;
pub mod read_files;
pub mod shared;
pub mod view_media;
pub mod write_file;
