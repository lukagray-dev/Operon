//! Model Context Protocol (MCP) client and permission auto-registration (non-mobile targets).
//!
//! How it connects:
//! - Reads server & inbound connector definitions from `config::schema::mcp` (`config/mcp.json`).
//! - Discovers tools via `tools/list` and registers permission entries for Settings.
//! - The Work runner keeps session-scoped tool routing for `tools/call`.

pub mod catalog;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod client;
pub mod icons;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod inbound;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod install;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod marketplace;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod oauth;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod registry;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod skills;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod skills_remote;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod transport;
