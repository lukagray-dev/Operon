//! Discover configured MCP servers and load their tools on demand for a Work session.
pub mod list_mcp;
pub mod load_mcp_tools;

pub use load_mcp_tools::TurnMcp;
