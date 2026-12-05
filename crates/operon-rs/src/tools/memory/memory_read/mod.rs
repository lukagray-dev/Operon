//! `memory_read` tool module: Batch read `SOUL.md`, `MEMORY.md`, or `<topic>.md` with `#start-end` range support.
//!
//! How it connects:
//! - Registered by `tools::dispatcher::register` and invoked by `tools::dispatcher::dispatch`.

pub mod args;
pub mod error;
pub mod executor;
pub mod output;

#[cfg(test)]
mod tests;
