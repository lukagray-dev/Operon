//! Context-window budget tracking and `95%` compaction threshold detection.
//!
//! How it connects:
//! - Uses model limits from `providers::catalog` and `context::types::ContextState`.
//! - Queried by `session::runner::compaction` before dispatching a new turn.

pub mod budget;
pub mod estimator;
