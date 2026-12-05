//! Interactive permission & clarification response handlers (`approval.*`, `ask.*`).
//!
//! What this file does:
//! - Handles `approval.respond` (`Allow`, `Deny`, `AllowOnce`, `AllowAndAdd`) and
//!   `ask.respond` (selected option or free-text `"Other"` answer).
//! - Looks up the active session's `cmd_tx` in `BridgeState` and delivers the
//!   matching `SessionCommand` to resume the suspended `operon-rs` turn.
//!
//! How it connects:
//! - Completes `ApprovalRequired`, `OutOfBoundsDirPrompt`, and `AskQuestion`
//!   prompts emitted by `host::event_pump`.
