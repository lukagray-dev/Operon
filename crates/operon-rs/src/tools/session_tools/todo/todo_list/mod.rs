//! `todo_list` tool module: Retrieve current `session.todos` checklist in unified `[x]` / `[~]` / `[ ]` raw-text format.
//!
//! How it connects:
//! - Registered by `tools::dispatcher::register` and invoked by `tools::dispatcher::dispatch`.

pub mod args;
pub mod error;
pub mod executor;
pub mod output;

#[cfg(test)]
mod tests;
