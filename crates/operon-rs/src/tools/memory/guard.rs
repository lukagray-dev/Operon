//! Memory root resolver (`~/.operon/memory/`), `..` path-traversal prevention, and `SOUL.md`/`MEMORY.md` delete protection.
//!
//! How it connects:
//! - Uses `config::paths::OperonPaths` and enforces canonical `starts_with(memory_root)` on all 6 `memory_*` tools.
