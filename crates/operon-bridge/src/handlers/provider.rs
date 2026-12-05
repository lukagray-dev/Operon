//! LLM provider catalog and live model discovery RPC handlers (`provider.*`).
//!
//! What this file does:
//! - Handles `provider.list` (supported providers + configured status) and
//!   `provider.discover` (fetches live models and merges with `operon_rs::providers::catalog`).
//!
//! How it connects:
//! - Delegates directly to `operon_rs::providers` and keeps API keys redacted in logs.
