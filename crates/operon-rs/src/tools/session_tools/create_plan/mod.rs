//! Turn-scoped `/plan` tool creating structured Markdown execution plans in `<workspace_dir>/.operon/`.

pub mod args;
pub mod error;
pub mod executor;
pub mod output;

#[cfg(test)]
mod tests;
