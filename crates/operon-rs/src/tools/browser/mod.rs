//! Owner-only browser automation tools (`browser_tools` — 6 tools) & `BrowserHost` trait.
//!
//! What this module does:
//! - Defines the `BrowserHost` async trait implemented by `operon-bridge` for either Chrome Native Messaging
//!   (`host == "chrome"`) or Desktop CDP / attached Chrome bridge (`host == "desktop"`, `vscode`).
//! - Automatically omitted on Mobile (`#[cfg(not(any(target_os = "android", target_os = "ios")))]`) and
//!   hard-denied for all Guest sessions in `policy::evaluator`.

pub mod browser_click;
pub mod browser_fill;
pub mod browser_navigate;
pub mod browser_scroll;
pub mod browser_snapshot;
pub mod browser_tabs;
