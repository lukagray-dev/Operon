//! Cross-device WebSocket Remote Control (Mobile Remote Cockpit <-> Desktop/VS Code).
//!
//! What this module does:
//! - Implements the ONLY WebSocket usage in Operon (`docs/IDEA.md`): connecting
//!   Operon Mobile to the user's online Desktop / VS Code instances through the
//!   stateless WebSocket relay using Google ID tokens from `operon_rs::sync::oauth`.
//!
//! How it connects:
//! - `client.rs` runs on Mobile (`#[cfg(mobile)]` / Remote Cockpit).
//! - `host.rs` runs inside Desktop and VS Code `operon` daemons.

pub mod client;
pub mod host;
