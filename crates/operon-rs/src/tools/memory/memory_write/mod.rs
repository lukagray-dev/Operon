//! `memory_write` tool module: Atomic batch `append` / `create` / `overwrite` on role-scoped memory Markdown files.
//!
//! How it connects:
//! - Registered by `tools::dispatcher::register` and invoked by `tools::dispatcher::dispatch`.

pub mod args;
pub mod error;
pub mod executor;
pub mod output;

#[cfg(test)]
mod tests;
