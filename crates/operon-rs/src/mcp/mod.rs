//! Model Context Protocol (MCP) client and permission auto-registration (non-mobile targets).
//!
//! How it connects:
//! - Reads server & inbound connector definitions from `config::schema::mcp` (`config/mcp.json`).
//! - Discovers tools via `tools/list`, registers defaults in `config/permissions.json` (`ask_all`),
//!   exposes `tools/call` proxies to `tools::dispatcher`, and routes allowlisted inbound events via `mcp::inbound`.

pub mod client;
pub mod inbound;
pub mod registry;
pub mod transport;
