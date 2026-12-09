//! Pure non-destructive sliding-bookmark compaction algorithm (zero runner/store side effects).
//!
//! How it connects:
//! - Invoked by `session::runner::compaction` when `token_tracker` crosses `95%` of `context_window_limit`.

pub mod engine;
pub mod prompt;

pub use engine::{CompactionPlan, apply_compaction_checkpoint, prepare_compaction};
pub use prompt::COMPACTION_INSTRUCTIONS;
