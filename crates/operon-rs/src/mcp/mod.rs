//! Model Context Protocol (MCP) client and permission auto-registration (non-mobile targets).
//!
//! How it connects:
//! - Reads server definitions from `config::schema::mcp` (`config/mcp.json`).
//! - Discovers tools via `tools/list`, registers defaults in `config/permissions.json` (`ask_all` for Owner, `deny_all` for Guest),
//!   and exposes `tools/call` proxies to `tools::dispatcher`.

pub mod client;
pub mod registry;
pub mod transport;
