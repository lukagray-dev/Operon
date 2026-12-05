//! Unified `OperonError` enum and `Result<T>` alias for `operon-rs`.
//!
//! What this file does:
//! - Centralizes domain errors across config I/O, Google OAuth/Drive sync, policy denials,
//!   LLM provider HTTP/stream failures, tool validation, and session persistence.
//!
//! How it connects:
//! - Used across every module inside `operon-rs` via `?` propagation.
//! - Mapped by `operon-bridge` into structured JSON-RPC 2.0 error codes and messages.
