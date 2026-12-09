//! Inbound allowlist gate and router for event-pushing MCP connectors (`mcp.json -> servers.<id>.inbound`).
//!
//! What this file does:
//! - Listens to inbound notifications/events from enabled MCP connector servers when `inbound.enabled == true`.
//! - Enforces the single-owner `inbound.allowlist` before dispatching into `session::runner`; unlisted senders are silently dropped.
//!
//! How it connects:
//! - Reads allowlist & `workspace_dir` from `config::schema::mcp` (`config/mcp.json`) and triggers `session::runner` with `connector_id`.
