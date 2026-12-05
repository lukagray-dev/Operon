//! Built-in model specification lookup backed by `providers/data/models.json`.
//!
//! What this file does:
//! - Resolves default `context_window_limit`, max output tokens, and multimodal support
//!   when a model is configured without calling remote discovery first.
//!
//! How it connects:
//! - Embeds `data/models.json` via `include_str!` and feeds `context::token_tracker`.
