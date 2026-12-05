//! Canonical provider-agnostic message model and pre-turn context pipeline.
//!
//! What this module does:
//! - Defines canonical `ContentBlock` / `Message` / `InitialSnapshot` types so sessions remain portable
//!   across OpenAI, Anthropic, Gemini, and OpenRouter.
//! - Runs sanitization, wire normalization, token tracking, and sliding-bookmark compaction.
//!
//! How it connects:
//! - Stored on disk by `session::store` and driven on every turn by `session::runner`.

pub mod compaction;
pub mod normalize;
pub mod sanitizer;
pub mod token_tracker;
pub mod types;
