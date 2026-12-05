//! `todo_update` tool module: Batch update status (`pending` | `in_progress` | `completed`) and/or content on `session.todos`.
//!
//! How it connects:
//! - Registered by `tools::dispatcher::register` and invoked by `tools::dispatcher::dispatch`.

pub mod args;
pub mod error;
pub mod executor;
pub mod output;

#[cfg(test)]
mod tests;
