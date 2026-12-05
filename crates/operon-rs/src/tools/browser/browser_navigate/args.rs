//! JSON Schema definition and Rust argument deserialization/bounds checks for `browser_navigate`.
//!
//! Rules:
//! - No `oneOf` or `default` keys in JSON Schema (Gemini/small-model compatibility).
//! - Bounds (`minItems`, `maxItems`, `minimum`, `maximum`) are enforced deterministically here in Rust.
