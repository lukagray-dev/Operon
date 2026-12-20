//! Sandboxed persistent Markdown memory tools (`memory_*` — 6 tools).
//!
//! How it connects:
//! - Strictly scoped to `~/.operon/memory/` via `tools::memory::guard`.

pub mod guard;
pub mod memory_delete;
pub mod memory_edit;
pub mod memory_list;
pub mod memory_read;
pub mod memory_search;
pub mod memory_write;

pub use guard::{
    MemoryFileContent, MemoryFileEntry, append_memory_file, delete_memory_file,
    is_protected_memory_file, list_memory_files, read_memory_file, resolve_memory_path,
    validate_memory_filename, write_memory_file,
};
