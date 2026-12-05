//! OpenAI Chat Completions & OpenRouter-compatible wire adapter.
//!
//! How it connects:
//! - Implements wire translation for `context::normalize`.

pub mod messages;
pub mod stream;
pub mod tools;
