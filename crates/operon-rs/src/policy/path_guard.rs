//! Canonical path containment, symlink safety, cross-OS skip, and `~/.operon/memory/` isolation.
//!
//! What this file does:
//! - Expands `~` and canonicalizes paths with `std::fs::canonicalize()`.
//! - Skips `allowed_directories` entries from other OS machines that do not exist locally.
//! - Implicitly grants access to the active session's own directory (`PLAN.md`, `SUMMARY.md`, `.media`),
//!   while blocking `fs_tools` from `~/.operon/memory/` unless explicitly allowlisted by the Owner.
//!
//! How it connects:
//! - Called by `policy::evaluator` Step 2.
