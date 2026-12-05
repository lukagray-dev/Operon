//! `browser_fill` tool module: Batch form-filling (`fields: [{ ref, value }]`) supporting `config/profile.json` autofill data.
//!
//! How it connects:
//! - Registered by `tools::dispatcher::register` and invoked by `tools::dispatcher::dispatch`.
//! - Reads Owner autofill metadata from `config::schema::profile` when populating forms.

pub mod args;
pub mod error;
pub mod executor;
pub mod output;

#[cfg(test)]
mod tests;
