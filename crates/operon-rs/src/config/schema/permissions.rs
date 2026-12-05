//! Schema for `~/.operon/config/permissions.json` (`owner` vs `guest` profiles).
//!
//! What this file does:
//! - Models `tools_enabled`, `allowed_directories`, `fs_tools`, `global_tools`, `browser_tools` (Owner-only),
//!   and `mcp_tools.servers.<mcp_id>`, with group modes (`allow_all` | `ask_all` | `deny_all` | `custom`).
//!
//! How it connects:
//! - Evaluated by `policy::evaluator` before every tool call and populated by `mcp::registry`.
