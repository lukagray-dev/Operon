//! Schema for `~/.operon/config/mcp.json` (stdio command/args/env and HTTP MCP server definitions).
//!
//! How it connects:
//! - Read by `mcp::client` on startup/settings change to connect servers and register tools.
