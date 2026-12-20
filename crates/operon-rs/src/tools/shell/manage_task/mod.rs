//! Background task management tool (`manage_task`) for processes spawned by `run_command`.

pub mod args;
pub mod error;
pub mod executor;
pub mod output;

#[cfg(test)]
mod tests;
