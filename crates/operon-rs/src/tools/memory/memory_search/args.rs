//! JSON Schema definition and Rust argument deserialization/bounds checks for `memory_search`.
//!
//! Rules:
//! - No `oneOf` or `default` keys in JSON Schema (Gemini/small-model compatibility).
//! - Bounds (`minItems`, `maxItems`, `minimum`, `maximum`) are enforced deterministically here in Rust.
