//! `write_file` tool module: Atomic batch `create` / `overwrite` / `append` file writer.
//!
//! How it connects:
//! - Registered by `tools::dispatcher::register` and invoked by `tools::dispatcher::dispatch`.
//! - Uses `config::atomic` temp-write -> `sync_all()` -> `rename`.

pub mod args;
pub mod error;
pub mod executor;
pub mod output;

#[cfg(test)]
mod tests;
