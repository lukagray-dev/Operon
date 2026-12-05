//! Role-bound memory root resolver (`memory/owner/` vs `memory/guest/`), `..` path-traversal prevention, and `SOUL.md`/`MEMORY.md` delete protection.
//!
//! How it connects:
//! - Uses `config::paths::OperonPaths` and enforces canonical `starts_with(role_memory_root)` on all 6 `memory_*` tools.
