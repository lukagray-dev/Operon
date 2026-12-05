//! Role-isolated persistent Markdown memory tools (`memory_*` — 6 tools).
//!
//! How it connects:
//! - Strictly scoped to `~/.operon/memory/owner/` or `~/.operon/memory/guest/` via `tools::memory::guard`.

pub mod guard;
pub mod memory_delete;
pub mod memory_edit;
pub mod memory_list;
pub mod memory_read;
pub mod memory_search;
pub mod memory_write;
