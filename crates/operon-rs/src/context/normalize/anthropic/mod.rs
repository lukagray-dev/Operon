//! Anthropic Messages API wire adapter (preserves thinking signatures and alternating user/assistant turns).
//!
//! How it connects:
//! - Implements wire translation for `context::normalize`.

pub mod messages;
pub mod reasoning;
pub mod stream;
pub mod tools;
