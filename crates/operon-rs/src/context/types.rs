//! Canonical `ContentBlock`, `Message`, `WorkSpan`, `InitialSnapshot`, `ContextState`, `TodoItem`, and `SourceEntry`.
//!
//! What this file does:
//! - `ContentBlock`: `Text`, `Thinking { text, provider_meta }`, `ToolUse { id, name, input, permission, subagent_session_id }`,
//!   `ToolResult { tool_use_id, name, content, is_error, duration_ms, assigned_source_indices }`,
//!   and `MediaRef { media_id, mime_type, filename, size_bytes }`.
//! - `WorkSpan`: persisted `Working... Ns` -> `Worked for Ns` UI timer metadata.
//!
//! How it connects:
//! - Shared across `context`, `session::store`, `session::runner`, `tools`, and `operon-bridge`.
