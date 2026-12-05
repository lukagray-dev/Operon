//! `memory_delete` tool module: Delete obsolete `<topic>.md` files (rejects deleting protected `SOUL.md` / `MEMORY.md`).
//!
//! How it connects:
//! - Registered by `tools::dispatcher::register` and invoked by `tools::dispatcher::dispatch`.

pub mod args;
pub mod error;
pub mod executor;
pub mod output;

#[cfg(test)]
mod tests;
