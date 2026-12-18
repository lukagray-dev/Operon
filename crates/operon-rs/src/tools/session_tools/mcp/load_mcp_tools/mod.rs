//! Load one MCP server into an active Work session.

pub mod args;
pub mod executor;
mod output;

pub use executor::TurnMcp;

#[cfg(test)]
mod tests;
