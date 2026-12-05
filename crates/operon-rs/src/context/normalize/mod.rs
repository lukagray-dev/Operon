//! Provider wire adapters (OpenAI/OpenRouter, Anthropic, Google Gemini) and SSE `StreamAssembler`.
//!
//! How it connects:
//! - Reads `providers::Provider` and `context::types`; strips unsupported JSON Schema keywords
//!   (`minimum`, `maximum`, `minItems`, `maxItems` on legacy endpoints) before HTTP dispatch.

pub mod anthropic;
pub mod assembler;
pub mod google;
pub mod openai;
