//! `view_media` tool module: Multimodal image/video loader (up to 5 files, max 20 MB each, MIME check).
//!
//! How it connects:
//! - Registered by `tools::dispatcher::register` and invoked by `tools::dispatcher::dispatch`.
//! - Checks `providers::capabilities` before loading binary frames for `context::normalize`.

pub mod args;
pub mod error;
pub mod executor;
pub mod output;

#[cfg(test)]
mod tests;
