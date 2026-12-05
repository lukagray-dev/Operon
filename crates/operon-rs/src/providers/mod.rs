//! LLM provider identity, model catalog, live discovery, and redacted credentials.
//!
//! What this module does:
//! - Serves as the single source of truth for supported providers (OpenAI, Anthropic, Gemini,
//!   OpenRouter, etc.), model context limits, vision/video capabilities, and API key handling.
//!
//! How it connects:
//! - Read by `config::schema::profile` (user BYOK keys & defaults), `context::normalize`
//!   (wire format selection), `context::token_tracker` (context window size), and
//!   `tools::fs::view_media` / `tools::browser::browser_snapshot` (vision capability checks).

pub mod capabilities;
pub mod catalog;
pub mod credentials;
pub mod discovery;
pub mod model;
pub mod provider;
