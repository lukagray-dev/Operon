//! `ProviderCapabilities` & `AuthHeader` rules (vision/video support, streaming, reasoning, auth style).
//!
//! How it connects:
//! - Checked by `tools::fs::view_media` and `tools::browser::browser_snapshot` before attaching media,
//!   and by `context::normalize` when stripping unsupported JSON Schema keywords.
