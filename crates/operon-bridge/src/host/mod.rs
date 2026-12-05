//! Host-side capability bridges and streaming event forwarders.
//!
//! What this module does:
//! - Connects `operon-rs` outbound streams and reverse host traits back to the
//!   active frontend (`apps/tauri`, `apps/vscode`, `apps/chrome`, or `remote`).

pub mod browser_bridge;
pub mod event_pump;
