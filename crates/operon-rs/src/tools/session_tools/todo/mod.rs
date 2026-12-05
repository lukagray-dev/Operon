//! Session-scoped todo checklist state and `todo_create` / `todo_update` / `todo_list` tools.
//!
//! How it connects:
//! - Synced with top-level `session.todos` in `<session-id>.json` via `session::store::work`.

pub mod store;
pub mod todo_create;
pub mod todo_list;
pub mod todo_update;
