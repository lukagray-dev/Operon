//! State-consistent session rollback, `fork` bundle cloning, and assistant message `like`/`dislike` feedback.
//!
//! What this file does:
//! - Rollback: truncates `messages` (including paired `turn_timestamp`), reconciles `active_from_message_index`,
//!   prunes orphaned `.media` / `sub_<ULID>.json` / `sources`, and deletes unreferenced `PLAN.md`/`SUMMARY.md`.
//! - Fork: creates a self-contained sibling bundle (`<new-id>`) with `forked_from` lineage metadata.
