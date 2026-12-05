//! `Provider` enum and wire-family classification (`OpenAI`, `Anthropic`, `Gemini`, `OpenRouter`).
//!
//! How it connects:
//! - Shared across `providers`, `context::normalize`, `config::schema::profile`, and `session::runner`
//!   so no duplicate provider enums exist anywhere in `operon-rs`.
