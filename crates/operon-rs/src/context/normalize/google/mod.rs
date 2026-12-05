//! Google Gemini `GenerateContent` wire adapter (folds `turn_timestamp` into user turns).
//!
//! How it connects:
//! - Implements wire translation for `context::normalize`.

pub mod messages;
pub mod stream;
pub mod tools;
