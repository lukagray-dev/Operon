//! Host-side capability bridges and streaming event forwarders.
//!
//! What this module does:
//! - Connects `operon-rs` outbound streams and reverse host traits back to the
//!   active frontend (`apps/tauri`, `apps/vscode`, `apps/chrome`, or `remote`).

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod browser_bridge;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod desktop_cdp;
pub mod event_pump;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod voice;
